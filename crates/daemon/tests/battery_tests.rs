// SPDX-License-Identifier: Apache-2.0

//! The battery of a network speaker, from its hello to `GET /sinks` and the
//! `sinks` event. In its own test binary because the speaker server is
//! installed process-wide.

use std::time::Duration;

use axum::{routing::get, Router};
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use audio_ninja::battery::Charge;
use audio_ninja::sink::rtp::{self, RtpServer};
use audio_ninja::speaker::{Speaker, SpeakerConfig};
use audio_ninja_daemon::{api, events, AppState, OutputKind};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_the_charge_of_a_network_speaker() {
    let state = AppState::new(OutputKind::Null);
    let clock = state.engine.read().await.audio().clock();
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock, 9).unwrap();
    let addr = server.local_addr().unwrap();
    assert!(rtp::install(server.clone()).is_ok());
    tokio::spawn(server.serve());

    let app = Router::new()
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/sinks/active", get(api::active_sinks))
        .route("/api/v1/events", get(events::events_ws))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let read = async |path: &str| -> Value {
        let url = format!("http://{api}/api/v1/{path}");
        reqwest::get(url).await.unwrap().json().await.unwrap()
    };

    let url = format!("ws://{api}/api/v1/events?topics=sinks");
    let (mut ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    // The charges in the next `sinks` event, without their times.
    let mut next = async || -> Value {
        loop {
            let message = tokio::time::timeout(Duration::from_secs(5), ws.next()).await;
            let Ok(Some(Ok(Message::Text(text)))) = message else {
                panic!("no event: {message:?}");
            };
            let event: Value = serde_json::from_str(&text).unwrap();
            if event["type"] != "sinks" {
                continue;
            }
            let mut batteries = event["data"]["batteries"].clone();
            for battery in batteries.as_object_mut().unwrap().values_mut() {
                let at = battery.as_object_mut().unwrap().remove("updated_at");
                assert!(at.unwrap().as_u64() > Some(1_700_000_000_000));
            }
            return batteries;
        }
    };
    assert_eq!(next().await, json!({}));

    let speaker = Speaker::start(SpeakerConfig {
        server: addr,
        id: "patio".into(),
        name: "Patio".into(),
        output: Some("null:1".into()),
        request: None,
    })
    .await
    .unwrap();
    // It says nothing of a battery: nothing is shown, and there is no news.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let sinks = read("sinks").await;
    let all = sinks["sinks"].as_array().unwrap();
    assert!(all.iter().any(|s| s["id"] == "rtp:patio"), "{sinks}");
    assert!(all.iter().all(|s| s["battery"].is_null()), "{sinks}");

    speaker.set_battery(Charge::new(21, Some(false)));
    let expected = json!({ "rtp:patio": { "percent": 21, "charging": false } });
    assert_eq!(next().await, expected);
    // Its hellos go on once a second. The next event is the next change.
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    speaker.set_battery(Charge::new(20, None));
    let expected = json!({ "rtp:patio": { "percent": 20, "charging": null } });
    assert_eq!(next().await, expected);

    let sinks = read("sinks").await;
    let patio = |s: &&Value| s["id"] == "rtp:patio";
    let patio = sinks["sinks"].as_array().unwrap().iter().find(patio);
    let battery = &patio.unwrap()["battery"];
    assert_eq!(battery["percent"], 20, "{battery}");
    assert_eq!(
        read("sinks/active").await["batteries"]["rtp:patio"],
        *battery
    );

    // Gone, and its battery with it.
    speaker.stop().await;
    assert_eq!(next().await, json!({}));
}
