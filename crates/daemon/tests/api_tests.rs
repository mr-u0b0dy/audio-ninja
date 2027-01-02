// SPDX-License-Identifier: Apache-2.0

//! Integration tests for daemon REST API endpoints

use axum::{
    body::Body,
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt; // for `oneshot`
use uuid::Uuid;

use audio_ninja_daemon::{AppState, OutputKind};

/// Helper to create app with test state
fn create_test_app() -> Router {
    use axum::routing::{delete, get, post};

    // Null output: tests never need an audio device.
    let app_state = AppState::new(OutputKind::Null);

    Router::new()
        .route("/api/v1/status", get(audio_ninja_daemon::api::status))
        .route("/api/v1/info", get(audio_ninja_daemon::api::info))
        .route("/api/v1/aes67", get(audio_ninja_daemon::api::aes67_status))
        .route(
            "/api/v1/transport/load-input",
            post(audio_ninja_daemon::api::load_live_input),
        )
        .route(
            "/api/v1/input/system",
            get(audio_ninja_daemon::api::system_audio_status),
        )
        .route("/api/v1/speakers", get(audio_ninja_daemon::speakers::list))
        .route(
            "/api/v1/speakers/discover",
            post(audio_ninja_daemon::speakers::discover),
        )
        .route(
            "/api/v1/speakers/{id}",
            get(audio_ninja_daemon::speakers::get_one),
        )
        .route(
            "/api/v1/speakers/{id}",
            delete(audio_ninja_daemon::speakers::remove),
        )
        .route("/api/v1/layout", get(audio_ninja_daemon::api::get_layout))
        .route("/api/v1/layout", post(audio_ninja_daemon::api::set_layout))
        .route(
            "/api/v1/transport/play",
            post(audio_ninja_daemon::api::transport_play),
        )
        .route(
            "/api/v1/transport/pause",
            post(audio_ninja_daemon::api::transport_pause),
        )
        .route(
            "/api/v1/transport/stop",
            post(audio_ninja_daemon::api::transport_stop),
        )
        .route(
            "/api/v1/transport/status",
            get(audio_ninja_daemon::api::transport_status),
        )
        .route(
            "/api/v1/transport/load-file",
            post(audio_ninja_daemon::api::load_audio_file),
        )
        .route(
            "/api/v1/transport/playback-status",
            get(audio_ninja_daemon::api::playback_status),
        )
        .route(
            "/api/v1/calibration/start",
            post(audio_ninja_daemon::api::calibration_start),
        )
        .route(
            "/api/v1/calibration/status",
            get(audio_ninja_daemon::api::calibration_status),
        )
        .route(
            "/api/v1/calibration/apply",
            post(audio_ninja_daemon::api::calibration_apply),
        )
        .route(
            "/api/v1/calibration/cancel",
            post(audio_ninja_daemon::api::calibration_cancel),
        )
        .route(
            "/api/v1/transport/mode",
            post(audio_ninja_daemon::api::set_transport_mode),
        )
        .route("/api/v1/stats", get(audio_ninja_daemon::api::stats))
        .route(
            "/api/v1/stats/latency",
            get(audio_ninja_daemon::api::stats_latency),
        )
        .route(
            "/api/v1/stats/daemon",
            get(audio_ninja_daemon::api::stats_daemon),
        )
        .route(
            "/api/v1/stats/sync",
            get(audio_ninja_daemon::speakers::sync),
        )
        .route(
            "/api/v1/stats/audio-levels",
            get(audio_ninja_daemon::api::stats_audio_levels),
        )
        .route(
            "/api/v1/speakers/{id}/stats",
            get(audio_ninja_daemon::speakers::stats),
        )
        .route(
            "/api/v1/processing",
            get(audio_ninja_daemon::api::get_processing)
                .post(audio_ninja_daemon::api::set_processing),
        )
        .with_state(app_state)
}

/// Write a 1 kHz stereo 16-bit WAV with `frames` frames.
fn tone_wav(frames: usize) -> tempfile::NamedTempFile {
    let file = tempfile::Builder::new().suffix(".wav").tempfile().unwrap();
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(file.path(), spec).unwrap();
    for i in 0..frames {
        let s = (0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin() * 32767.0)
            as i16;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    file
}

/// POST a file path to load-file and return the response status.
async fn load(app: &Router, path: &std::path::Path) -> StatusCode {
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::to_vec(&json!({ "file_path": path.to_string_lossy() })).unwrap(),
        ))
        .unwrap();
    app.clone().oneshot(request).await.unwrap().status()
}

/// Helper to parse JSON response body
async fn json_body(body: Body) -> Value {
    let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn test_status_endpoint() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/status")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert_eq!(body["status"], "running");
    assert!(body["version"].is_string());
    assert!(body["uptime_secs"].is_number());
}

#[tokio::test]
async fn test_aes67_endpoint_when_off() {
    let app = create_test_app();
    let request = Request::builder()
        .uri("/api/v1/aes67")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response.into_body()).await;
    assert_eq!(body, serde_json::json!({ "enabled": false }));
}

/// An unknown input device is refused without touching the engine. (No
/// test opens a real input: that would record from the machine.)
#[tokio::test]
async fn test_load_input_unknown_device() {
    let app = create_test_app();
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-input")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"device": "no such input device 7f3a", "sample_rate": 48000}"#,
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_body(response.into_body()).await;
    let error = body["error"].as_str().unwrap();
    assert!(
        error.contains("no such input device 7f3a") || error.contains("audio backends"),
        "{error}"
    );
}

/// Whether or not this machine has sound, it says what to do. (Capturing it
/// is tested in the core, against a simulated sound server.)
#[tokio::test]
async fn test_system_audio_status() {
    let request = Request::builder()
        .uri("/api/v1/input/system")
        .body(Body::empty())
        .unwrap();
    let response = create_test_app().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response.into_body()).await;
    assert!(!body["guidance"].as_str().unwrap().is_empty(), "{body}");
    assert_eq!(body["available"], !body["device"].is_null(), "{body}");
}

#[tokio::test]
async fn test_info_endpoint() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/info")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert_eq!(body["name"], "Audio Ninja Engine");
    assert!(body["features"].is_array());
    assert!(body["features"].as_array().unwrap().len() >= 4);
    // There, and null: network speakers are off unless someone turns them on.
    assert_eq!(body.get("speaker_port"), Some(&serde_json::Value::Null));
}

#[tokio::test]
async fn test_list_speakers_empty() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/speakers")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body.is_array());
    assert_eq!(body.as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn test_discover_speakers() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/speakers/discover")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn test_get_speaker_not_found() {
    let app = create_test_app();
    let id = Uuid::new_v4();

    let request = Request::builder()
        .uri(format!("/api/v1/speakers/{}", id))
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_remove_speaker_not_found() {
    let app = create_test_app();
    let id = Uuid::new_v4();

    let request = Request::builder()
        .method("DELETE")
        .uri(format!("/api/v1/speakers/{}", id))
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_get_layout_not_found() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_set_layout_stereo() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "stereo"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_set_layout_5_1() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "5.1"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_set_layout_invalid_preset() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "invalid"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_set_layout_custom() {
    let app = create_test_app();

    let speaker_id = Uuid::new_v4();
    let layout_request = json!({
        "speakers": [
            {
                "speaker_id": speaker_id,
                "azimuth": 0.0,
                "elevation": 0.0,
                "distance": 1.0
            }
        ]
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Fetch and verify layout exists
    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert_eq!(body["name"], "custom");
    assert_eq!(body["speakers"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn test_transport_play_without_file_conflicts() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/play")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::CONFLICT);
    let body = json_body(response.into_body()).await;
    assert_eq!(body["error"], "no file loaded");
}

#[tokio::test]
async fn test_transport_play_after_load() {
    let app = create_test_app();
    let wav = tone_wav(48_000);
    assert_eq!(load(&app, wav.path()).await, StatusCode::OK);

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/play")
        .body(Body::empty())
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let request = Request::builder()
        .uri("/api/v1/transport/status")
        .body(Body::empty())
        .unwrap();
    let body = json_body(app.oneshot(request).await.unwrap().into_body()).await;
    assert_eq!(body["state"], "Playing");
    assert!(body["file"].as_str().is_some(), "{body}");
    assert_eq!(body["live"], serde_json::Value::Null);
}

#[tokio::test]
async fn test_transport_pause() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/pause")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_transport_stop() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/stop")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_transport_status() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/transport/status")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["state"].is_string());
}

#[tokio::test]
async fn test_calibration_start_needs_a_layout() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/calibration/start")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    // The full run is covered by calibration_tests.rs.
    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_calibration_status() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/calibration/status")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert_eq!(body["state"], "idle");
    assert_eq!(body["running"], false);
    assert!(body["progress"].is_number());
    assert_eq!(body["measurements"], 0);
    assert!(body["results"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn test_calibration_apply_without_session() {
    let app = create_test_app();

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/calibration/apply")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::CONFLICT);
}

#[tokio::test]
async fn test_stats() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/stats")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["total_speakers"].is_number());
    assert!(body["online_speakers"].is_number());
    assert!(body["transport_state"].is_string());
    assert!(body["has_layout"].is_boolean());
}

#[tokio::test]
async fn test_speaker_stats_not_found() {
    let app = create_test_app();
    let id = Uuid::new_v4();

    let request = Request::builder()
        .uri(format!("/api/v1/speakers/{}/stats", id))
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_layout_workflow() {
    let app = create_test_app();

    // Initially no layout
    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // Set stereo layout
    let layout_request = json!({
        "preset": "stereo"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Now layout should exist
    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["speakers"].is_array());
}

#[tokio::test]
async fn test_transport_state_workflow() {
    let app = create_test_app();
    let wav = tone_wav(48_000);
    assert_eq!(load(&app, wav.path()).await, StatusCode::OK);

    // Check initial state
    let request = Request::builder()
        .uri("/api/v1/transport/status")
        .body(Body::empty())
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response.into_body()).await;
    assert_eq!(body["state"], "Stopped");

    // Play
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/play")
        .body(Body::empty())
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Pause
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/pause")
        .body(Body::empty())
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Stop
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/stop")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_load_file_not_found() {
    let app = create_test_app();

    let load_request = json!({
        "file_path": "/nonexistent/file.wav"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_load_file_success() {
    use std::io::Write;
    use tempfile::NamedTempFile;

    // Create minimal WAV file (44 bytes header)
    let mut temp = NamedTempFile::new().unwrap();
    // RIFF header
    temp.write_all(b"RIFF").unwrap();
    temp.write_all(&(36u32).to_le_bytes()).unwrap(); // file size - 8
                                                     // WAVE header
    temp.write_all(b"WAVE").unwrap();
    // fmt subchunk
    temp.write_all(b"fmt ").unwrap();
    temp.write_all(&(16u32).to_le_bytes()).unwrap(); // subchunk1 size
    temp.write_all(&(1u16).to_le_bytes()).unwrap(); // audio format (PCM)
    temp.write_all(&(2u16).to_le_bytes()).unwrap(); // channels (stereo)
    temp.write_all(&(48000u32).to_le_bytes()).unwrap(); // sample rate
    temp.write_all(&(192000u32).to_le_bytes()).unwrap(); // byte rate
    temp.write_all(&(4u16).to_le_bytes()).unwrap(); // block align
    temp.write_all(&(16u16).to_le_bytes()).unwrap(); // bits per sample
                                                     // data chunk
    temp.write_all(b"data").unwrap();
    temp.write_all(&(0u32).to_le_bytes()).unwrap(); // data size
    temp.flush().unwrap();

    let app = create_test_app();
    let load_request = json!({
        "file_path": temp.path().to_string_lossy().to_string()
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert_eq!(body["success"], true);
    assert!(body["file"].is_string());
    assert_eq!(body["status"], "loaded");
}

#[tokio::test]
async fn test_playback_status_after_load() {
    use std::io::Write;
    use tempfile::NamedTempFile;

    // Create minimal WAV file
    let mut temp = NamedTempFile::new().unwrap();
    temp.write_all(b"RIFF").unwrap();
    temp.write_all(&(36u32).to_le_bytes()).unwrap();
    temp.write_all(b"WAVE").unwrap();
    temp.write_all(b"fmt ").unwrap();
    temp.write_all(&(16u32).to_le_bytes()).unwrap();
    temp.write_all(&(1u16).to_le_bytes()).unwrap(); // PCM
    temp.write_all(&(2u16).to_le_bytes()).unwrap(); // stereo
    temp.write_all(&(48000u32).to_le_bytes()).unwrap(); // 48kHz
    temp.write_all(&(192000u32).to_le_bytes()).unwrap();
    temp.write_all(&(4u16).to_le_bytes()).unwrap();
    temp.write_all(&(16u16).to_le_bytes()).unwrap();
    // data chunk
    temp.write_all(b"data").unwrap();
    temp.write_all(&(0u32).to_le_bytes()).unwrap();
    temp.flush().unwrap();

    let app = create_test_app();

    // Load file
    let load_request = json!({
        "file_path": temp.path().to_string_lossy().to_string()
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let _response = app.clone().oneshot(request).await.unwrap();

    // Get playback status
    let request = Request::builder()
        .uri("/api/v1/transport/playback-status")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["file"].is_string());
    assert_eq!(body["sample_rate"], 48000);
    assert!(body["total_samples"].is_number());
}

#[tokio::test]
async fn test_load_wav_file() {
    use std::io::Write;

    let app = create_test_app();

    // Create a minimal valid WAV file
    let mut temp_file = tempfile::NamedTempFile::new().unwrap();
    let wav_header = [
        // RIFF header
        b'R', b'I', b'F', b'F', 0x24, 0x00, 0x00, 0x00, // file size - 8
        b'W', b'A', b'V', b'E', // fmt chunk
        b'f', b'm', b't', b' ', 0x10, 0x00, 0x00, 0x00, // fmt chunk size
        0x01, 0x00, // audio format (PCM)
        0x02, 0x00, // channels (2)
        0x80, 0xBB, 0x00, 0x00, // sample rate (48000)
        0x00, 0xEE, 0x02, 0x00, // byte rate
        0x04, 0x00, // block align
        0x10, 0x00, // bits per sample (16)
        // data chunk
        b'd', b'a', b't', b'a', 0x00, 0x00, 0x00, 0x00, // data size
    ];
    temp_file.write_all(&wav_header).unwrap();
    temp_file.flush().unwrap();

    let file_path = temp_file.path().to_str().unwrap();

    let load_request = json!({
        "file_path": file_path
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify playback status reflects parsed metadata
    let request = Request::builder()
        .uri("/api/v1/transport/playback-status")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    let body = json_body(response.into_body()).await;
    assert_eq!(body["sample_rate"], 48000);
    assert!(body["total_samples"].is_number());
}

#[tokio::test]
async fn test_load_invalid_file() {
    let app = create_test_app();

    let load_request = json!({
        "file_path": "/nonexistent/file.wav"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_load_unsupported_format() {
    use std::io::Write;

    let app = create_test_app();

    // Create a file with unknown format
    let mut temp_file = tempfile::NamedTempFile::new().unwrap();
    temp_file.write_all(b"JUNKDATAINVALIDFORMAT").unwrap();
    temp_file.flush().unwrap();

    let file_path = temp_file.path().to_str().unwrap();

    let load_request = json!({
        "file_path": file_path
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/transport/load-file")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&load_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    // Unrecognized formats are rejected with a reason.
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = json_body(response.into_body()).await;
    assert!(body["error"].as_str().unwrap().contains("unsupported"));
}

// ===== New Stats Sub-Endpoint Tests =====

#[tokio::test]
async fn test_stats_latency() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/stats/latency")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["min_ms"].is_number());
    assert!(body["max_ms"].is_number());
    assert!(body["mean_ms"].is_number());
    assert!(body["stddev_ms"].is_number());
    assert!(body["samples"].is_array());
    // Nothing is playing: no output path yet, no timeline.
    assert!(body["sinks"].is_array());
    assert!(body["timeline_error_ms"].is_null());
    assert!(body["speaker_count"].is_number());
}

#[tokio::test]
async fn test_stats_daemon() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/stats/daemon")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["cpu_percent"].is_number());
    assert!(body["memory_mb"].is_number());
    assert!(body["uptime_secs"].is_number());
    assert!(body["pid"].is_number());
    assert!(body["version"].is_string());
}

/// On every system, not only on Linux.
#[tokio::test]
async fn test_stats_daemon_measures_itself() {
    let app = create_test_app();
    let stats = || async {
        let request = Request::builder()
            .uri("/api/v1/stats/daemon")
            .body(Body::empty())
            .unwrap();
        json_body(app.clone().oneshot(request).await.unwrap().into_body()).await
    };
    let memory = stats().await["memory_mb"].as_f64().unwrap();
    assert!((1.0..4096.0).contains(&memory), "{memory} MB");

    // Other tests ask too, so one answer may cover too short a time.
    let mut cpu = 0.0;
    for _ in 0..10 {
        let busy = std::time::Instant::now();
        while busy.elapsed() < std::time::Duration::from_millis(300) {
            std::hint::spin_loop();
        }
        cpu = stats().await["cpu_percent"].as_f64().unwrap();
        if cpu > 0.0 {
            break;
        }
    }
    assert!(cpu > 0.0);
}

/// The mode is what is loaded, whatever is asked for.
#[tokio::test]
async fn test_transport_mode_follows_what_is_loaded() {
    let app = create_test_app();
    let ask = |mode: &str| {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/transport/mode")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "mode": mode }).to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    assert_eq!(ask("file").await.unwrap().status(), StatusCode::OK);
    let refused = ask("stream").await.unwrap();
    assert_eq!(refused.status(), StatusCode::CONFLICT);
    let why = json_body(refused.into_body()).await;
    assert!(why["error"].as_str().unwrap().contains("load an input"));
    assert_eq!(ask("mixed").await.unwrap().status(), StatusCode::CONFLICT);
    assert_eq!(ask("x").await.unwrap().status(), StatusCode::BAD_REQUEST);

    let request = Request::builder()
        .uri("/api/v1/transport/playback-status")
        .body(Body::empty())
        .unwrap();
    let status = json_body(app.clone().oneshot(request).await.unwrap().into_body()).await;
    assert_eq!(status["mode"], "FilePlayback");
}

#[tokio::test]
async fn test_stats_sync() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/stats/sync")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["speakers"].is_array());
    assert!(body["overall_status"].is_string());
    assert_eq!(body["overall_status"], "no_speakers");
}

#[tokio::test]
async fn test_stats_audio_levels() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/stats/audio-levels")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = json_body(response.into_body()).await;
    assert!(body["input_db_left"].is_number());
    assert!(body["input_db_right"].is_number());
    assert!(body["output_db_left"].is_number());
    assert!(body["output_db_right"].is_number());
    assert!(body["per_speaker_db"].is_array());
    assert!(body["clipping"].is_boolean());
    assert_eq!(body["source"], "engine");
    // Nothing playing: levels sit at the floor.
    assert_eq!(body["output_db_left"], -120.0);
}

#[tokio::test]
async fn test_processing_defaults_and_update() {
    let app = create_test_app();

    let request = Request::builder()
        .uri("/api/v1/processing")
        .body(Body::empty())
        .unwrap();
    let body = json_body(app.clone().oneshot(request).await.unwrap().into_body()).await;
    assert!(body["loudness"].is_null());
    assert!(body["drc"].is_null());
    assert_eq!(body["headroom_db"], 3.0);
    assert_eq!(body["binaural"], false);

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/processing")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"drc":"music","headroom_db":6}"#))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let request = Request::builder()
        .uri("/api/v1/processing")
        .body(Body::empty())
        .unwrap();
    let body = json_body(app.oneshot(request).await.unwrap().into_body()).await;
    assert_eq!(body["drc"], "music");
    assert_eq!(body["headroom_db"], 6.0);
}

#[tokio::test]
async fn test_tone_controls() {
    let app = create_test_app();
    let post = |body: serde_json::Value| {
        let request = Request::post("/api/v1/processing")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        app.clone().oneshot(request)
    };
    let get = || Request::get("/api/v1/processing").body(Body::empty());

    let body = json_body(
        app.clone()
            .oneshot(get().unwrap())
            .await
            .unwrap()
            .into_body(),
    )
    .await;
    let flat = json!({
        "enabled": true, "bass_db": 0.0, "treble_db": 0.0, "equalizer_db": vec![0.0; 10]
    });
    assert_eq!(body["tone"], flat);

    let bands = [3.0, 2.0, 0.0, 0.0, -1.5, 0.0, 0.0, 0.0, 1.0, 12.0];
    let tone = json!({ "bass_db": 4.0, "treble_db": -2.0, "equalizer_db": bands });
    let response = post(json!({ "tone": tone })).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(
        app.clone()
            .oneshot(get().unwrap())
            .await
            .unwrap()
            .into_body(),
    )
    .await;
    assert_eq!(body["tone"]["enabled"], true);
    assert_eq!(body["tone"]["bass_db"], 4.0);
    assert_eq!(body["tone"]["equalizer_db"], json!(bands));

    // Nine sliders, or one that doesn't go that far.
    let response = post(json!({ "tone": { "equalizer_db": vec![0.0; 9] } })).await;
    assert!(response.unwrap().status().is_client_error());
}

#[tokio::test]
async fn test_processing_rejects_invalid() {
    let app = create_test_app();

    for bad in [
        r#"{"tone":{"bass_db":13}}"#,
        r#"{"tone":{"equalizer_db":[0,0,0,0,0,-20,0,0,0,0]}}"#,
        r#"{"headroom_db":50}"#,
        r#"{"loudness":{"custom":{"lufs":12}}}"#,
    ] {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/processing")
            .header("content-type", "application/json")
            .body(Body::from(bad))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bad}");
        let body = json_body(response.into_body()).await;
        assert!(body["error"].is_string());
    }

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/processing")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"loudness":{"custom":{"lufs":-16}}}"#))
        .unwrap();
    assert_eq!(app.oneshot(request).await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn test_set_layout_7_1() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "7.1"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_set_layout_7_1_4() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "7.1.4"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify layout has correct speaker count (7.1 = 8 + 4 height = 12)
    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response.into_body()).await;
    assert_eq!(body["speakers"].as_array().unwrap().len(), 12);
}

#[tokio::test]
async fn test_set_layout_9_1_6() {
    let app = create_test_app();

    let layout_request = json!({
        "preset": "9.1.6"
    });

    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/layout")
        .header("content-type", "application/json")
        .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
        .unwrap();

    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    // Verify layout: 7.1.4 = 12 + 2 wide + 2 top side = 16
    let request = Request::builder()
        .uri("/api/v1/layout")
        .body(Body::empty())
        .unwrap();

    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_body(response.into_body()).await;
    assert_eq!(body["speakers"].as_array().unwrap().len(), 16);
}

#[tokio::test]
async fn test_set_layout_all_presets() {
    // Verify all supported presets are accepted
    let presets = vec![
        "stereo", "2.0", "2.1", "3.1", "4.0", "5.1", "5.1.2", "7.1", "7.1.4", "9.1.6",
    ];

    for preset in presets {
        let app = create_test_app();

        let layout_request = json!({ "preset": preset });

        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/layout")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::to_vec(&layout_request).unwrap()))
            .unwrap();

        let response = app.oneshot(request).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "Layout preset '{}' should be accepted",
            preset
        );
    }
}

fn device_app() -> axum::Router {
    use audio_ninja_daemon::api;
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/input/devices", get(api::list_input_devices))
        .route("/input/select", post(api::select_input_source))
        .route("/input/status", get(api::input_status))
        .route("/output/devices", get(api::list_output_devices))
        .route("/output/select", post(api::select_output_device))
        .route("/output/status", get(api::output_status))
        .with_state(AppState::new(OutputKind::Null))
}

async fn ask(app: &axum::Router, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder().uri(uri);
    let req = match body {
        None => req.body(Body::empty()),
        Some(body) => req
            .method("POST")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string())),
    };
    let resp = app.clone().oneshot(req.unwrap()).await.unwrap();
    let code = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (code, serde_json::from_slice(&bytes).unwrap_or_default())
}

/// What the list of inputs calls a device is what chooses it: what the
/// computer plays is always there, other inputs only where there are some.
#[tokio::test]
async fn test_listed_inputs_can_be_chosen() {
    let (code, inputs) = ask(&device_app(), "/input/devices", None).await;
    assert_eq!(code, StatusCode::OK);
    let inputs = inputs.as_array().unwrap();
    assert_eq!(inputs[0]["id"], "system");
    for input in inputs {
        // By its id or its name, also when the list was never asked for.
        for key in ["id", "name"] {
            let app = device_app();
            let choice = serde_json::json!({ "source_id": input[key] });
            let (code, chosen) = ask(&app, "/input/select", Some(choice)).await;
            assert_eq!(code, StatusCode::OK, "{key} of {input}");
            assert_eq!(chosen["device"], input["name"]);
            let (_, status) = ask(&app, "/input/status", None).await;
            assert_eq!(status["device"], input["name"]);
        }
    }
    let choice = serde_json::json!({ "source_id": "input_999" });
    let (code, _) = ask(&device_app(), "/input/select", Some(choice)).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}

/// Computers that run tests may have no output: then only the refusal is
/// tested.
#[tokio::test]
async fn test_listed_outputs_can_be_chosen() {
    let (code, outputs) = ask(&device_app(), "/output/devices", None).await;
    assert_eq!(code, StatusCode::OK);
    for output in outputs.as_array().unwrap() {
        let app = device_app();
        let choice = serde_json::json!({ "device_id": output["id"] });
        let (code, chosen) = ask(&app, "/output/select", Some(choice)).await;
        assert_eq!(code, StatusCode::OK, "{output}");
        assert_eq!(chosen["device"], output["name"]);
        assert_eq!(chosen["channels"], output["max_channels"]);
    }
    let choice = serde_json::json!({ "device_id": "output_999" });
    let (code, body) = ask(&device_app(), "/output/select", Some(choice)).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("output_999"), "{error}");
}

/// While a calibration measures, the output stays, and nobody is told
/// otherwise. No device is needed: that comes before looking for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_an_output_cannot_be_chosen_during_a_calibration() {
    use audio_ninja_daemon::api;
    use axum::routing::{get, post};
    struct Silence;
    impl audio_ninja::input::Recorder for Silence {
        fn sample_rate(&self) -> u32 {
            48_000
        }
        fn read_from(&self, _: usize) -> Result<Vec<f32>, audio_ninja::input::InputError> {
            Ok(Vec::new())
        }
        fn finish(self: Box<Self>) -> Result<Vec<f32>, audio_ninja::input::InputError> {
            Ok(Vec::new())
        }
    }
    let state = AppState::new(OutputKind::Null)
        .with_recorder(std::sync::Arc::new(|_, _, _| Ok(Box::new(Silence))));
    let app = axum::Router::new()
        .route("/layout", post(api::set_layout))
        .route("/calibration/start", post(api::calibration_start))
        .route("/calibration/cancel", post(api::calibration_cancel))
        .route("/output/select", post(api::select_output_device))
        .route("/output/status", get(api::output_status))
        .with_state(state);
    let stereo = Some(json!({ "preset": "stereo" }));
    assert_eq!(ask(&app, "/layout", stereo).await.0, StatusCode::OK);
    let (code, _) = ask(&app, "/calibration/start", Some(json!({}))).await;
    assert_eq!(code, StatusCode::ACCEPTED);

    let choice = Some(json!({ "device_id": "output_0" }));
    let (code, body) = ask(&app, "/output/select", choice).await;
    assert_eq!(code, StatusCode::CONFLICT, "{body}");
    let error = body["error"].as_str().unwrap();
    assert!(error.contains("a calibration is running"), "{error}");
    let (_, status) = ask(&app, "/output/status", None).await;
    assert_eq!(status["active"], false, "{status}");
    let (code, _) = ask(&app, "/calibration/cancel", Some(json!({}))).await;
    assert_eq!(code, StatusCode::OK);
}
