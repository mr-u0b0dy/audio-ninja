// SPDX-License-Identifier: Apache-2.0

//! Sink and routing endpoints, end to end over HTTP with null sinks.

use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::{api, AppState, OutputKind};

fn app() -> Router {
    Router::new()
        .route("/api/v1/layout", get(api::get_layout).post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/sinks/active", get(api::active_sinks))
        .route("/api/v1/sinks/default", post(api::set_default_sink))
        .route(
            "/api/v1/routing",
            get(api::get_routing).post(api::set_routing),
        )
        .route("/api/v1/routing/test-tone", post(api::test_tone))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .route("/api/v1/stats/audio-levels", get(api::stats_audio_levels))
        .with_state(AppState::new(OutputKind::Null))
}

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(serde_json::to_vec(&v).unwrap())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn levels(app: &Router) -> Value {
    send(app, "GET", "/api/v1/stats/audio-levels", None).await.1
}

async fn set_51(app: &Router) {
    let (code, _) = send(
        app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
}

/// Six-channel float WAV, every channel a 1 kHz sine at −20 dBFS.
fn six_channel_tone(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("six.wav");
    let spec = hound::WavSpec {
        channels: 6,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..96_000 {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        for _ in 0..6 {
            w.write_sample(s).unwrap();
        }
    }
    w.finalize().unwrap();
    path
}

#[tokio::test]
async fn test_sinks_lists_null_sinks_and_default() {
    let app = app();
    let (code, body) = send(&app, "GET", "/api/v1/sinks", None).await;
    assert_eq!(code, StatusCode::OK);
    let ids: Vec<&str> = body["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"null") && ids.contains(&"null:8"), "{ids:?}");
    assert_eq!(body["default_sink"], "null");
    let null8 = body["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "null:8")
        .unwrap();
    assert_eq!(null8["channels"], 8);
    assert_eq!(null8["capabilities"]["discrete_channels"], true);
}

#[tokio::test]
async fn test_active_sinks_are_those_of_the_full_list() {
    let app = app();
    let (code, body) = send(&app, "GET", "/api/v1/sinks/active", None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "active": [], "added_delay_ms": 0.0, "listeners": [], "batteries": {} })
    );

    set_51(&app).await;
    let tone = Some(json!({ "speaker_id": "FL" }));
    let (code, _) = send(&app, "POST", "/api/v1/routing/test-tone", tone).await;
    assert_eq!(code, StatusCode::OK);
    let (_, all) = send(&app, "GET", "/api/v1/sinks", None).await;
    let (_, active) = send(&app, "GET", "/api/v1/sinks/active", None).await;
    let open = &active["active"][0];
    assert_eq!(open["id"], all["default_sink"]);
    let fields = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(fields(open), fields(&all["active"][0]));
}

#[tokio::test]
async fn test_default_sink_selection() {
    let app = app();
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/sinks/default",
        Some(json!({"sink_id": "null:6"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let (_, body) = send(&app, "GET", "/api/v1/sinks", None).await;
    assert_eq!(body["default_sink"], "null:6");

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/sinks/default",
        Some(json!({"sink_id": "no-such-sink"})),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert!(body["error"].as_str().unwrap().contains("no-such-sink"));
}

#[tokio::test]
async fn test_routing_requires_layout_and_validates() {
    let app = app();
    let route = |speaker: &str, sink: &str, channel: u32| json!({"routes": [{"speaker_id": speaker, "sink_id": sink, "channel": channel}]});

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(route("FL", "null", 0)),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);

    set_51(&app).await;
    for (body, why) in [
        (route("XX", "null", 0), "unknown speaker"),
        (route("FL", "nope", 0), "unknown sink"),
        (route("FL", "null", 2), "channel out of range"),
        (
            json!({"routes": [{"speaker_id": "FL", "sink_id": "null", "channel": 0, "trim_db": 40}]}),
            "trim out of range",
        ),
    ] {
        let (code, resp) = send(&app, "POST", "/api/v1/routing", Some(body)).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{why}");
        assert!(resp["error"].is_string(), "{why}");
    }

    let (code, body) = send(&app, "GET", "/api/v1/routing", None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["mode"], "auto");
    assert_eq!(
        body["speakers"],
        json!(["FL", "FR", "C", "LFE", "SL", "SR"])
    );
}

#[tokio::test]
async fn test_51_renders_onto_8_channel_sink_in_configured_order() {
    let app = app();
    set_51(&app).await;

    // Reverse the wiring: FL→7 … SR→2; trim SL by 6 dB.
    let speakers = ["FL", "FR", "C", "LFE", "SL", "SR"];
    let routes: Vec<Value> = speakers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "speaker_id": s,
                "sink_id": "null:8",
                "channel": 7 - i,
                "trim_db": if *s == "SL" { -6.0 } else { 0.0 },
            })
        })
        .collect();
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(json!({ "routes": routes })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["mode"], "manual");

    let dir = tempfile::tempdir().unwrap();
    let path = six_channel_tone(&dir);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": path.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let lv = levels(&app).await;
    let channels = lv["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 8);
    let peak = |ch: usize| channels[ch]["peak_db"].as_f64().unwrap();
    // Channels 0 and 1 carry nothing; 2..=7 carry SR..FL.
    assert_eq!(peak(0), -120.0);
    assert_eq!(peak(1), -120.0);
    for ch in 2..=7 {
        let expect = match ch {
            3 => -26.0, // SL, trimmed
            4 => -10.0, // The LFE, 10 dB up
            _ => -20.0,
        };
        assert!(
            (peak(ch) - expect).abs() < 0.5,
            "channel {ch}: {}",
            peak(ch)
        );
    }
    let per_speaker = lv["per_speaker_db"].as_array().unwrap();
    assert_eq!(per_speaker.len(), 6);
    assert!((per_speaker[4].as_f64().unwrap() - -26.0).abs() < 0.5);
    assert_eq!(lv["speakers"][4]["speaker_id"], "SL");

    let (_, status) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
    assert_eq!(status["output"], "null:8");
    assert_eq!(status["underruns"], 0);
}

#[tokio::test]
async fn test_tone_plays_on_one_speaker_only() {
    let app = app();
    set_51(&app).await;
    let routes: Vec<Value> = ["FL", "FR", "C", "LFE", "SL", "SR"]
        .iter()
        .enumerate()
        .map(|(i, s)| json!({"speaker_id": s, "sink_id": "null:6", "channel": i}))
        .collect();
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(json!({ "routes": routes })),
    )
    .await;
    assert_eq!(code, StatusCode::OK);

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/routing/test-tone",
        Some(json!({"speaker_id": "XX"})),
    )
    .await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing/test-tone",
        Some(json!({"speaker_id": "SL"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["test_tone"], "SL");
    tokio::time::sleep(Duration::from_millis(200)).await;

    let lv = levels(&app).await;
    let per_speaker: Vec<f64> = lv["per_speaker_db"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    for (i, db) in per_speaker.iter().enumerate() {
        if i == 4 {
            assert!((db - -20.0).abs() < 0.5, "SL {db}");
        } else {
            assert_eq!(*db, -120.0, "speaker {i}");
        }
    }

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing/test-tone",
        Some(json!({"speaker_id": null})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(body["test_tone"], Value::Null);
}

#[tokio::test]
async fn test_layout_change_drops_stale_routes() {
    let app = app();
    set_51(&app).await;
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(json!({"routes": [
            {"speaker_id": "FL", "sink_id": "null", "channel": 0},
            {"speaker_id": "SL", "sink_id": "null", "channel": 1}
        ]})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let (_, body) = send(&app, "GET", "/api/v1/routing", None).await;
    let routes = body["routes"].as_array().unwrap();
    assert_eq!(routes.len(), 1);
    assert_eq!(routes[0]["speaker_id"], "FL");
    assert_eq!(body["speakers"], json!(["FL", "FR"]));
}
