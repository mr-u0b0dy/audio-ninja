// SPDX-License-Identifier: Apache-2.0

//! An HTTP audio stream as a stereo zone, end to end through the API and a
//! real HTTP connection: the stream decodes as valid WAV and FLAC (and
//! `ffprobe` reads it, when installed), carries the downmix of the layout,
//! reports its latency, refuses wrong tokens, and survives a client
//! dropping and reconnecting. In its own test binary because the stream hub
//! is installed process-wide.

use std::io::Cursor;
use std::net::SocketAddr;
use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{delete, get, post},
    Router,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::util::ServiceExt;

use audio_ninja_daemon::{api, streams, AppState, OutputKind};

async fn send(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "daemon.test:8080");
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
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route(
            "/api/v1/streams",
            get(streams::list_streams).post(streams::create_stream),
        )
        .route("/api/v1/streams/{name}", delete(streams::delete_stream))
        .route(
            "/api/v1/zones",
            get(streams::get_zones).post(streams::set_zones),
        )
        .route("/stream/{file}", get(streams::serve_stream))
        .with_state(state)
}

/// Serve `app` on a loopback port, with peer addresses.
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

/// Left a 1 kHz tone, right silent, 3 s.
fn left_tone(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("left.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48_000 * 3) {
        let s = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(0.0f32).unwrap();
    }
    w.finalize().unwrap();
    path
}

/// A raw HTTP/1.1 request; returns the status line, headers and the body
/// read for `dur` (de-chunked).
async fn http_get(
    addr: SocketAddr,
    method: &str,
    path: &str,
    dur: Duration,
) -> (String, String, Vec<u8>) {
    let mut tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    tcp.write_all(req.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let deadline = tokio::time::Instant::now() + dur;
    let mut buf = [0u8; 16384];
    loop {
        match tokio::time::timeout_at(deadline, tcp.read(&mut buf)).await {
            Ok(Ok(0)) | Err(_) => break,
            Ok(Ok(n)) => raw.extend_from_slice(&buf[..n]),
            Ok(Err(e)) => panic!("read: {e}"),
        }
    }
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("headers");
    let head = String::from_utf8_lossy(&raw[..end]).to_string();
    let (status, headers) = head.split_once("\r\n").unwrap_or((&head, ""));
    let body = &raw[end + 4..];
    let body = if headers
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        dechunk(body)
    } else {
        body.to_vec()
    };
    (status.to_string(), headers.to_string(), body)
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = b.windows(2).position(|w| w == b"\r\n") {
        let size =
            usize::from_str_radix(std::str::from_utf8(&b[..eol]).unwrap().trim(), 16).unwrap_or(0);
        if size == 0 || b.len() < eol + 2 + size {
            out.extend_from_slice(&b[(eol + 2).min(b.len())..b.len().min(eol + 2 + size)]);
            break;
        }
        out.extend_from_slice(&b[eol + 2..eol + 2 + size]);
        b = &b[(eol + 4 + size).min(b.len())..];
    }
    out
}

/// Peak of each channel after decoding with symphonia.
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

fn ffprobe_url(url: &str) -> Option<String> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-rw_timeout",
            "5000000",
            "-show_entries",
            "stream=codec_name,sample_rate,channels",
            "-of",
            "csv=p=0",
            url,
        ])
        .output()
        .ok()?;
    assert!(
        out.status.success(),
        "ffprobe: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_http_stream_zone_end_to_end() {
    let state = AppState::new(OutputKind::Null);
    let engine = state.engine.read().await.audio();
    let app = app(state);
    let addr = serve(app.clone()).await;

    // Make a stream; 300 ms of player buffering: 200 sent early, 100 late.
    let (code, made) = send(
        &app,
        "POST",
        "/api/v1/streams",
        Some(json!({"name": "living", "buffer_ms": 300})),
    )
    .await;
    assert_eq!(code, StatusCode::CREATED, "{made}");
    assert_eq!(made["sink_id"], "http:living");
    assert_eq!(made["latency_ms"], 100);
    let wav_path = made["paths"]["wav"].as_str().unwrap().to_string();
    let flac_path = made["paths"]["flac"].as_str().unwrap().to_string();
    assert!(made["urls"]["wav"]
        .as_str()
        .unwrap()
        .starts_with("http://daemon.test:8080/stream/http:living.wav?t="));
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/streams",
        Some(json!({"name": "living"})),
    )
    .await;
    assert_eq!(code, StatusCode::CONFLICT);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/streams",
        Some(json!({"name": "No Good"})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);

    // Listed as a stereo-zone sink.
    let sinks = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let s = sinks["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "http:living")
        .expect("listed");
    assert_eq!(s["kind"], "http_stream");
    assert_eq!(s["capabilities"]["stereo_zone"], true);
    assert_eq!(s["capabilities"]["discrete_channels"], false);

    // A 5.1 layout; the zone plays all of it, and routes to it are refused.
    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/routing",
        Some(json!({"routes": [{"speaker_id": "FL", "sink_id": "http:living", "channel": 0}]})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
    assert!(body["error"].as_str().unwrap().contains("zones"), "{body}");
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/zones",
        Some(json!({"zones": ["null"]})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "null is not a stereo zone");
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/zones",
        Some(json!({"zones": ["http:nope"]})),
    )
    .await;
    assert_eq!(code, StatusCode::BAD_REQUEST);
    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/zones",
        Some(json!({"zones": ["http:living"]})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    assert_eq!(
        send(&app, "GET", "/api/v1/zones", None).await.1["zones"],
        json!(["http:living"])
    );

    let dir = tempfile::tempdir().unwrap();
    let file = left_tone(&dir);
    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({"file_path": file.to_string_lossy()})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    assert_eq!(
        send(&app, "POST", "/api/v1/transport/play", None).await.0,
        StatusCode::OK
    );

    // The zone sink is open next to the null sink, with its latency.
    let snap = engine.snapshot();
    let zone = snap
        .sinks
        .iter()
        .find(|s| s.id == "http:living")
        .expect("zone sink open");
    // The auto sink has two channels for the layout's six speakers: it
    // plays the left tone on the left, like the zone.
    assert!(
        snap.output_levels[0].peak_db > -20.0,
        "{:?}",
        snap.output_levels
    );
    assert_eq!(snap.output_levels[1].peak_db, -120.0);
    assert_eq!(snap.output_levels.len(), 2);
    assert!(
        (zone.device_latency_ms - 100.0).abs() < 0.5,
        "{}",
        zone.device_latency_ms
    );
    assert!(zone.total_latency_ms >= 100.0);
    assert_eq!(snap.sinks[0].id, "null", "the auto sink stays the master");

    // WAV over HTTP: valid, carrying the left tone.
    let (status, headers, body) =
        http_get(addr, "GET", &wav_path, Duration::from_millis(1200)).await;
    assert!(status.contains("200"), "{status}");
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("content-type: audio/wav"),
        "{headers}"
    );
    let (rate, l, r) = decode_peaks(body, "wav");
    assert_eq!(rate, 48_000);
    assert!(l > 0.3, "left peak {l}");
    assert!(r < l / 2.0, "right peak {r}, left {l}");

    // The client dropped; reconnect and get FLAC.
    let (status, _, body) = http_get(addr, "GET", &flac_path, Duration::from_millis(1200)).await;
    assert!(status.contains("200"), "{status}");
    let (rate, l, _) = decode_peaks(body, "flac");
    assert_eq!(rate, 48_000);
    assert!(l > 0.3, "left peak {l}");

    if let Some(probe) = ffprobe_url(&format!("http://{addr}{wav_path}")) {
        assert_eq!(probe, "pcm_s16le,48000,2");
    }

    let listed = send(&app, "GET", "/api/v1/streams", None).await.1;
    let st = listed["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "living")
        .expect("listed");
    assert!(st["connects"].as_u64().unwrap() >= 2);
    assert_eq!(st["in_use"], true);

    // HEAD: headers only.
    let (status, headers, body) =
        http_get(addr, "HEAD", &flac_path, Duration::from_millis(500)).await;
    assert!(status.contains("200"));
    assert!(headers
        .to_ascii_lowercase()
        .contains("content-type: audio/flac"));
    assert!(body.is_empty());

    // Wrong or missing token, unknown stream or format.
    let (status, _, _) = http_get(
        addr,
        "GET",
        "/stream/http:living.wav?t=0000",
        Duration::from_millis(500),
    )
    .await;
    assert!(status.contains("403"), "{status}");
    let (status, _, _) = http_get(
        addr,
        "GET",
        "/stream/http:living.wav",
        Duration::from_millis(500),
    )
    .await;
    assert!(status.contains("403"), "{status}");
    let (status, _, _) = http_get(
        addr,
        "GET",
        &wav_path.replace("living.wav", "other.wav"),
        Duration::from_millis(500),
    )
    .await;
    assert!(status.contains("404"), "{status}");
    let (status, _, _) = http_get(
        addr,
        "GET",
        &wav_path.replace(".wav", ".mp3"),
        Duration::from_millis(500),
    )
    .await;
    assert!(status.contains("404"), "{status}");

    // Removing the stream takes it out of the zones.
    send(&app, "POST", "/api/v1/transport/stop", None).await;
    let (code, _) = send(&app, "DELETE", "/api/v1/streams/living", None).await;
    assert_eq!(code, StatusCode::NO_CONTENT);
    assert_eq!(
        send(&app, "GET", "/api/v1/zones", None).await.1["zones"],
        json!([])
    );
    assert_eq!(
        send(&app, "DELETE", "/api/v1/streams/living", None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_saved_streams_and_zones_are_restored() {
    use audio_ninja_daemon::persist::ConfigStore;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    std::fs::write(
        &path,
        "version = 1\nzones = [\"http:saved\"]\n\n[[http_streams]]\nname = \"saved\"\nbuffer_ms = 2000\n",
    )
    .unwrap();
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
    state.restore().await;
    let engine = state.engine.read().await.audio();
    assert_eq!(engine.snapshot().zones, ["http:saved"]);
    let app = app(state);
    let listed = send(&app, "GET", "/api/v1/streams", None).await.1;
    let saved = listed["streams"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "saved")
        .expect("restored");
    assert_eq!(saved["buffer_ms"], 2000);
    assert_eq!(saved["latency_ms"], 1800);

    // A new stream is saved for next time.
    send(
        &app,
        "POST",
        "/api/v1/streams",
        Some(json!({"name": "added"})),
    )
    .await;
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("name = \"added\""), "{text}");
    assert!(text.contains("http:saved"), "{text}");
}

/// With remote access on (A3): the stream API needs the API token like the
/// rest of the API, while `/stream/` takes no API token and checks its own
/// stream token, so a renderer on the network can fetch it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_stream_routes_and_the_api_token() {
    use audio_ninja_daemon::auth::{self, ApiAuth};
    use audio_ninja_daemon::origin_guard::AllowedOrigins;
    use axum::extract::ConnectInfo;
    use std::sync::Arc;

    let state = AppState::new(OutputKind::Null);
    let auth_cfg = Arc::new(ApiAuth::new(Some("s3cret".into()), true, None));
    let origins = AllowedOrigins::new(Vec::<String>::new()).unwrap();
    let routes = Router::new()
        .route(
            "/api/v1/streams",
            get(streams::list_streams).post(streams::create_stream),
        )
        .route("/api/v1/streams/{name}", delete(streams::delete_stream))
        .route(
            "/api/v1/zones",
            get(streams::get_zones).post(streams::set_zones),
        )
        .route("/stream/{file}", get(streams::serve_stream));
    let app = auth::secure(routes, auth_cfg, &origins).with_state(state);

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = bearer {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let body = match body {
            Some(v) => {
                req = req.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&v).unwrap())
            }
            None => Body::empty(),
        };
        let mut req = req.body(body).unwrap();
        // A device on the network.
        req.extensions_mut().insert(ConnectInfo(
            "192.168.1.20:51000".parse::<SocketAddr>().unwrap(),
        ));
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        if uri.starts_with("/stream/") {
            return (status, Value::Null); // an endless body: don't read it
        }
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    let make = json!({"name": "remote"});
    assert_eq!(
        call(&app, "POST", "/api/v1/streams", None, Some(make.clone()))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "GET", "/api/v1/streams", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "GET", "/api/v1/zones", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &app,
            "POST",
            "/api/v1/zones",
            None,
            Some(json!({"zones": []}))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, "DELETE", "/api/v1/streams/remote", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );

    let (code, made) = call(&app, "POST", "/api/v1/streams", Some("s3cret"), Some(make)).await;
    assert_eq!(code, StatusCode::CREATED, "{made}");
    assert_eq!(
        call(&app, "GET", "/api/v1/zones", Some("s3cret"), None)
            .await
            .0,
        StatusCode::OK
    );
    let path = made["paths"]["l16"].as_str().unwrap().to_string();

    // The renderer has no API token, only the stream URL.
    assert_eq!(call(&app, "GET", &path, None, None).await.0, StatusCode::OK);
    assert_eq!(
        call(&app, "GET", "/stream/http:remote.l16?t=wrong", None, None)
            .await
            .0,
        StatusCode::FORBIDDEN,
        "the stream token still counts"
    );
    // The API token does not stand in for the stream token.
    assert_eq!(
        call(&app, "GET", "/stream/http:remote.l16", Some("s3cret"), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &app,
            "DELETE",
            "/api/v1/streams/remote",
            Some("s3cret"),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
}
