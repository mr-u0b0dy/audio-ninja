// SPDX-License-Identifier: Apache-2.0

//! Asking the daemon for what the screens show

use super::app::{App, Screen};
use crate::ApiClient;
use serde_json::Value;

async fn fetch(client: &ApiClient, path: &str, slot: &mut Option<Value>) {
    if let Ok(value) = client.get(path).await {
        *slot = Some(value);
    }
}

/// Everything except the devices.
pub async fn all(app: &mut App, client: &ApiClient) {
    match client.get("/status").await {
        Ok(status) => app.status = Some(status),
        Err(e) => app.set_error(format!("{e:#}")),
    }
    fetch(client, "/stats", &mut app.stats).await;
    speakers(app, client).await;
    changing(app, client).await;
}

pub async fn speakers(app: &mut App, client: &ApiClient) {
    fetch(client, "/speakers", &mut app.speakers).await;
    fetch(client, "/layout", &mut app.layout).await;
}

/// What changes while something plays or is measured.
pub async fn changing(app: &mut App, client: &ApiClient) {
    fetch(
        client,
        "/transport/playback-status",
        &mut app.transport_status,
    )
    .await;
    fetch(client, "/now-playing", &mut app.now_playing).await;
    fetch(client, "/calibration/status", &mut app.calibration_status).await;
}

/// The devices of the Input or Output screen, when it is the one open: asking
/// the system for them can take a moment.
pub async fn devices(app: &mut App, client: &ApiClient) {
    match app.current_screen {
        Screen::Input => {
            fetch(client, "/input/devices", &mut app.input_devices).await;
            fetch(client, "/input/status", &mut app.input_status).await;
        }
        Screen::Output => {
            fetch(client, "/output/devices", &mut app.output_devices).await;
            fetch(client, "/output/status", &mut app.output_status).await;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// A daemon that answers every request with its own path.
    fn echoing_daemon() -> ApiClient {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|l| !l.unwrap().is_empty()) {}
                let path = request.split(' ').nth(1).unwrap();
                let body = format!("{path:?}");
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        ApiClient::new(url, None)
    }

    #[tokio::test]
    async fn devices_are_asked_for_on_their_screen() {
        let client = echoing_daemon();
        let mut app = App::new();
        devices(&mut app, &client).await;
        assert_eq!(app.input_devices, None);

        app.current_screen = Screen::Input;
        devices(&mut app, &client).await;
        assert_eq!(app.input_devices.unwrap(), "/api/v1/input/devices");
        assert_eq!(app.input_status.unwrap(), "/api/v1/input/status");
        assert_eq!(app.output_devices, None);

        let mut app = App::new();
        app.current_screen = Screen::Output;
        devices(&mut app, &client).await;
        assert_eq!(app.output_devices.unwrap(), "/api/v1/output/devices");
        assert_eq!(app.output_status.unwrap(), "/api/v1/output/status");
    }

    #[tokio::test]
    async fn no_daemon_is_an_error_on_the_screen() {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        let mut app = App::new();
        all(&mut app, &ApiClient::new(url, None)).await;
        assert!(app.error_message.is_some());
        assert_eq!(app.status, None);
    }
}
