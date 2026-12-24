// SPDX-License-Identifier: Apache-2.0

//! A speaker routed to a Sendspin player, end to end: the engine streams
//! through the API's routing to a protocol-level test player. In its own
//! test binary because the Sendspin server is installed process-wide.

use std::time::Duration;

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tower::util::ServiceExt;

use audio_ninja::sink::sendspin::{self, proto, Identity, SendspinServer, PATH};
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
    for i in 0..(48_000 * 3) {
        let s = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin();
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    path
}

type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// The handshake from the specification, as a player; returns the
/// transport state and the player's id.
async fn handshake(ws: &mut Ws) -> (snow::TransportState, String) {
    let suite = "25519_ChaChaPoly_SHA256";
    let params: snow::params::NoiseParams = format!("Noise_KKpsk2_{suite}").parse().unwrap();
    let kp = snow::Builder::new(params.clone())
        .generate_keypair()
        .unwrap();
    let id = proto::b64url(&kp.public);
    let init = proto::envelope(
        "client/init",
        json!({ "client_id": id, "version": 1, "suite": suite }),
    );
    ws.send(Message::text(init.clone())).await.unwrap();
    let mut texts = Vec::new();
    while texts.len() < 2 {
        if let Message::Text(t) = ws.next().await.unwrap().unwrap() {
            texts.push(t.to_string());
        }
    }
    let server_init: Value = serde_json::from_str(&texts[0]).unwrap();
    let key =
        proto::key_from_b64url(server_init["payload"]["server_id"].as_str().unwrap()).unwrap();
    let m1: Value = serde_json::from_str(&texts[1]).unwrap();
    let data = proto::from_b64url(m1["payload"]["data"].as_str().unwrap()).unwrap();
    let mut prologue = init.into_bytes();
    prologue.extend_from_slice(texts[0].as_bytes());
    let mut hs = snow::Builder::new(params)
        .local_private_key(&kp.private)
        .unwrap()
        .remote_public_key(&key)
        .unwrap()
        .prologue(&prologue)
        .unwrap()
        .psk(2, &proto::SENTINEL_PSK)
        .unwrap()
        .build_responder()
        .unwrap();
    let mut buf = vec![0u8; 65_535];
    hs.read_message(&data, &mut buf).unwrap();
    let n = hs.write_message(b"{}", &mut buf).unwrap();
    let m2 = proto::envelope(
        "noise/handshake",
        json!({ "data": proto::b64url(&buf[..n]) }),
    );
    ws.send(Message::text(m2)).await.unwrap();
    (hs.into_transport_mode().unwrap(), id)
}

async fn send_json(ws: &mut Ws, noise: &mut snow::TransportState, kind: &str, payload: Value) {
    let mut plain = vec![0u8];
    plain.extend_from_slice(proto::envelope(kind, payload).as_bytes());
    let mut buf = vec![0u8; plain.len() + 16];
    let n = noise.write_message(&plain, &mut buf).unwrap();
    ws.send(Message::binary(buf[..n].to_vec())).await.unwrap();
}

/// Everything received, as (JSON type or "audio", payload or
/// [chunk timestamp, send_ahead]).
async fn recv(ws: &mut Ws, noise: &mut snow::TransportState) -> (String, Value) {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .expect("message within 5 s")
            .unwrap()
            .unwrap();
        if let Message::Binary(b) = msg {
            let mut plain = vec![0u8; b.len()];
            let n = noise.read_message(&b, &mut plain).unwrap();
            if plain[0] == 4 {
                let ts = i64::from_be_bytes(plain[1..9].try_into().unwrap());
                let ahead = u32::from_be_bytes(plain[9..13].try_into().unwrap());
                return ("audio".into(), json!([ts, ahead]));
            }
            let v: Value = serde_json::from_slice(&plain[1..n]).unwrap();
            return (v["type"].as_str().unwrap().into(), v["payload"].clone());
        }
    }
}

async fn wait_for(ws: &mut Ws, noise: &mut snow::TransportState, kind: &str) -> Value {
    loop {
        let (k, p) = recv(ws, noise).await;
        if k == kind {
            return p;
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn test_speaker_on_sendspin_player_streams_and_pauses() {
    let state = AppState::new(OutputKind::Null);
    let clock = state.engine.read().await.audio().clock();
    let server = SendspinServer::new(clock.clone(), Identity::generate(), "Audio Ninja");
    assert!(sendspin::install(server.clone()).is_ok());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.serve(listener));

    let (mut ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{PATH}"))
        .await
        .unwrap();
    let (mut noise, id) = handshake(&mut ws).await;
    wait_for(&mut ws, &mut noise, "server/hello").await;
    send_json(&mut ws, &mut noise, "client/hello", json!({
        "name": "Patio",
        "supported_roles": ["player@v1"],
        "player@v1_support": {
            "supported_formats": [{ "codec": "pcm", "channels": 2, "sample_rate": 48000, "bit_depth": 16 }],
            "buffer_capacity": 2_000_000,
        },
        "supported_pair_methods": { "pairing_psk": {} },
        "unpaired_access": { "enabled": true },
    }))
    .await;
    wait_for(&mut ws, &mut noise, "group/update").await;

    let app = Router::new()
        .route("/api/v1/layout", post(api::set_layout))
        .route("/api/v1/sinks", get(api::list_sinks))
        .route("/api/v1/routing", post(api::set_routing))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/transport/pause", post(api::transport_pause))
        .with_state(state);

    let sink_id = format!("sendspin:{id}");
    let listed = send(&app, "GET", "/api/v1/sinks", None).await.1;
    let patio = listed["sinks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == sink_id)
        .unwrap_or_else(|| panic!("player not listed: {listed}"));
    assert_eq!(patio["kind"], "sendspin");
    assert_eq!(patio["name"], "Patio (Sendspin)");

    send(
        &app,
        "POST",
        "/api/v1/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let routes = json!({"routes": [
        {"speaker_id": "FL", "sink_id": "null", "channel": 0},
        {"speaker_id": "FR", "sink_id": sink_id, "channel": 0},
    ]});
    let (code, body) = send(&app, "POST", "/api/v1/routing", Some(routes)).await;
    assert_eq!(code, StatusCode::OK, "{body}");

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

    // Opening the routed sink (on load) approves the player.
    let act = wait_for(&mut ws, &mut noise, "server/activate").await;
    assert_eq!(act["activities"], json!(["playback"]));
    send_json(
        &mut ws,
        &mut noise,
        "client/state",
        json!({
            "available": true,
            "player": { "output_delay_ms": 0, "required_lead_time_ms": 0, "min_buffer_ms": 100,
                        "supported_commands": [] },
        }),
    )
    .await;

    send(&app, "POST", "/api/v1/transport/play", None).await;
    let start = wait_for(&mut ws, &mut noise, "stream/start").await;
    assert_eq!(start["player"]["codec"], "pcm");
    assert_eq!(start["player"]["channels"], 2);
    // send_ahead is stamped as each chunk leaves: the first ones go out
    // about one lead (300 ms) before they are due.
    let first = wait_for(&mut ws, &mut noise, "audio").await;
    let ahead = first[1].as_i64().unwrap();
    assert!(
        (150_000..=400_000).contains(&ahead),
        "first chunk sent {ahead} µs ahead"
    );
    let mut last = first[0].as_i64().unwrap();
    for _ in 0..10 {
        let t = wait_for(&mut ws, &mut noise, "audio").await[0]
            .as_i64()
            .unwrap();
        assert_eq!(t - last, 20_000, "contiguous 20 ms chunks");
        last = t;
    }

    send(&app, "POST", "/api/v1/transport/pause", None).await;
    assert_eq!(
        wait_for(&mut ws, &mut noise, "stream/end").await,
        json!({ "roles": ["player"] })
    );
}
