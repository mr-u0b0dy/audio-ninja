// SPDX-License-Identifier: Apache-2.0

//! Playing a stream on a Cast device: Google's Default Media Receiver is
//! launched on it and told to load the stream's URL.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::channel::{refusal, Channel, NS_CONNECTION, NS_MEDIA, NS_RECEIVER, RECEIVER};

/// Google's Default Media Receiver, which any sender may use unregistered.
pub const DEFAULT_MEDIA_RECEIVER: &str = "CC1AD845";
/// Launching an app or loading a stream takes a device some seconds.
const START_TIMEOUT: Duration = Duration::from_secs(20);

/// Why a device is not playing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Someone plays something else on it, or stopped it.
    TakenOver,
    Failed(String),
}

impl From<String> for Failure {
    fn from(e: String) -> Self {
        Failure::Failed(e)
    }
}

/// What a playing device reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Playing,
    Paused,
    /// It stopped by itself: the stream ended or could not be played.
    Ended(String),
    TakenOver,
}

/// Whether an app runs on the device, apart from its idle screen and the
/// session `ours`.
fn busy(status: &Value, ours: Option<&str>) -> bool {
    status["applications"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|a| a["isIdleScreen"] != true && (ours.is_none() || a["sessionId"].as_str() != ours))
}

/// The media receiver in a device's status once it is ready: its session and
/// transport ids.
fn media_receiver(status: &Value) -> Option<(String, String)> {
    let app = status["applications"]
        .as_array()?
        .iter()
        .find(|a| a["appId"] == DEFAULT_MEDIA_RECEIVER)?;
    let ready = app["namespaces"]
        .as_array()
        .is_none_or(|n| n.iter().any(|n| n["name"] == NS_MEDIA));
    let (session, transport) = (app["sessionId"].as_str()?, app["transportId"].as_str()?);
    ready.then(|| (session.to_string(), transport.to_string()))
}

/// A device with the media receiver running for us.
pub struct Session {
    ch: Channel,
    id: String,
    transport: String,
    media: Option<i64>,
}

impl Session {
    /// Connect and launch the media receiver. Unless `claim`, a device
    /// running anything but `ours`, the session it had for us before, is left
    /// alone.
    pub fn open(addr: SocketAddr, claim: bool, ours: Option<&str>) -> Result<Self, Failure> {
        let mut ch = Channel::connect(addr)?;
        if !claim && busy(&ch.receiver_status()?, ours) {
            return Err(Failure::TakenOver);
        }
        let ask = ch.request(
            RECEIVER,
            NS_RECEIVER,
            json!({ "type": "LAUNCH", "appId": DEFAULT_MEDIA_RECEIVER }),
        )?;
        let deadline = Instant::now() + START_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Some((msg, v)) = ch.recv(left)? else {
                break;
            };
            if msg.namespace != NS_RECEIVER {
                continue;
            }
            match v["type"].as_str() {
                Some("RECEIVER_STATUS") => {
                    if let Some((id, transport)) = media_receiver(&v["status"]) {
                        ch.open_virtual(&transport)?;
                        return Ok(Self {
                            ch,
                            id,
                            transport,
                            media: None,
                        });
                    }
                }
                Some("LAUNCH_ERROR" | "INVALID_REQUEST") if v["requestId"] == ask => {
                    return Err(Failure::Failed(format!(
                        "the device would not start its media player: {}",
                        refusal(&v)
                    )));
                }
                // LAUNCH_STATUS: someone may have to allow it on the device.
                _ => {}
            }
        }
        Err(Failure::Failed(
            "the device's media player did not start".into(),
        ))
    }

    /// The id of our app's session on the device.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Load the live stream at `url`, in place of whatever was loaded.
    pub fn load(&mut self, url: &str, content_type: &str, title: &str) -> Result<(), Failure> {
        let ask = self.ch.request(
            &self.transport,
            NS_MEDIA,
            json!({
                "type": "LOAD",
                "sessionId": self.id,
                "autoplay": true,
                "currentTime": 0,
                "media": {
                    "contentId": url,
                    "contentType": content_type,
                    "streamType": "LIVE",
                    // 0: generic media, the only kind with no more to say.
                    "metadata": { "metadataType": 0, "title": title },
                },
            }),
        )?;
        let deadline = Instant::now() + START_TIMEOUT;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Some((msg, v)) = self.ch.recv(left)? else {
                break;
            };
            if msg.namespace == NS_RECEIVER && self.gone(&v) {
                return Err(Failure::TakenOver);
            }
            if msg.namespace != NS_MEDIA || v["requestId"] != ask {
                continue;
            }
            return match v["type"].as_str() {
                Some("MEDIA_STATUS") => {
                    self.media = v["status"][0]["mediaSessionId"].as_i64();
                    Ok(())
                }
                _ => Err(Failure::Failed(format!(
                    "the device did not play the stream: {}",
                    refusal(&v)
                ))),
            };
        }
        Err(Failure::Failed("the device did not load the stream".into()))
    }

    /// Whether a receiver message says our app is no longer running.
    fn gone(&self, v: &Value) -> bool {
        v["type"] == "RECEIVER_STATUS"
            && !v["status"]["applications"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|a| a["sessionId"] == self.id.as_str())
    }

    /// Wait up to `wait` for news. An error means the connection is lost.
    pub fn poll(&mut self, wait: Duration) -> Result<Option<Event>, String> {
        let Some((msg, v)) = self.ch.recv(wait)? else {
            return Ok(None);
        };
        Ok(match msg.namespace.as_str() {
            NS_RECEIVER if self.gone(&v) => Some(Event::TakenOver),
            // The app hung up: see whether it still runs.
            NS_CONNECTION if v["type"] == "CLOSE" && msg.source == self.transport => {
                self.ch
                    .request(RECEIVER, NS_RECEIVER, json!({ "type": "GET_STATUS" }))?;
                None
            }
            NS_MEDIA if v["type"] == "MEDIA_STATUS" => v["status"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|s| self.media_event(s)),
            _ => None,
        })
    }

    fn media_event(&mut self, s: &Value) -> Option<Event> {
        let id = s["mediaSessionId"].as_i64()?;
        let state = s["playerState"].as_str()?;
        let ours = *self.media.get_or_insert(id);
        if id != ours {
            // Ids grow: a later one is something another app loaded into the
            // same player, an earlier one is what we replaced.
            return (id > ours && state != "IDLE").then_some(Event::TakenOver);
        }
        match state {
            "PLAYING" | "BUFFERING" | "LOADING" => Some(Event::Playing),
            "PAUSED" => Some(Event::Paused),
            "IDLE" => Some(match s["idleReason"].as_str() {
                Some("CANCELLED" | "INTERRUPTED") => Event::TakenOver,
                Some("ERROR") => Event::Ended("the device could not play the stream".into()),
                _ => Event::Ended("the device stopped playing the stream".into()),
            }),
            _ => None,
        }
    }

    /// Stop our app, which puts the device back to idle.
    pub fn stop(mut self) -> Result<(), String> {
        let id = self.id.clone();
        self.ch
            .ask(json!({ "type": "STOP", "sessionId": id }))
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_busy() {
        assert!(!busy(&json!({}), None));
        let idle = json!({ "applications": [{ "appId": "E8C28D3C", "isIdleScreen": true }]});
        assert!(!busy(&idle, None));
        let app = json!({ "applications": [{ "appId": "x", "sessionId": "s" }]});
        assert!(busy(&app, None));
        assert!(busy(&app, Some("before")));
        assert!(!busy(&app, Some("s")));
    }

    #[test]
    fn test_media_receiver_is_ready_with_its_namespace() {
        let status = |namespaces: Value| {
            json!({ "applications": [
                { "appId": "other", "sessionId": "x", "transportId": "x" },
                { "appId": DEFAULT_MEDIA_RECEIVER, "sessionId": "s", "transportId": "t",
                  "namespaces": namespaces },
            ]})
        };
        let ready = Some(("s".to_string(), "t".to_string()));
        assert_eq!(media_receiver(&status(json!([]))), None);
        assert_eq!(
            media_receiver(&status(json!([{ "name": NS_MEDIA }]))),
            ready
        );
        assert_eq!(media_receiver(&status(Value::Null)), ready);
        assert_eq!(media_receiver(&json!({ "applications": [] })), None);
    }
}
