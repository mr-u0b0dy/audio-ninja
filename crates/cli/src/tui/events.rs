// SPDX-License-Identifier: Apache-2.0

//! Live updates from the daemon's event stream (`GET /api/v1/events`).
//!
//! A background task keeps a WebSocket open, reconnecting with back-off,
//! and hands each event to the TUI loop. While the stream is down the TUI
//! falls back to polling.

use std::time::Duration;

use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

/// Topics the TUI shows. Meters are left out: the TUI has no meter view.
pub const TOPICS: &str = "transport,position,sinks,speakers,calibration,config,now_playing";

/// The daemon sends a heartbeat every 15 s; this long without any message
/// means the connection is dead even if it hasn't closed.
pub const SILENCE_LIMIT: Duration = Duration::from_secs(45);

/// Events waiting for the TUI loop. When full, reading from the socket
/// waits, so a flood can't grow memory.
const QUEUE: usize = 256;

/// What the background task reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// The stream is open (`true`) or closed (`false`).
    Connected(bool),
    /// One event as the daemon sent it.
    Event(Value),
}

/// `http://host:8080` → `ws://host:8080/api/v1/events?topics=…`
pub fn events_url(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let ws = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{rest}")
    } else {
        format!("ws://{base}")
    };
    format!("{ws}/api/v1/events?topics={TOPICS}")
}

/// The upgrade request, with the API token when there is one.
fn request(
    url: &str,
    token: Option<&str>,
) -> Option<tokio_tungstenite::tungstenite::handshake::client::Request> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;
    let mut req = url.into_client_request().ok()?;
    if let Some(token) = token {
        let value = HeaderValue::from_str(&format!("Bearer {token}")).ok()?;
        req.headers_mut().insert("authorization", value);
    }
    Some(req)
}

/// Start the background task. It stops when the receiver is dropped.
pub fn spawn(base_url: &str, token: Option<String>) -> mpsc::Receiver<Update> {
    let (tx, rx) = mpsc::channel(QUEUE);
    let url = events_url(base_url);
    tokio::spawn(async move {
        let mut delay = Duration::from_secs(1);
        loop {
            let connected = match request(&url, token.as_deref()) {
                Some(req) => tokio_tungstenite::connect_async(req).await.ok(),
                None => None,
            };
            if let Some((mut ws, _)) = connected {
                delay = Duration::from_secs(1);
                if tx.send(Update::Connected(true)).await.is_err() {
                    return;
                }
                while let Ok(Some(Ok(msg))) = tokio::time::timeout(SILENCE_LIMIT, ws.next()).await {
                    let Message::Text(text) = msg else { continue };
                    let Ok(value) = serde_json::from_str::<Value>(&text) else {
                        continue;
                    };
                    if tx.send(Update::Event(value)).await.is_err() {
                        return;
                    }
                }
                if tx.send(Update::Connected(false)).await.is_err() {
                    return;
                }
            }
            if tx.is_closed() {
                return;
            }
            tokio::time::sleep(delay).await;
            delay = (delay * 2).min(Duration::from_secs(10));
        }
    });
    rx
}

/// What the TUI must fetch again after an event it can't apply directly.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Refetch {
    pub speakers: bool,
    pub outputs: bool,
}

/// Apply one event to the app state; returns what needs refetching.
pub fn apply(app: &mut super::App, event: &Value) -> Refetch {
    let data = &event["data"];
    let mut refetch = Refetch::default();
    match event["type"].as_str() {
        Some("transport") => app.transport_status = Some(data.clone()),
        Some("position") => {
            let status = app.transport_status.get_or_insert_with(|| json!({}));
            if let (Some(status), Some(update)) = (status.as_object_mut(), data.as_object()) {
                for (k, v) in update {
                    status.insert(k.clone(), v.clone());
                }
            }
        }
        Some("now_playing") => app.now_playing = Some(data.clone()),
        Some("calibration") => app.calibration_status = Some(data.clone()),
        Some("speakers") => refetch.speakers = true,
        Some("sinks") | Some("config") => refetch.outputs = true,
        Some("lagged") => {
            refetch = Refetch {
                speakers: true,
                outputs: true,
            }
        }
        _ => {}
    }
    refetch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_follows_the_daemon_scheme() {
        assert_eq!(
            events_url("http://127.0.0.1:8080/"),
            format!("ws://127.0.0.1:8080/api/v1/events?topics={TOPICS}")
        );
        assert!(events_url("https://box:8443").starts_with("wss://box:8443/api/v1/events"));
        assert!(events_url("box:8080").starts_with("ws://box:8080/"));
    }

    #[test]
    fn transport_and_position_merge() {
        let mut app = super::super::App::new("http://x".into());
        apply(
            &mut app,
            &json!({"type": "transport", "seq": 1, "data": {"transport_state": "Playing", "position": 0, "file": "a.wav"}}),
        );
        apply(
            &mut app,
            &json!({"type": "position", "seq": 2, "data": {"position": 4800, "transport_state": "Playing"}}),
        );
        let t = app.transport_status.as_ref().unwrap();
        assert_eq!(t["position"], 4800);
        assert_eq!(t["file"], "a.wav");
    }

    #[test]
    fn structural_events_ask_for_a_refetch() {
        let mut app = super::super::App::new("http://x".into());
        let r = apply(&mut app, &json!({"type": "speakers", "seq": 1, "data": {}}));
        assert!(r.speakers && !r.outputs);
        let r = apply(&mut app, &json!({"type": "sinks", "seq": 2, "data": {}}));
        assert!(r.outputs);
        let r = apply(
            &mut app,
            &json!({"type": "calibration", "seq": 3, "data": {"state": "measuring"}}),
        );
        assert_eq!(r, Refetch::default());
        assert_eq!(
            app.calibration_status.as_ref().unwrap()["state"],
            "measuring"
        );
    }
}
