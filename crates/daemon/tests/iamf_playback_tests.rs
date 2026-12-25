// SPDX-License-Identifier: Apache-2.0

//! IAMF files through the REST API and the engine, on the null output
//! (roadmap phase B2): load reports the length, playback ends exactly at
//! it, and seek works. Tested in simulation only (null sink).

use std::path::{Path, PathBuf};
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
        .route("/api/v1/transport/seek", post(api::transport_seek))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .with_state(AppState::new(OutputKind::Null))
}

/// AOM conformance vectors shipped with the core and libiamf crates.
fn vector(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(path)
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

async fn status(app: &Router) -> Value {
    send(app, "GET", "/api/v1/transport/playback-status", None)
        .await
        .1
}

async fn load(app: &Router, path: &Path) -> (StatusCode, Value) {
    send(
        app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({ "file_path": path.to_string_lossy() })),
    )
    .await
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
async fn iamf_file_loads_with_its_length() {
    let app = app();
    let (code, body) = load(&app, &vector("iamf/tests/data/test_000032.iamf")).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["sample_rate"], 48_000);
    assert_eq!(body["channels"], 2);
    assert_eq!(body["total_frames"], 24_000);
    assert_eq!(body["codec"], "iamf/opus");

    let s = status(&app).await;
    assert_eq!(s["total_samples"], 24_000);
    assert_eq!(s["position"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn iamf_file_plays_to_its_exact_end() {
    let app = app();
    let (code, body) = load(&app, &vector("iamf/tests/data/test_000032.iamf")).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    send(&app, "POST", "/api/v1/transport/play", None).await;

    // While playing, the position moves forward within the file.
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mid = status(&app).await["position"].as_u64().unwrap();
    assert!(mid > 0 && mid <= 24_000, "position {mid}");

    let s = wait_for_state(&app, "Stopped", Duration::from_secs(3)).await;
    assert_eq!(s["transport_state"], "Stopped");
    assert_eq!(s["position"], 24_000);
    assert_eq!(s["underruns"], 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn iamf_file_seeks_then_plays_out() {
    let app = app();
    let (code, body) = load(&app, &vector("iamf/tests/data/test_000032.iamf")).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/transport/seek",
        Some(json!({ "position": 18_000 })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let pos = status(&app).await["position"].as_u64().unwrap();
        if pos == 18_000 {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "position {pos}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let s = wait_for_state(&app, "Stopped", Duration::from_secs(3)).await;
    assert_eq!(s["position"], 24_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn iamf_in_mp4_plays_to_its_end() {
    let app = app();
    let (code, body) = load(&app, &vector("core/tests/data/iamf/test_000003_f.mp4")).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["sample_rate"], 16_000);
    assert_eq!(body["total_frames"], 8_000);
    assert_eq!(body["codec"], "iamf/lpcm");

    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let s = wait_for_state(&app, "Stopped", Duration::from_secs(3)).await;
    assert_eq!(s["position"], 8_000);
}

#[tokio::test(flavor = "multi_thread")]
async fn aac_iamf_file_is_rejected() {
    let app = app();
    let (code, body) = load(&app, &vector("iamf/tests/data/test_000076.iamf")).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    assert!(body.to_string().contains("AAC"), "{body}");
}

#[path = "../../iamf/tests/common/iamf_writer.rs"]
mod iamf_writer;

#[tokio::test(flavor = "multi_thread")]
async fn a_mix_presentation_can_be_chosen() {
    use iamf_writer::{write, Element, Kind, Measured, Mix};
    let object = |id, azimuth| Element {
        id,
        kind: Kind::Object {
            azimuth,
            elevation: 0,
        },
        channels: vec![iamf_writer::sine(500.0, 9_600)],
    };
    let mix = |id, name, element, lkfs| Mix {
        id,
        label: Some(("en", name)),
        elements: vec![element],
        loudness: vec![Measured::Speakers(0, lkfs)],
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.iamf");
    let mixes = [mix(1, "Film", 1, -23.0), mix(2, "Commentary", 2, -18.0)];
    std::fs::write(&path, write(&[object(1, 30), object(2, -30)], &mixes)).unwrap();

    let app = app();
    let load = |id: Option<u32>| {
        let mut body = json!({ "file_path": path.to_string_lossy() });
        if let Some(id) = id {
            body["mix_presentation_id"] = id.into();
        }
        send(&app, "POST", "/api/v1/transport/load-file", Some(body))
    };
    let (code, body) = load(None).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["iamf"]["layout"], "stereo");
    assert_eq!(body["iamf"]["mix_presentation_id"], 1);
    assert_eq!(body["iamf"]["loudness_lkfs"], -23.0);
    assert_eq!(
        body["iamf"]["mix_presentations"][1],
        json!({ "id": 2, "names": [{ "language": "en", "name": "Commentary" }] })
    );

    let (code, body) = load(Some(2)).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(status(&app).await["iamf"]["mix_presentation_id"], 2);

    let (code, body) = load(Some(9)).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn other_files_have_no_mix_presentations() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    (0..960).for_each(|i| w.write_sample(i as i16).unwrap());
    w.finalize().unwrap();
    let app = app();
    let (code, body) = load(&app, &path).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["iamf"], Value::Null);
}
