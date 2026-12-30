// SPDX-License-Identifier: Apache-2.0

//! A DLNA renderer as a stereo zone, end to end through the API, against a
//! mock renderer that fetches its stream over a real HTTP connection like a
//! real one would: discovery, the sink list, zones, the FLAC it receives
//! (decoded, carrying the layout's downmix), volume, buffering and format
//! settings, what is saved, and Stop. Simulation only. In its own test
//! binary because the stream hub and the DLNA server are process-wide.

#[path = "../../core/tests/support/mock_renderer.rs"]
mod mock_renderer;

use std::io::Cursor;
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

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, dlna, streams, AppState, OutputKind};
use mock_renderer::{MockRenderer, Options, UDN};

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
        .route("/api/v1/dlna", get(dlna::list_renderers))
        .route("/api/v1/dlna/search", post(dlna::search))
        .route(
            "/api/v1/dlna/{udn}",
            get(dlna::get_renderer).post(dlna::update_renderer),
        )
        .route(
            "/api/v1/dlna/{udn}/volume",
            get(dlna::get_volume).post(dlna::set_volume),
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

/// Sample rate and peak levels (left, right) of an encoded stream.
fn decode_peaks(bytes: Vec<u8>, ext: &str) -> (u32, f32, f32) {
    use symphonia::core::formats::TrackType;
    use symphonia::core::io::MediaSourceStream;
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut hint = symphonia::core::formats::probe::Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, Default::default(), Default::default())
        .expect("probe");
    let track = format.default_track(TrackType::Audio).unwrap();
    let params = track.codec_params.as_ref().unwrap().audio().unwrap();
    let rate = params.sample_rate.unwrap();
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(params, &Default::default())
        .unwrap();
    let (mut l, mut r) = (0f32, 0f32);
    let mut samples = Vec::<f32>::new();
    while let Ok(Some(p)) = format.next_packet() {
        let Ok(d) = dec.decode(&p) else { break };
        d.copy_to_vec_interleaved(&mut samples);
        for f in samples.chunks(2) {
            l = l.max(f[0].abs());
            r = r.max(f[1].abs());
        }
    }
    (rate, l, r)
}

async fn wait_until(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !f() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_dlna_zone_end_to_end() {
    let mock = MockRenderer::start(Options {
        fetch_bytes: 96 * 1024,
        ..Default::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let store_path = dir.path().join("daemon.toml");
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(store_path.clone()));
    let app = app(state.clone());
    let addr = serve(app.clone()).await;
    streams::hub(&state).await.set_port(addr.port());
    // The API listens on loopback only; the mock renderer is on loopback too.
    dlna::install(&state, mock.ssdp, false).await;

    let (code, v) = send(&app, "GET", "/api/v1/dlna", None).await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(v["enabled"], true);
    assert_eq!(v["network_reachable"], false);
    assert!(
        v["warning"].as_str().unwrap().contains("--bind 0.0.0.0"),
        "{v}"
    );
    assert_eq!(v["renderers"], json!([]));

    // Discovery.
    let (code, v) = send(&app, "POST", "/api/v1/dlna/search", None).await;
    assert_eq!(code, StatusCode::OK, "{v}");
    let r = &v["renderers"][0];
    assert_eq!(r["id"], format!("dlna:{UDN}"));
    assert_eq!(r["name"], "Kitchen");
    assert_eq!(r["manufacturer"], "Sonos, Inc.");
    assert_eq!(r["online"], true);
    assert_eq!(r["buffer_ms"], 2000);
    assert_eq!(r["latency_ms"], 1800);
    assert_eq!(r["supported_formats"], json!(["flac", "wav", "l16"]));
    assert_eq!(r["state"], "idle");

    // Listed as a stereo-zone sink.
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let s = sinks["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == format!("dlna:{UDN}"))
        .expect("listed");
    assert_eq!(s["kind"], "dlna");
    assert_eq!(s["capabilities"]["stereo_zone"], true);

    // Zone it under a stereo layout and play a left-only tone.
    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let (code, v) = send(
        &app,
        "POST",
        "/api/v1/zones",
        Some(json!({"zones": [format!("dlna:{UDN}")]})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert!(
        v.get("warnings").is_none(),
        "a local renderer can reach the stream: {v}"
    );
    let tone = left_tone(&dir);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": tone.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        send(&app, "POST", "/api/v1/transport/play", None).await.0,
        StatusCode::OK
    );

    // The renderer is told to play its stream, fetches it, and gets FLAC
    // carrying the tone on the left.
    let set = mock
        .wait_for("SetAVTransportURI", 1, Duration::from_secs(10))
        .expect("SetAVTransportURI");
    let uri = set.arg("CurrentURI").unwrap();
    assert!(
        uri.starts_with(&format!(
            "http://127.0.0.1:{}/stream/dlna:{UDN}.flac?t=",
            addr.port()
        )),
        "{uri}"
    );
    mock.wait_for("Play", 1, Duration::from_secs(10))
        .expect("Play");
    wait_until("the renderer to fetch the stream", || {
        mock.fetched().0.len() >= 96 * 1024
    })
    .await;
    let (body, status) = mock.fetched();
    assert!(status.unwrap().contains("200"));
    assert_eq!(&body[..4], b"fLaC");
    let (rate, l, r) = decode_peaks(body, "flac");
    assert_eq!(rate, 48_000);
    assert!(l > 0.3, "left peak {l}");
    assert!(r < l / 2.0, "right peak {r}, left {l}");
    let (_, v) = send(&app, "GET", &format!("/api/v1/dlna/{UDN}"), None).await;
    assert_eq!(v["state"], "playing");
    assert_eq!(v["in_use"], true);
    assert_eq!(v["playing_format"], "flac");

    // Volume.
    let (code, v) = send(&app, "GET", &format!("/api/v1/dlna/{UDN}/volume"), None).await;
    assert_eq!((code, v["volume"].as_u64()), (StatusCode::OK, Some(25)));
    let (code, _) = send(
        &app,
        "POST",
        &format!("/api/v1/dlna/{UDN}/volume"),
        Some(json!({"volume": 70})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(mock.volume(), 70);
    let (code, _) = send(
        &app,
        "POST",
        &format!("/api/v1/dlna/{UDN}/volume"),
        Some(json!({"volume": 101})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Tune the delay and pick WAV: the renderer is pointed at the WAV stream
    // and the sink reopens with the new latency.
    let (code, v) = send(
        &app,
        "POST",
        &format!("/api/v1/dlna/{UDN}"),
        Some(json!({"buffer_ms": 1500, "format": "wav"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{v}");
    assert_eq!(
        (v["buffer_ms"].as_u64(), v["latency_ms"].as_u64()),
        (Some(1500), Some(1300))
    );
    assert_eq!(v["format"], "wav");
    let set = mock
        .wait_for("SetAVTransportURI", 2, Duration::from_secs(10))
        .expect("pointed at the new format");
    assert!(set.arg("CurrentURI").unwrap().contains(".wav?t="));
    let audio = state.engine.read().await.audio();
    wait_until("the reopened zone", || {
        let snap = audio.snapshot();
        let ok = snap
            .sinks
            .iter()
            .any(|s| s.id == format!("dlna:{UDN}") && (s.device_latency_ms - 1300.0).abs() < 0.5);
        if !ok {
            eprintln!(
                "sinks: {:?}",
                snap.sinks
                    .iter()
                    .map(|s| (s.id.clone(), s.device_latency_ms))
                    .collect::<Vec<_>>()
            );
        }
        ok
    })
    .await;

    // Bad requests.
    let (code, _) = send(
        &app,
        "POST",
        &format!("/api/v1/dlna/{UDN}"),
        Some(json!({"format": "mp3"})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (code, _) = send(&app, "GET", "/api/v1/dlna/nobody", None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);

    // Saved: the zone and the renderer, so the zone works after a restart.
    let cfg = ConfigStore::new(store_path).load().unwrap().unwrap();
    assert_eq!(cfg.zones, [format!("dlna:{UDN}")]);
    let saved = cfg
        .dlna
        .iter()
        .find(|d| d.udn == UDN)
        .expect("renderer saved");
    assert_eq!(saved.buffer_ms, 1500);
    assert_eq!(saved.format.map(|f| f.ext()), Some("wav"));
    assert!(saved.location.ends_with("/xml/device_description.xml"));

    // Taking it out of the zones closes its sink; after a short grace the
    // renderer is stopped.
    assert_eq!(mock.count("Stop"), 0);
    let (code, _) = send(&app, "POST", "/api/v1/zones", Some(json!({"zones": []}))).await;
    assert_eq!(code, StatusCode::OK);
    wait_until("Stop", || mock.count("Stop") >= 1).await;
    send(&app, "POST", "/api/v1/transport/stop", None).await;
}
