// SPDX-License-Identifier: Apache-2.0

//! End-to-end engine tests through the REST API, using the null output so no
//! audio device is needed. Timing assertions use generous windows for CI.

use std::path::Path;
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
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route("/api/v1/transport/seek", post(api::transport_seek))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .route("/api/v1/stats/audio-levels", get(api::stats_audio_levels))
        .with_state(AppState::new(OutputKind::Null))
}

/// 1 kHz stereo float WAV at `dbfs` peak.
fn tone(dir: &tempfile::TempDir, seconds: f32, dbfs: f32) -> std::path::PathBuf {
    let path = dir.path().join("tone.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let amp = 10f32.powf(dbfs / 20.0);
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48000.0 * seconds) as usize {
        let s = amp * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    path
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
    let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, value)
}

async fn status(app: &Router) -> Value {
    send(app, "GET", "/api/v1/transport/playback-status", None)
        .await
        .1
}

async fn load(app: &Router, path: &Path) -> Value {
    let (code, body) = send(
        app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({ "file_path": path.to_string_lossy() })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    body
}

async fn wait_for_state(app: &Router, state: &str, timeout: Duration) -> Value {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let s = status(app).await;
        if s["transport_state"] == state || tokio::time::Instant::now() > deadline {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_load_reports_media_info() {
    let dir = tempfile::tempdir().unwrap();
    let app = app();
    let body = load(&app, &tone(&dir, 1.0, -20.0)).await;
    assert_eq!(body["sample_rate"], 48000);
    assert_eq!(body["channels"], 2);
    assert_eq!(body["total_frames"], 48000);
    assert_eq!(body["codec"], "pcm_f32le");

    let s = status(&app).await;
    assert_eq!(s["total_samples"], 48000);
    assert_eq!(s["position"], 0);
    assert_eq!(s["transport_state"], "Stopped");
    assert_eq!(s["output"], "null");
}

#[tokio::test(flavor = "multi_thread")]
async fn test_play_advances_position_and_meters_minus_20() {
    let dir = tempfile::tempdir().unwrap();
    let app = app();
    load(&app, &tone(&dir, 2.0, -20.0)).await;

    let (code, _) = send(&app, "POST", "/api/v1/transport/play", None).await;
    assert_eq!(code, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let s = status(&app).await;
    assert_eq!(s["transport_state"], "Playing");
    let pos = s["position"].as_u64().unwrap();
    assert!(pos > 0 && pos < 96_000, "position {pos}");

    let (_, levels) = send(&app, "GET", "/api/v1/stats/audio-levels", None).await;
    for key in ["input_db_left", "output_db_left", "output_db_right"] {
        let db = levels[key].as_f64().unwrap();
        assert!((db - -20.0).abs() < 0.5, "{key} = {db}");
    }
    assert_eq!(levels["channels"].as_array().unwrap().len(), 2);
    assert_eq!(levels["clipping"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_seek_pause_and_stop() {
    let dir = tempfile::tempdir().unwrap();
    let app = app();
    load(&app, &tone(&dir, 3.0, -20.0)).await;
    send(&app, "POST", "/api/v1/transport/play", None).await;

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/seek",
        Some(json!({ "position": 96_000 })),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    // The seek is queued to the engine, which flushes the sinks first: on a
    // loaded machine the snapshot can show the old position for a while.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    let after_seek = loop {
        let s = status(&app).await;
        if s["position"].as_u64().unwrap() >= 96_000 || tokio::time::Instant::now() > deadline {
            break s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    let pos = after_seek["position"].as_u64().unwrap();
    assert!(
        (96_000..120_000).contains(&pos),
        "position after seek {pos}"
    );
    assert_eq!(
        after_seek["underruns"], 0,
        "seeking while playing must not underrun"
    );

    send(&app, "POST", "/api/v1/transport/pause", None).await;
    let held = wait_for_state(&app, "Paused", Duration::from_secs(1)).await["position"]
        .as_u64()
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(status(&app).await["position"].as_u64().unwrap(), held);

    send(&app, "POST", "/api/v1/transport/stop", None).await;
    let s = wait_for_state(&app, "Stopped", Duration::from_secs(1)).await;
    assert_eq!(s["position"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_plays_to_end_without_underruns() {
    let dir = tempfile::tempdir().unwrap();
    let app = app();
    load(&app, &tone(&dir, 0.5, -20.0)).await;
    send(&app, "POST", "/api/v1/transport/play", None).await;

    tokio::time::sleep(Duration::from_millis(100)).await;
    let s = wait_for_state(&app, "Stopped", Duration::from_secs(3)).await;
    assert_eq!(s["transport_state"], "Stopped");
    assert_eq!(s["position"], 24_000);
    assert_eq!(s["underruns"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn test_seek_without_file_is_rejected() {
    let app = app();
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/seek",
        Some(json!({ "position": 10 })),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
}
