// SPDX-License-Identifier: Apache-2.0

//! The WebSocket event stream at `GET /api/v1/events`, against a real TCP
//! server and the null output. Timing windows are generous for CI except the
//! push-latency check, which is the PRD's 100 ms target.

use std::time::{Duration, Instant};

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::{tungstenite::Message, MaybeTlsStream, WebSocketStream};
use tower::util::ServiceExt;

use audio_ninja_daemon::{api, events, AppState, OutputKind};

type Ws = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

fn app() -> Router {
    Router::new()
        .route("/api/v1/events", get(events::events_ws))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .route("/api/v1/transport/stop", post(api::transport_stop))
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/processing", post(api::set_processing))
        .with_state(AppState::new(OutputKind::Null))
}

/// Serve `app` on a free port; returns its address.
async fn serve(app: Router) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

async fn connect(addr: std::net::SocketAddr, query: &str) -> Ws {
    let url = format!("ws://{addr}/api/v1/events{query}");
    let (ws, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    ws
}

/// Next JSON message, or `None` after `timeout`.
async fn next(ws: &mut Ws, timeout: Duration) -> Option<Value> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let msg = tokio::time::timeout_at(deadline, ws.next()).await.ok()??;
        match msg.ok()? {
            Message::Text(t) => return Some(serde_json::from_str(&t).unwrap()),
            Message::Close(_) => return None,
            _ => continue,
        }
    }
}

/// Skip messages until one of `type` arrives (or panic after `timeout`).
async fn next_of(ws: &mut Ws, kind: &str, timeout: Duration) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match next(ws, left).await {
            Some(v) if v["type"] == kind => return v,
            Some(_) => continue,
            None => panic!("no {kind} event within {timeout:?}"),
        }
    }
}

/// All messages that arrive within `window`.
async fn collect(ws: &mut Ws, window: Duration) -> Vec<Value> {
    let deadline = Instant::now() + window;
    let mut out = Vec::new();
    while let Some(v) = next(ws, deadline.saturating_duration_since(Instant::now())).await {
        out.push(v);
    }
    out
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

/// 1 kHz stereo float WAV.
fn tone(dir: &tempfile::TempDir, seconds: f32) -> std::path::PathBuf {
    let path = dir.path().join("tone.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 48000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(48000.0 * seconds) as usize {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    path
}

async fn load(app: &Router, dir: &tempfile::TempDir, seconds: f32) {
    let path = tone(dir, seconds);
    let (code, body) = send(
        app,
        "POST",
        "/api/v1/transport/load-file",
        Some(json!({ "file_path": path.to_string_lossy() })),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn hello_comes_first_and_lists_topics() {
    let addr = serve(app()).await;
    let mut ws = connect(addr, "").await;
    let hello = next(&mut ws, Duration::from_secs(2)).await.unwrap();
    assert_eq!(hello["type"], "hello");
    assert!(hello["seq"].is_u64());
    let topics: Vec<&str> = hello["data"]["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap())
        .collect();
    for t in [
        "transport",
        "position",
        "meters",
        "sinks",
        "speakers",
        "calibration",
        "config",
    ] {
        assert!(topics.contains(&t), "{t} missing from {topics:?}");
    }
    // Meters are opt-in.
    let subscribed = hello["data"]["subscribed"].as_array().unwrap();
    assert!(!subscribed.contains(&json!("meters")));
    assert!(subscribed.contains(&json!("transport")));
}

#[tokio::test]
async fn current_state_arrives_on_connect() {
    let addr = serve(app()).await;
    let mut ws = connect(addr, "").await;
    let events = collect(&mut ws, Duration::from_millis(600)).await;
    let kinds: Vec<&str> = events.iter().filter_map(|e| e["type"].as_str()).collect();
    for t in ["transport", "sinks", "speakers", "calibration", "config"] {
        assert!(kinds.contains(&t), "no initial {t} in {kinds:?}");
    }
    let transport = events.iter().find(|e| e["type"] == "transport").unwrap();
    assert_eq!(transport["data"]["transport_state"], "Stopped");
    // seq only goes up.
    let seqs: Vec<u64> = events
        .iter()
        .filter(|e| e["type"] != "hello")
        .map(|e| e["seq"].as_u64().unwrap())
        .collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]), "{seqs:?}");
}

#[tokio::test]
async fn transport_event_within_100_ms_of_play() {
    let app = app();
    let addr = serve(app.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    load(&app, &dir, 3.0).await;

    let mut ws = connect(addr, "?topics=transport").await;
    // Drain hello and the current state.
    collect(&mut ws, Duration::from_millis(300)).await;

    // The state changes when play returns: the engine publishes before it
    // answers. Play itself waits for the output to start (a start lead of
    // 50 ms or more), which isn't the event's latency.
    let (code, body) = send(&app, "POST", "/api/v1/transport/play", None).await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let changed = Instant::now();
    let ev = next_of(&mut ws, "transport", Duration::from_secs(2)).await;
    let elapsed = changed.elapsed();
    assert_eq!(ev["data"]["transport_state"], "Playing");
    assert!(
        elapsed <= Duration::from_millis(100),
        "transport event took {elapsed:?}"
    );

    send(&app, "POST", "/api/v1/transport/stop", None).await;
    let ev = next_of(&mut ws, "transport", Duration::from_secs(2)).await;
    assert_eq!(ev["data"]["transport_state"], "Stopped");
}

#[tokio::test]
async fn position_is_limited_to_4_hz_while_playing() {
    let app = app();
    let addr = serve(app.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    load(&app, &dir, 5.0).await;

    let mut ws = connect(addr, "?topics=position").await;
    collect(&mut ws, Duration::from_millis(200)).await;
    send(&app, "POST", "/api/v1/transport/play", None).await;
    let events = collect(&mut ws, Duration::from_millis(1500)).await;
    send(&app, "POST", "/api/v1/transport/stop", None).await;

    let positions: Vec<u64> = events
        .iter()
        .filter(|e| e["type"] == "position")
        .map(|e| e["data"]["position"].as_u64().unwrap())
        .collect();
    assert!(positions.len() >= 3, "too few: {positions:?}");
    // 1.5 s at ≤ 4 Hz, plus one for the edge.
    assert!(positions.len() <= 7, "too many: {positions:?}");
    assert!(positions.windows(2).all(|w| w[0] <= w[1]), "{positions:?}");
    // Only the topic asked for.
    assert!(events.iter().all(|e| e["type"] == "position"));
}

#[tokio::test]
async fn meters_follow_the_requested_rate() {
    let app = app();
    let addr = serve(app.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    load(&app, &dir, 5.0).await;
    send(&app, "POST", "/api/v1/transport/play", None).await;

    let mut ws = connect(addr, "?topics=meters&meter_hz=4").await;
    let events = collect(&mut ws, Duration::from_millis(2000)).await;
    let meters: Vec<&Value> = events.iter().filter(|e| e["type"] == "meters").collect();
    // 2 s at 4 Hz, give or take the edges.
    assert!(
        (7..=9).contains(&meters.len()),
        "{} meter events at 4 Hz",
        meters.len()
    );
    let m = &meters.last().unwrap()["data"];
    assert!(m["channels"].is_array());
    assert!(m["output_db_left"].as_f64().unwrap() > -60.0, "{m}");

    // Turn the rate up with a subscribe message.
    ws.send(Message::text(
        json!({"type": "subscribe", "topics": ["meters"], "meter_hz": 20}).to_string(),
    ))
    .await
    .unwrap();
    let reply = next_of(&mut ws, "subscribed", Duration::from_secs(2)).await;
    assert_eq!(reply["data"]["meter_hz"], 20);
    let events = collect(&mut ws, Duration::from_millis(1000)).await;
    let n = events.iter().filter(|e| e["type"] == "meters").count();
    assert!((12..=22).contains(&n), "{n} meter events at 20 Hz");
    send(&app, "POST", "/api/v1/transport/stop", None).await;
}

#[tokio::test]
async fn subscribe_message_changes_topics_and_sends_their_state() {
    let addr = serve(app()).await;
    let mut ws = connect(addr, "?topics=position").await;
    collect(&mut ws, Duration::from_millis(300)).await;

    ws.send(Message::text(
        json!({"type": "subscribe", "topics": ["calibration"]}).to_string(),
    ))
    .await
    .unwrap();
    let reply = next_of(&mut ws, "subscribed", Duration::from_secs(2)).await;
    assert_eq!(reply["data"]["topics"], json!(["calibration"]));
    let cal = next_of(&mut ws, "calibration", Duration::from_secs(2)).await;
    assert_eq!(cal["data"]["state"], "idle");
}

#[tokio::test]
async fn layout_change_pushes_speakers() {
    let app = app();
    let addr = serve(app.clone()).await;
    let mut ws = connect(addr, "?topics=speakers").await;
    collect(&mut ws, Duration::from_millis(300)).await;

    let (code, _) = send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "5.1"})),
    )
    .await;
    assert_eq!(code, StatusCode::OK);
    let ev = next_of(&mut ws, "speakers", Duration::from_secs(2)).await;
    assert_eq!(ev["data"]["layout_speakers"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn processing_change_pushes_config() {
    let app = app();
    let addr = serve(app.clone()).await;
    let mut ws = connect(addr, "?topics=config").await;
    collect(&mut ws, Duration::from_millis(300)).await;

    let (code, body) = send(
        &app,
        "POST",
        "/api/v1/processing",
        Some(json!({"headroom_db": 6.0})),
    )
    .await;
    assert_eq!(code, StatusCode::OK, "{body}");
    let ev = next_of(&mut ws, "config", Duration::from_secs(2)).await;
    assert_eq!(ev["data"]["processing"]["headroom_db"], 6.0);
}

#[tokio::test]
async fn unknown_topic_is_refused() {
    let addr = serve(app()).await;
    let url = format!("ws://{addr}/api/v1/events?topics=transport,nope");
    let err = tokio_tungstenite::connect_async(url).await.unwrap_err();
    match err {
        tokio_tungstenite::tungstenite::Error::Http(resp) => {
            assert_eq!(resp.status(), StatusCode::BAD_REQUEST)
        }
        other => panic!("expected HTTP 400, got {other:?}"),
    }
}

#[tokio::test]
async fn bad_message_gets_an_error_and_keeps_the_stream() {
    let addr = serve(app()).await;
    let mut ws = connect(addr, "?topics=calibration").await;
    collect(&mut ws, Duration::from_millis(300)).await;

    ws.send(Message::text("not json")).await.unwrap();
    let err = next_of(&mut ws, "error", Duration::from_secs(2)).await;
    assert!(err["data"]["message"].is_string());

    ws.send(Message::text(
        json!({"type": "subscribe", "topics": ["bogus"]}).to_string(),
    ))
    .await
    .unwrap();
    next_of(&mut ws, "error", Duration::from_secs(2)).await;

    // Still subscribed to calibration.
    ws.send(Message::text(
        json!({"type": "subscribe", "topics": ["calibration", "transport"]}).to_string(),
    ))
    .await
    .unwrap();
    next_of(&mut ws, "transport", Duration::from_secs(2)).await;
}

#[tokio::test]
async fn reconnecting_client_gets_state_again() {
    let addr = serve(app()).await;
    {
        let mut ws = connect(addr, "?topics=transport").await;
        next_of(&mut ws, "transport", Duration::from_secs(2)).await;
        ws.close(None).await.unwrap();
    }
    // Let the sampler notice nobody is listening.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut ws = connect(addr, "?topics=transport").await;
    next_of(&mut ws, "transport", Duration::from_secs(2)).await;
}

#[tokio::test]
async fn pausing_sends_a_position_event_with_the_new_state() {
    let app = app();
    let addr = serve(app.clone()).await;
    let dir = tempfile::tempdir().unwrap();
    load(&app, &dir, 5.0).await;
    let mut ws = connect(addr, "?topics=position").await;
    collect(&mut ws, Duration::from_millis(200)).await;

    send(&app, "POST", "/api/v1/transport/play", None).await;
    collect(&mut ws, Duration::from_millis(400)).await;
    send(&app, "POST", "/api/v1/transport/pause", None).await;
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let ev = next_of(&mut ws, "position", deadline - Instant::now()).await;
        if ev["data"]["transport_state"] == "Paused" {
            break;
        }
    }
    send(&app, "POST", "/api/v1/transport/stop", None).await;
}

#[tokio::test]
async fn too_many_clients_get_503() {
    let addr = serve(app()).await;
    let mut open = Vec::new();
    for _ in 0..events::MAX_CLIENTS {
        open.push(connect(addr, "?topics=calibration").await);
    }
    // Every socket is counted once its hello has gone out.
    for ws in &mut open {
        next_of(ws, "hello", Duration::from_secs(2)).await;
    }
    let url = format!("ws://{addr}/api/v1/events");
    match tokio_tungstenite::connect_async(url).await.unwrap_err() {
        tokio_tungstenite::tungstenite::Error::Http(resp) => {
            assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE)
        }
        other => panic!("expected HTTP 503, got {other:?}"),
    }
}

#[tokio::test]
async fn oversized_message_closes_the_stream() {
    let addr = serve(app()).await;
    let mut ws = connect(addr, "?topics=calibration").await;
    collect(&mut ws, Duration::from_millis(200)).await;
    let _ = ws.send(Message::text("x".repeat(64 * 1024))).await;
    // The daemon drops the connection rather than reading it.
    assert!(next(&mut ws, Duration::from_secs(2)).await.is_none());
}

#[tokio::test]
async fn a_browser_sending_the_token_as_a_subprotocol_gets_it_picked() {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;

    let addr = serve(app()).await;
    let mut req = format!("ws://{addr}/api/v1/events")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "sec-websocket-protocol",
        "audio-ninja, bearer.s3cret".parse().unwrap(),
    );
    // The client refuses a handshake that picks none of its protocols.
    let (mut ws, response) = tokio_tungstenite::connect_async(req).await.unwrap();
    assert_eq!(
        response.headers()["sec-websocket-protocol"],
        "bearer.s3cret"
    );
    next_of(&mut ws, "hello", Duration::from_secs(2)).await;
}
