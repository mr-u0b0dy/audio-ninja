// SPDX-License-Identifier: Apache-2.0

//! A Google Cast device as a stereo zone, end to end through the API, against
//! a mock device that speaks CASTV2 over TLS and fetches its stream over a
//! real HTTP connection: the sink list, zones, the WAV it receives (carrying
//! the layout's downmix), volume, buffering and format settings, being taken
//! over by another app, what is saved, and stopping. Simulation only. In its
//! own test binary because the stream hub and the Cast server are
//! process-wide.

#[path = "../../core/tests/support/mock_cast.rs"]
mod mock_cast;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::sink::cast::Found;
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, cast, streams, AppState, OutputKind};
use mock_cast::{MockCast, Options, ID};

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

fn app(state: AppState) -> Router {
    Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route(
            "/api/v1/zones",
            get(streams::get_zones).post(streams::set_zones),
        )
        .route("/stream/{file}", get(streams::serve_stream))
        .route("/api/v1/cast", get(cast::list_devices))
        .route(
            "/api/v1/cast/{id}",
            get(cast::get_device).post(cast::update_device),
        )
        .route("/api/v1/cast/{id}/start", post(cast::start_device))
        .route(
            "/api/v1/cast/{id}/volume",
            get(cast::get_volume).post(cast::set_volume),
        )
        .with_state(state)
}

async fn serve(app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

/// Left a 1 kHz tone, right silent, 12 s (long enough to outlast the test).
fn left_tone(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("left.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48_000 * 12) {
        let s = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(0.0f32).unwrap();
    }
    w.finalize().unwrap();
    path
}

/// Peak levels (left, right) of a 16-bit stereo WAV stream.
fn wav_peaks(wav: &[u8]) -> (f32, f32) {
    let peak = |ch: usize| {
        wav[44..]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|f| i16::from_le_bytes([f[ch * 2], f[ch * 2 + 1]]).unsigned_abs())
            .max()
            .map_or(0.0, |p| f32::from(p) / 32_768.0)
    };
    (peak(0), peak(1))
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Wait for the device's `state`, as the API tells it.
async fn wait_for_state(app: &Router, state: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let v = send(app, "GET", &format!("/api/v1/cast/{ID}"), None)
            .await
            .1;
        if v["state"] == state {
            return;
        }
        assert!(Instant::now() < deadline, "waiting for {state}: {v}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_cast_zone_end_to_end() {
    const KEEP: usize = 256 * 1024;
    const WAIT: Duration = Duration::from_secs(10);
    let mock = MockCast::start(Options {
        fetch_bytes: KEEP,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("daemon.toml");
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(store_path.clone()));
    let app = app(state.clone());
    let addr = serve(app.clone()).await;
    streams::hub(&state).await.set_port(addr.port());

    // Off until installed.
    let (code, v) = send(&app, "GET", "/api/v1/cast", None).await;
    assert_eq!((code, &v["enabled"]), (StatusCode::OK, &json!(false)));
    let (code, _) = send(&app, "GET", &format!("/api/v1/cast/{ID}"), None).await;
    assert_eq!(code, StatusCode::CONFLICT);

    // The API listens on loopback only; the mock device is on loopback too.
    let server = cast::install(&state, false).await;
    let v = send(&app, "GET", "/api/v1/cast", None).await.1;
    assert_eq!(v["enabled"], true);
    assert_eq!(v["network_reachable"], false);
    let warning = v["warning"].as_str().unwrap();
    assert!(warning.contains("--bind 0.0.0.0"), "{v}");
    assert_eq!(v["devices"], json!([]));

    server.found(Found {
        id: ID.into(),
        name: "Kitchen".into(),
        model: "Nest Mini".into(),
        address: mock.addr,
        group: false,
    });
    let v = send(&app, "GET", "/api/v1/cast", None).await.1;
    let d = &v["devices"][0];
    let zone = format!("cast:{ID}");
    assert_eq!(d["id"], zone);
    assert_eq!(d["device_id"], ID);
    assert_eq!(
        (&d["name"], &d["model"]),
        (&json!("Kitchen"), &json!("Nest Mini"))
    );
    assert_eq!(d["online"], true);
    assert_eq!(d["group"], false);
    assert_eq!(d["buffer_ms"], 3000);
    assert_eq!(d["latency_ms"], 2800);
    assert_eq!(d["state"], "idle");

    // Listed as a stereo-zone sink.
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let s = sinks["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == zone)
        .expect("listed");
    assert_eq!(s["kind"], "cast");
    assert_eq!(s["capabilities"]["stereo_zone"], true);

    // Not in the zones: there is nothing to take back.
    let start = format!("/api/v1/cast/{ID}/start");
    let (code, _) = send(&app, "POST", &start, None).await;
    assert_eq!(code, StatusCode::CONFLICT);

    // Zone it under a stereo layout and play a left-only tone.
    let stereo = json!({ "preset": "stereo" });
    send(&app, "POST", "/api/v1/layout", Some(stereo)).await;
    let zones = |z: &[&str]| Some(json!({ "zones": z }));
    let (code, v) = send(&app, "POST", "/api/v1/zones", zones(&[&zone])).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert!(
        v.get("warnings").is_none(),
        "a local device can reach the stream: {v}"
    );
    let tone = json!({ "file_path": left_tone(&dir).to_string_lossy() });
    let (code, _) = send(&app, "POST", "/api/v1/transport/load-file", Some(tone)).await;
    assert_eq!(code, StatusCode::OK);
    let (code, _) = send(&app, "POST", "/api/v1/transport/play", None).await;
    assert_eq!(code, StatusCode::OK);

    // The device is told to load its stream, fetches it, and gets WAV
    // carrying the tone on the left.
    let load = mock.wait_for("LOAD", 1, WAIT).expect("LOAD");
    let url = load["media"]["contentId"].as_str().unwrap();
    let want = format!("http://127.0.0.1:{}/stream/{zone}.wav?t=", addr.port());
    assert!(url.starts_with(&want), "{url}");
    wait_until("the device to fetch the stream", || {
        mock.fetched().len() >= KEEP
    })
    .await;
    let got = mock.fetched();
    let at = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8_lossy(&got[..at]).to_lowercase();
    assert!(head.contains(" 200 "), "{head}");
    assert!(head.contains("content-type: audio/wav"), "{head}");
    // Sent without the chunked framing of HTTP/1.1, as the mock asks in 1.0.
    let wav = &got[at..];
    assert_eq!((&wav[..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    assert_eq!(wav[24..28], 48_000u32.to_le_bytes());
    let (l, r) = wav_peaks(wav);
    assert!(l > 0.3, "left peak {l}");
    assert!(r < l / 2.0, "right peak {r}, left {l}");
    wait_for_state(&app, "playing").await;
    let v = send(&app, "GET", &format!("/api/v1/cast/{ID}"), None)
        .await
        .1;
    assert_eq!(v["in_use"], true);
    assert_eq!(v["playing_format"], "wav");
    assert_eq!(v["clients"], 1);

    // Volume.
    let volume = format!("/api/v1/cast/{ID}/volume");
    let (code, v) = send(&app, "GET", &volume, None).await;
    assert_eq!((code, v["volume"].as_u64()), (StatusCode::OK, Some(25)));
    let to = |v: u8| Some(json!({ "volume": v }));
    let (code, _) = send(&app, "POST", &volume, to(70)).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(mock.volume(), 0.7);
    let (code, _) = send(&app, "POST", &volume, to(101)).await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Tune the delay and pick FLAC: the device loads the FLAC stream and the
    // sink reopens with the new latency.
    let device = format!("/api/v1/cast/{ID}");
    let change = json!({ "buffer_ms": 4500, "format": "flac" });
    let (code, v) = send(&app, "POST", &device, Some(change)).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(
        (&v["buffer_ms"], &v["latency_ms"]),
        (&json!(4500), &json!(4300))
    );
    assert_eq!(v["format"], "flac");
    let load = mock.wait_for("LOAD", 2, WAIT).expect("the new format");
    assert!(load["media"]["contentId"]
        .as_str()
        .unwrap()
        .contains(".flac?t="));
    let audio = state.engine.read().await.audio();
    wait_until("the reopened zone", || {
        let sinks = audio.snapshot().sinks;
        sinks
            .iter()
            .any(|s| s.id == zone && (s.device_latency_ms - 4300.0).abs() < 0.5)
    })
    .await;
    assert_eq!(mock.count("STOP"), 0);

    // Bad requests.
    let l16 = json!({ "format": "l16" });
    let (code, v) = send(&app, "POST", &device, Some(l16)).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");
    let (code, _) = send(&app, "GET", "/api/v1/cast/nobody", None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    // Another app takes the device: it is left alone, also when the same
    // zones are set once more, until it is asked for.
    mock.take_over(Some("Spotify"));
    wait_for_state(&app, "taken_over").await;
    send(&app, "POST", "/api/v1/zones", zones(&[&zone])).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(mock.app().as_deref(), Some("Spotify"));
    let (code, _) = send(&app, "POST", &start, None).await;
    assert_eq!(code, StatusCode::OK);
    mock.wait_for("LOAD", 3, WAIT).expect("taken back");
    wait_for_state(&app, "playing").await;

    // Switching the zone off and on takes it back as well.
    mock.take_over(Some("Spotify"));
    wait_for_state(&app, "taken_over").await;
    send(&app, "POST", "/api/v1/zones", zones(&[])).await;
    send(&app, "POST", "/api/v1/zones", zones(&[&zone])).await;
    mock.wait_for("LOAD", 4, WAIT).expect("switched on again");
    wait_for_state(&app, "playing").await;

    // Saved: the zone and the device, so the zone works after a restart.
    let cfg = ConfigStore::new(store_path).load().unwrap().unwrap();
    assert_eq!(cfg.zones, [zone]);
    let saved = &cfg.cast[0];
    assert_eq!((saved.id.as_str(), saved.name.as_str()), (ID, "Kitchen"));
    assert_eq!(saved.address, mock.addr.to_string());
    assert_eq!(saved.buffer_ms, 4500);
    assert_eq!(saved.format.map(|f| f.ext()), Some("flac"));

    // Taking it out of the zones closes its sink; after a short grace the app
    // on the device is stopped.
    let (code, _) = send(&app, "POST", "/api/v1/zones", zones(&[])).await;
    assert_eq!(code, StatusCode::OK);
    mock.wait_for("STOP", 1, WAIT).expect("STOP");
    wait_until("the device to be idle", || mock.app().is_none()).await;
    send(&app, "POST", "/api/v1/transport/stop", None).await;
}
