// SPDX-License-Identifier: Apache-2.0

//! A speaker routed to a Snapcast client, end to end: the engine streams to
//! a protocol-level test client next to a null sink. In its own test binary
//! because the Snapcast server is installed process-wide.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tower::util::ServiceExt;

use audio_ninja::clock::Clock;
use audio_ninja::sink::snapcast::{self, proto, SnapcastServer, BUFFER_MS};
use audio_ninja_daemon::{api, AppState, OutputKind};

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
    for i in 0..96_000 {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    path
}

/// What the test client has received: message kind and, for wire chunks,
/// the chunk timestamp.
type Log = Arc<Mutex<Vec<(u16, i64)>>>;

async fn connect_client(addr: std::net::SocketAddr, id: &str) -> Log {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let hello = proto::Hello {
        id: id.into(),
        host_name: "test-speaker".into(),
        ..proto::Hello::default()
    };
    let json = serde_json::to_string(&hello).unwrap();
    stream
        .write_all(&proto::message(
            proto::HELLO,
            0,
            &proto::string_payload(&json),
        ))
        .await
        .unwrap();
    let log: Log = Arc::default();
    let sink = log.clone();
    tokio::spawn(async move {
        while let Ok((base, payload)) = proto::read_message(&mut stream).await {
            let ts = proto::parse_wire_chunk(&payload).map_or(0, |(ts, _)| ts);
            sink.lock().unwrap().push((base.kind, ts));
        }
    });
    log
}

fn count(log: &Log, kind: u16) -> usize {
    log.lock().unwrap().iter().filter(|m| m.0 == kind).count()
}

fn active(sinks: &Value, id: &str) -> Value {
    sinks["active"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} is not open: {sinks}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_speaker_on_snapcast_client_streams_and_pauses_cleanly() {
    let state = AppState::new(OutputKind::Null);
    let clock = state.engine.read().await.audio().clock();
    let server = SnapcastServer::new(clock.clone());
    assert!(snapcast::install(server.clone()).is_ok());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.serve(listener));
    let log = connect_client(addr, "spk").await;

    let app = Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route(
            "/api/v1/transport/playback-status",
            get(api::playback_status),
        )
        .with_state(state);

    // The connected client is listed as a one-channel sink.
    let mut listed = Value::Null;
    for _ in 0..100 {
        listed = send(&app, "GET", "/api/v1/sinks", None).await.1;
        if listed.to_string().contains("snapcast:spk") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let spk = listed["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "snapcast:spk")
        .unwrap_or_else(|| panic!("client not listed: {listed}"));
    assert_eq!(spk["kind"], "snapcast");
    assert_eq!(spk["capabilities"]["max_channels"], 1);

    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let routes = json!({"routes": [
        {"speaker_id": "FL", "sink_id": "null", "channel": 0},
        {"speaker_id": "FR", "sink_id": "snapcast:spk", "channel": 0},
    ]});
    let (code, body) = send(&app, "POST", "/api/v1/routing", Some(routes)).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    // A second channel does not exist on a Snapcast client.
    let bad = json!({"routes": [{"speaker_id": "FR", "sink_id": "snapcast:spk", "channel": 1}]});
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
    tokio::time::sleep(Duration::from_millis(500)).await;

    // Audio goes out ahead of time, stamped to play after the buffer.
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let snap = active(&sinks, "snapcast:spk");
    assert!(
        snap["queued_frames"].as_u64().unwrap() > 9_600,
        "≥ 200 ms ahead: {snap}"
    );
    let now = clock.now_ns();
    let last_ts = log
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m.0 == proto::WIRE_CHUNK)
        .map(|m| m.1)
        .expect("wire chunks");
    let ahead = last_ts + BUFFER_MS * 1_000_000 - now;
    assert!(
        (100_000_000..600_000_000).contains(&ahead),
        "last chunk plays {} ms from now",
        ahead / 1_000_000
    );

    // Pausing restarts the client's stream, so it stops at once.
    let headers = count(&log, proto::CODEC_HEADER);
    send(&app, "POST", "/api/v1/transport/pause", None).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        count(&log, proto::CODEC_HEADER) > headers,
        "flushed on pause"
    );
    let (_, status) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
    assert_eq!(status["transport_state"], "Paused");
    let paused_at = status["position"].as_u64().unwrap();
    assert!(paused_at > 0);
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    assert_eq!(active(&sinks, "snapcast:spk")["queued_frames"], 0);

    // Resuming refills every sink ahead of time: no underruns anywhere.
    send(&app, "POST", "/api/v1/transport/play", None).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    for id in ["null", "snapcast:spk"] {
        let a = active(&sinks, id);
        assert_eq!(a["underruns"], 0, "{a}");
        assert!(a["queued_frames"].as_u64().unwrap() > 9_600, "{a}");
    }
    let (_, status) = send(&app, "GET", "/api/v1/transport/playback-status", None).await;
    assert!(status["position"].as_u64().unwrap() > paused_at);
}
