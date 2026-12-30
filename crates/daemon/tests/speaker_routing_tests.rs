// SPDX-License-Identifier: Apache-2.0

//! A speaker routed to an Audio Ninja network speaker, end to end: the
//! engine streams over UDP to the reference speaker (on a null output),
//! which keeps its clock in step and plays on time. In its own test binary
//! because the speaker server is installed process-wide.

use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::sink::rtp::{self, RtpServer};
use audio_ninja::sink::SinkCodec;
use audio_ninja::speaker::{Speaker, SpeakerConfig};
use audio_ninja_daemon::{api, speakers, AppState, OutputKind};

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

fn stereo_tone(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("stereo.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48_000 * 4) {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    path
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_speaker_on_network_speaker_plays_on_time() {
    let state = AppState::new(OutputKind::Null);
    let state_audio = state.engine.read().await.audio();
    let clock = state_audio.clock();

    let ts = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let ts_port = ts.local_addr().unwrap().port();
    tokio::spawn(audio_ninja::timesync::serve(ts, clock.clone()));
    let server = RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), ts_port).unwrap();
    let addr = server.local_addr().unwrap();
    assert!(rtp::install(server.clone()).is_ok());
    tokio::spawn(server.serve());

    let speaker = Speaker::start(SpeakerConfig {
        server: addr,
        id: "den".into(),
        name: "Den".into(),
        output: Some("null:1".into()),
        request: None,
    })
    .await
    .unwrap();

    let app = Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/sinks/codec", post(api::set_sink_codec))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route("/api/v1/speakers", get(speakers::list))
        .route(
            "/api/v1/speakers/{id}",
            get(speakers::get_one).delete(speakers::remove),
        )
        .route("/api/v1/speakers/{id}/stats", get(speakers::stats))
        .route("/api/v1/stats", get(api::stats))
        .route("/api/v1/stats/sync", get(speakers::sync))
        .route("/api/v1/stats/latency", get(api::stats_latency))
        .with_state(state);

    // The speaker is listed as a one-channel sink.
    let mut listed = Value::Null;
    for _ in 0..100 {
        listed = send(&app, "GET", "/api/v1/sinks", None).await.1;
        if listed.to_string().contains("rtp:den") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let den = listed["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "rtp:den")
        .unwrap_or_else(|| panic!("speaker not listed: {listed}"));
    assert_eq!(den["kind"], "network_speaker");
    assert_eq!(den["name"], "Den (network speaker)");
    assert_eq!(den["capabilities"]["max_channels"], 1);

    // And as a speaker. Nothing plays on it yet.
    let (_, speakers) = send(&app, "GET", "/api/v1/speakers", None).await;
    let den = json!({"id": "rtp:den", "name": "Den (network speaker)",
                     "kind": "network_speaker", "online": true, "playing": false});
    assert_eq!(speakers, json!([den]));
    let (code, one) = send(&app, "GET", "/api/v1/speakers/rtp:den", None).await;
    assert_eq!((code, one), (StatusCode::OK, den));
    let (code, _) = send(&app, "GET", "/api/v1/speakers/rtp:den/stats", None).await;
    assert_eq!(code, StatusCode::CONFLICT);
    let (code, _) = send(&app, "DELETE", "/api/v1/speakers/rtp:den", None).await;
    assert_eq!(code, StatusCode::CONFLICT);
    let (_, stats) = send(&app, "GET", "/api/v1/stats", None).await;
    assert_eq!(stats["total_speakers"], 1);
    assert_eq!(stats["online_speakers"], 1);
    let (_, sync) = send(&app, "GET", "/api/v1/stats/sync", None).await;
    assert_eq!(sync["overall_status"], "no_speakers");

    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let routes = json!({"routes": [
        {"speaker_id": "FL", "sink_id": "null", "channel": 0},
        {"speaker_id": "FR", "sink_id": "rtp:den", "channel": 0},
    ]});
    let (code, body) = send(&app, "POST", "/api/v1/routing", Some(routes)).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let bad = json!({"routes": [{"speaker_id": "FR", "sink_id": "rtp:den", "channel": 1}]});
    let (code, _) = send(&app, "POST", "/api/v1/routing", Some(bad)).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    let dir = tempfile::tempdir().unwrap();
    let path = stereo_tone(&dir);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": path.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    send(&app, "POST", "/api/v1/transport/play", None).await;

    // The speaker plays, on time.
    for _ in 0..100 {
        let st = speaker.status();
        if st.playout.playing && st.playout.sync_error_ms.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let status = speaker.status();
    assert!(status.connected && status.clock_synced, "{status:?}");
    assert!(status.playout.playing, "{status:?}");
    let err = status.playout.sync_error_ms.unwrap();
    assert!(err.abs() < 2.0, "timing {err} ms: {status:?}");
    assert_eq!(status.playout.lost_frames, 0, "{status:?}");
    assert_eq!(status.output.as_deref(), Some("null:1"));

    // The numbers about it are real ones.
    let (_, speakers) = send(&app, "GET", "/api/v1/speakers", None).await;
    assert_eq!(speakers[0]["playing"], true, "{speakers}");
    let (code, stats) = send(&app, "GET", "/api/v1/speakers/rtp:den/stats", None).await;
    assert_eq!(code, StatusCode::OK, "{stats}");
    assert_eq!(stats["id"], "rtp:den");
    let latency = stats["total_latency_ms"].as_f64().unwrap();
    assert!(latency > 0.0, "{stats}");
    let (_, sync) = send(&app, "GET", "/api/v1/stats/sync", None).await;
    assert_eq!(sync["speakers"][0]["id"], "rtp:den", "{sync}");
    assert!(sync["speakers"][0]["sync_error_ms"].is_number(), "{sync}");
    let (_, all) = send(&app, "GET", "/api/v1/stats/latency", None).await;
    assert_eq!(all["speaker_count"], 1, "{all}");
    assert!(all["mean_ms"].as_f64().unwrap() > 0.0, "{all}");

    // Pausing stops the speaker at once: the stream restarts.
    send(&app, "POST", "/api/v1/transport/pause", None).await;
    let mut stopped = false;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        if !speaker.status().playout.playing {
            stopped = true;
            break;
        }
    }
    assert!(stopped, "still playing after pause: {:?}", speaker.status());

    // Resuming plays again, on time.
    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    let status = speaker.status();
    assert!(status.playout.playing, "{status:?}");
    let err = status.playout.sync_error_ms.unwrap();
    assert!(err.abs() < 2.0, "timing {err} ms after resume: {status:?}");
    assert_eq!(status.playout.codec, Some(SinkCodec::Pcm));

    // Changing over to Opus while playing: the speaker carries on with it,
    // on time, and the rest of this test runs on Opus.
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/sinks/codec",
        Some(json!({"sink_id": "rtp:den", "codec": "opus"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(body["codec"]["active"], "opus", "{body}");
    tokio::time::sleep(Duration::from_millis(800)).await;
    let status = speaker.status();
    assert!(status.playout.playing, "{status:?}");
    assert_eq!(status.playout.codec, Some(SinkCodec::Opus));
    let err = status.playout.sync_error_ms.unwrap();
    assert!(err.abs() < 2.0, "timing {err} ms with Opus: {status:?}");
    let listed = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let den = listed["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "rtp:den")
        .unwrap();
    assert_eq!(
        den["codec"],
        json!({"selected": "opus", "active": "opus", "available": ["pcm", "opus"]})
    );

    // A live input through the same routes: the speaker's lead time is
    // part of the latency held, so past the first second the input slips
    // (almost) nothing and the speaker stays on time.
    let (mut writer, input) = audio_ninja::live::channel("test input", 48_000, 2, 30);
    let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let feeding = {
        let alive = alive.clone();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut sent = 0usize;
            while alive.load(std::sync::atomic::Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
                let due = (start.elapsed().as_secs_f64() * 48_000.0) as usize;
                let chunk: Vec<f32> = (sent..due)
                    .flat_map(|i| {
                        let v = 0.1 * (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin();
                        [v, v]
                    })
                    .collect();
                writer.push(&chunk, 2, |x| x);
                sent = due;
            }
        })
    };
    let audio = state_audio.clone();
    tokio::task::spawn_blocking(move || audio.load_live(input))
        .await
        .unwrap()
        .unwrap();
    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let lost_before = speaker.status().playout.lost_frames;
    let slipped_before = state_audio.snapshot().live.unwrap().stats.slipped_frames;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let status = speaker.status();
    assert!(status.playout.playing, "live: {status:?}");
    let err = status.playout.sync_error_ms.unwrap();
    assert!(err.abs() < 2.0, "live timing {err} ms: {status:?}");
    assert_eq!(status.playout.lost_frames, lost_before, "{status:?}");
    let live = state_audio.snapshot().live.unwrap();
    assert_eq!(live.stats.underflows, 0, "{live:?}");
    let slipped = (live.stats.slipped_frames - slipped_before).abs();
    assert!(slipped <= 5, "slipped {slipped} frames in 1.5 s: {live:?}");
    alive.store(false, std::sync::atomic::Ordering::Release);
    feeding.join().unwrap();
    speaker.stop().await;
}
