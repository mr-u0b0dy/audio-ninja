// SPDX-License-Identifier: Apache-2.0

//! Two speakers routed to the AES67 stream's channels through the API: the
//! engine's audio arrives as contiguous 1 ms L24 packets with both channels.
//! In its own test binary because the stream is installed process-wide.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::ptp::{PtpClock, PtpConfig, PtpMode};
use audio_ninja::sink::aes67::{self, Aes67Config, Aes67Stream};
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

fn free_local() -> SocketAddr {
    UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}

/// Left a 1 kHz tone, right silent.
fn left_tone(dir: &tempfile::TempDir, rate: u32) -> std::path::PathBuf {
    let path = dir.path().join(format!("left-{rate}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(rate * 2) {
        let s = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin();
        w.write_sample(s).unwrap();
        w.write_sample(0.0f32).unwrap();
    }
    w.finalize().unwrap();
    path
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_speakers_on_aes67_channels_stream() {
    let state = AppState::new(OutputKind::Null);
    let clock = state.engine.read().await.audio().clock();
    let mut pc = PtpConfig::multicast(PtpMode::Lead, 0, Ipv4Addr::LOCALHOST);
    pc.event_bind = free_local();
    pc.general_bind = free_local();
    pc.event_dest = free_local();
    pc.general_dest = free_local();
    let ptp = PtpClock::start(pc, clock.clone()).unwrap();

    let rx = UdpSocket::bind("127.0.0.1:0").unwrap();
    rx.set_nonblocking(true).unwrap();
    let rx = tokio::net::UdpSocket::from_std(rx).unwrap();
    let mut config = Aes67Config::new(rx.local_addr().unwrap(), 2, "Test");
    config.source = Some(Ipv4Addr::LOCALHOST);
    config.sap_dest = free_local();
    let stream = Aes67Stream::new(config, clock, ptp).unwrap();
    let rtsp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let rtsp_at = rtsp.local_addr().unwrap();
    tokio::spawn(stream.clone().serve_rtsp(rtsp));
    while stream.rtsp_url().is_none() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(aes67::install(stream).is_ok());

    let engine = state.engine.read().await.audio();
    let app = Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/aes67", get(api::aes67_status))
        .with_state(state);

    let status = send(&app, "GET", "/api/v1/aes67", None).await.1;
    assert_eq!(status["enabled"], true);
    assert_eq!(status["channels"], 2);
    assert_eq!(status["source"], "127.0.0.1");
    assert_eq!(status["latency_ms"], 10.0);
    assert_eq!(status["rtsp_url"], format!("rtsp://{rtsp_at}/by-name/Test"));
    assert_eq!(status["in_use"], false);
    assert_eq!(status["ptp"]["role"], "leading");
    assert_eq!(status["ptp"]["synced"], true);
    assert!(
        status["sdp"]
            .as_str()
            .unwrap()
            .contains("a=rtpmap:96 L24/48000/2"),
        "{status}"
    );

    let listed = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let s = listed["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "aes67")
        .unwrap_or_else(|| panic!("not listed: {listed}"));
    assert_eq!(s["kind"], "aes67");
    assert_eq!(s["channels"], 2);

    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let bad = json!({"routes": [{"speaker_id": "FL", "sink_id": "aes67", "channel": 2}]});
    let (code, _) = send(&app, "POST", "/api/v1/routing", Some(bad)).await;
    assert_ne!(code, StatusCode::OK, "channel 2 of a 2-channel stream");
    let routes = json!({"routes": [
        {"speaker_id": "FL", "sink_id": "aes67", "channel": 0},
        {"speaker_id": "FR", "sink_id": "aes67", "channel": 1},
    ]});
    let (code, body) = send(&app, "POST", "/api/v1/routing", Some(routes)).await;
    assert_eq!(code, StatusCode::OK, "{body}");

    let dir = tempfile::tempdir().unwrap();
    let path = left_tone(&dir, 48_000);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": path.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    send(&app, "POST", "/api/v1/transport/play", None).await;

    let mut buf = [0u8; 1500];
    let mut last: Option<u32> = None;
    let (mut left_peak, mut right_peak) = (0i32, 0i32);
    for _ in 0..200 {
        let n = tokio::time::timeout(Duration::from_secs(3), rx.recv(&mut buf))
            .await
            .expect("packet within 3 s")
            .unwrap();
        assert_eq!(n, 12 + 48 * 2 * 3);
        let ts = u32::from_be_bytes(buf[4..8].try_into().unwrap());
        if let Some(prev) = last {
            assert_eq!(ts, prev.wrapping_add(48), "contiguous");
        }
        last = Some(ts);
        for frame in buf[12..n].chunks(6) {
            let l = i32::from_be_bytes([0, frame[0], frame[1], frame[2]]) << 8 >> 8;
            let r = i32::from_be_bytes([0, frame[3], frame[4], frame[5]]) << 8 >> 8;
            left_peak = left_peak.max(l.abs());
            right_peak = right_peak.max(r.abs());
        }
    }
    println!("left peak {left_peak}, right peak {right_peak}");
    assert!(left_peak > 1_000_000, "the left channel carries the tone");
    assert!(right_peak < 1_000, "the right channel is silent");

    // A 44.1 kHz file: the stream only runs at 48 or 96 kHz, so the engine
    // resamples, and the tone is still 1 kHz.
    let path = left_tone(&dir, 44_100);
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": path.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    send(&app, "POST", "/api/v1/transport/play", None).await;
    let mut left = Vec::new();
    let mut last: Option<u32> = None;
    let mut contiguous = 0;
    while left.len() < 48 * 400 {
        let n = tokio::time::timeout(Duration::from_secs(3), rx.recv(&mut buf))
            .await
            .expect("packet within 3 s")
            .unwrap();
        assert_eq!(n, 12 + 48 * 2 * 3, "48 kHz packets");
        let ts = u32::from_be_bytes(buf[4..8].try_into().unwrap());
        if last.is_some_and(|p| ts == p.wrapping_add(48)) {
            contiguous += 1;
        } else {
            left.clear(); // a restart (the new file): start counting again
            contiguous = 0;
        }
        last = Some(ts);
        for frame in buf[12..n].chunks(6) {
            left.push(i32::from_be_bytes([0, frame[0], frame[1], frame[2]]) << 8 >> 8);
        }
    }
    assert!(contiguous >= 399);
    // The position counts file frames (44.1 kHz), not output frames: about
    // the 400 ms received, less the stream's lead.
    let pos = engine.snapshot().position;
    assert!(
        (44_100 * 3 / 10..44_100 * 5 / 10).contains(&pos),
        "position {pos} after 400 ms"
    );
    // Skip the start, which may hold silence before the file's first frame.
    let window = &left[48 * 100..];
    let crossings = window
        .windows(2)
        .filter(|w| (w[0] < 0) != (w[1] < 0))
        .count();
    let peak = window.iter().map(|v| v.abs()).max().unwrap();
    println!("44.1 kHz file: {crossings} zero crossings in 300 ms, peak {peak}");
    assert!(
        (598..=602).contains(&crossings),
        "1 kHz: {crossings} crossings in 300 ms"
    );
    assert!(
        (4_100_000..4_300_000).contains(&peak),
        "0.5 of full scale: {peak}"
    );
}
