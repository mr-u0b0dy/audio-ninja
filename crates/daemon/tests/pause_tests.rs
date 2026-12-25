// SPDX-License-Identifier: Apache-2.0

//! CI machines sometimes pause a whole test process (macOS runners do it
//! often). The null sink must not count that as the engine underrunning.
//! A file of its own: the test stops its own process, which would also stop
//! any test running beside it.

#![cfg(unix)]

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
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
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

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_process_is_not_an_underrun() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tone.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    // 3 s, so it is still playing when the test reads the status.
    for i in 0..3 * 48000 {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();

    let app = app();
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({ "file_path": path.to_string_lossy() })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(100)).await;

    // Stop this whole process for 150 ms, longer than the ~100 ms the
    // engine keeps queued, as a CI host pausing the VM would.
    let pid = std::process::id();
    let pauser = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("kill -STOP {pid}; sleep 0.15; kill -CONT {pid}"))
        .spawn()
        .unwrap();
    let _ = tokio::task::spawn_blocking(move || {
        let mut pauser = pauser;
        pauser.wait()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let (_, status) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
    assert_eq!(status["transport_state"], "Playing", "{status}");
    assert_eq!(status["underruns"], 0, "{status}");
}
