// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::result_large_err)] // tungstenite's upgrade callback signature

//! The Sendspin server over real WebSockets on localhost, against a test
//! player written from the specification: Noise KKpsk2 as responder with
//! the Sentinel PSK, then the player@v1 message flow.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::sink::sendspin::{proto, Identity, SendspinServer, LEAD_NS, PATH};
use audio_ninja::sink::{SinkKind, SpeakerSink};

const MS: i64 = 1_000_000;

type Ws<S> = WebSocketStream<S>;

/// A test player: does the handshake and speaks JSON over Noise.
struct TestPlayer<S> {
    ws: Ws<S>,
    noise: snow::TransportState,
    client_id: String,
}

fn hello(name: &str, formats: Value, unpaired: bool) -> Value {
    json!({
        "name": name,
        "supported_roles": ["player@v1", "controller@v1"],
        "player@v1_support": { "supported_formats": formats, "buffer_capacity": 1_000_000 },
        "supported_pair_methods": { "pairing_psk": {} },
        "unpaired_access": { "enabled": unpaired },
    })
}

/// Mono PCM first (highest priority), then others.
fn mono_and_stereo() -> Value {
    json!([
        { "codec": "pcm", "channels": 1, "sample_rate": 48000, "bit_depth": 16 },
        { "codec": "pcm", "channels": 2, "sample_rate": 48000, "bit_depth": 16 },
        { "codec": "flac", "channels": 2, "sample_rate": 48000, "bit_depth": 24 },
    ])
}

impl<S> TestPlayer<S>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    async fn handshake(mut ws: Ws<S>, suite: &str, hello: Value) -> (Self, String) {
        let params: snow::params::NoiseParams = format!("Noise_KKpsk2_{suite}").parse().unwrap();
        let kp = snow::Builder::new(params.clone())
            .generate_keypair()
            .unwrap();
        let client_id = proto::b64url(&kp.public);
        let init = proto::envelope(
            "client/init",
            json!({ "client_id": client_id, "version": 1, "suite": suite }),
        );
        ws.send(Message::text(init.clone())).await.unwrap();

        let server_init = text(&mut ws).await;
        let v: Value = serde_json::from_str(&server_init).unwrap();
        assert_eq!(v["type"], "server/init", "{v}");
        assert_eq!(v["payload"]["version"], 1);
        let server_id = v["payload"]["server_id"].as_str().unwrap().to_string();
        let server_key = proto::key_from_b64url(&server_id).expect("43-char key");

        let m1: Value = serde_json::from_str(&text(&mut ws).await).unwrap();
        assert_eq!(m1["type"], "noise/handshake");
        let data = proto::from_b64url(m1["payload"]["data"].as_str().unwrap()).unwrap();

        let mut prologue = init.into_bytes();
        prologue.extend_from_slice(server_init.as_bytes());
        let mut hs = snow::Builder::new(params)
            .local_private_key(&kp.private)
            .unwrap()
            .remote_public_key(&server_key)
            .unwrap()
            .prologue(&prologue)
            .unwrap()
            .psk(2, &proto::SENTINEL_PSK)
            .unwrap()
            .build_responder()
            .unwrap();
        let mut buf = vec![0u8; 65_535];
        let n = hs.read_message(&data, &mut buf).unwrap();
        let p: Value = serde_json::from_slice(&buf[..n]).unwrap();
        assert_eq!(p["psk_category"], "sn");
        assert_eq!(p["psk_id"], proto::SENTINEL_PSK_ID);
        let n = hs.write_message(b"{}", &mut buf).unwrap();
        let m2 = proto::envelope(
            "noise/handshake",
            json!({ "data": proto::b64url(&buf[..n]) }),
        );
        ws.send(Message::text(m2)).await.unwrap();

        let mut me = Self {
            ws,
            noise: hs.into_transport_mode().unwrap(),
            client_id,
        };
        let (kind, payload) = me.recv_json().await;
        assert_eq!(kind, "server/hello");
        let name = payload["name"].as_str().unwrap().to_string();
        me.send("client/hello", hello).await;
        (me, name)
    }

    async fn send(&mut self, kind: &str, payload: Value) {
        let mut plain = vec![0u8];
        plain.extend_from_slice(proto::envelope(kind, payload).as_bytes());
        let mut buf = vec![0u8; plain.len() + 16];
        let n = self.noise.write_message(&plain, &mut buf).unwrap();
        self.ws
            .send(Message::binary(buf[..n].to_vec()))
            .await
            .unwrap();
    }

    /// The next decrypted binary message.
    async fn recv(&mut self) -> Vec<u8> {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(5), self.ws.next())
                .await
                .expect("message within 5 s")
                .expect("open")
                .unwrap();
            if let Message::Binary(b) = msg {
                let mut plain = vec![0u8; b.len()];
                let n = self.noise.read_message(&b, &mut plain).unwrap();
                plain.truncate(n);
                return plain;
            }
        }
    }

    /// The next JSON message, skipping audio chunks.
    async fn recv_json(&mut self) -> (String, Value) {
        loop {
            let plain = self.recv().await;
            if plain[0] == 0 {
                let v: Value = serde_json::from_slice(&plain[1..]).unwrap();
                return (
                    v["type"].as_str().unwrap().to_string(),
                    v["payload"].clone(),
                );
            }
        }
    }

    async fn expect(&mut self, kind: &str) -> Value {
        let (k, p) = self.recv_json().await;
        assert_eq!(k, kind, "got {k}: {p}");
        p
    }
}

async fn text<S>(ws: &mut Ws<S>) -> String
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    loop {
        match tokio::time::timeout(Duration::from_secs(5), ws.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
        {
            Message::Text(t) => return t.to_string(),
            Message::Close(_) => panic!("closed"),
            _ => continue,
        }
    }
}

async fn start() -> (Arc<SendspinServer>, SocketAddr, Arc<MonotonicClock>) {
    let clock = Arc::new(MonotonicClock::new());
    let server = SendspinServer::new(clock.clone(), Identity::generate(), "Audio Ninja test");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.clone().serve(listener));
    (server, addr, clock)
}

async fn connect(addr: SocketAddr) -> Ws<MaybeTlsStream<TcpStream>> {
    let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{addr}{PATH}"))
        .await
        .unwrap();
    ws
}

fn player_state() -> Value {
    json!({
        "available": true,
        "player": {
            "volume": 80, "muted": false, "output_delay_ms": 0,
            "required_lead_time_ms": 50, "min_buffer_ms": 100,
            "supported_commands": ["volume", "mute"],
        },
    })
}

#[tokio::test]
async fn test_player_is_approved_by_routing_and_streams_pcm() {
    let (server, addr, clock) = start().await;
    let ws = connect(addr).await;
    let (mut p, name) = TestPlayer::handshake(
        ws,
        "25519_ChaChaPoly_SHA256",
        hello("Kitchen", mono_and_stereo(), true),
    )
    .await;
    assert_eq!(name, "Audio Ninja test");

    // Not approved yet: connected, but nothing to do.
    let act = p.expect("server/activate").await;
    assert_eq!(act, json!({ "activities": [], "active_roles": [] }));
    let group = p.expect("group/update").await;
    assert_eq!(group["playback_state"], "stopped");
    assert_eq!(group["group_id"].as_str().unwrap().len(), 43);

    let listed = server.players();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, format!("sendspin:{}", p.client_id));
    assert_eq!(listed[0].kind, SinkKind::Sendspin);
    assert_eq!(listed[0].name, "Kitchen (Sendspin)");

    // Time sync answers on the server clock, in µs.
    p.send("client/time", json!({ "client_transmitted": 123 }))
        .await;
    let t = p.expect("server/time").await;
    assert_eq!(t["client_transmitted"], 123);
    let (t2, t3) = (
        t["server_received"].as_i64().unwrap(),
        t["server_transmitted"].as_i64().unwrap(),
    );
    let now = clock.now_ns() / 1000;
    assert!(t2 <= t3 && t3 <= now && now - t2 < 1_000_000, "{t}");

    // Routing a speaker to the player approves it.
    let id = p.client_id.clone();
    let mut sink = server.open(&id, 48_000);
    let act = p.expect("server/activate").await;
    assert_eq!(
        act,
        json!({ "activities": ["playback"], "active_roles": ["player@v1"] })
    );
    p.send("client/state", player_state()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    // 100 ms of audio, due one lead from now.
    sink.shared().running.store(true, Ordering::Release);
    let pts = clock.now_ns() + LEAD_NS;
    let block: Vec<f32> = (0..480)
        .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
        .collect();
    for n in 0..10 {
        sink.write_timed(pts + n * 10 * MS, &block);
    }

    let start = p.expect("stream/start").await;
    assert_eq!(
        start["player"],
        json!({ "codec": "pcm", "sample_rate": 48000, "channels": 1, "bit_depth": 16 }),
        "the first listed format"
    );
    assert!(start["server_transmitted"].as_i64().unwrap() > 0);
    assert_eq!(p.expect("group/update").await["playback_state"], "playing");

    let mut chunks = Vec::new();
    while chunks.len() < 5 {
        let m = p.recv().await;
        assert_eq!(m[0], 4, "audio chunk");
        chunks.push(m);
    }
    for (i, c) in chunks.iter().enumerate() {
        assert_eq!(c.len(), 13 + 960 * 2, "20 ms of mono 16-bit");
        let ts = i64::from_be_bytes(c[1..9].try_into().unwrap());
        assert_eq!(ts, (pts + i as i64 * 20 * MS) / 1000);
        let ahead = u32::from_be_bytes(c[9..13].try_into().unwrap()) as i64;
        // All were written at once: chunk i is 20 ms further ahead.
        let lead = ahead - i as i64 * 20_000;
        assert!(
            (LEAD_NS / 1000 - 200_000..=LEAD_NS / 1000).contains(&lead),
            "chunk {i}: send_ahead {ahead} µs"
        );
        assert_eq!(&c[13..15], &16384i16.to_le_bytes(), "0.5 as LE PCM");
    }

    // Pausing ends the stream.
    sink.shared().flush.store(true, Ordering::Release);
    assert_eq!(p.expect("stream/end").await, json!({ "roles": ["player"] }));
    assert_eq!(p.expect("group/update").await["playback_state"], "stopped");

    // Unrouting withdraws the approval.
    drop(sink);
    assert_eq!(
        p.expect("server/activate").await,
        json!({ "activities": [], "active_roles": [] })
    );

    // Goodbye: the player leaves the list.
    p.send("client/goodbye", json!({ "reason": "shutdown" }))
        .await;
    for _ in 0..50 {
        if server.players().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(server.players().is_empty());
}

#[tokio::test]
async fn test_bad_init_gets_server_error() {
    let (_server, addr, _clock) = start().await;
    let mut ws = connect(addr).await;
    let init = proto::envelope(
        "client/init",
        json!({ "client_id": proto::b64url(&[1u8; 32]), "version": 2, "suite": "25519_AESGCM_SHA256" }),
    );
    ws.send(Message::text(init)).await.unwrap();
    let v: Value = serde_json::from_str(&text(&mut ws).await).unwrap();
    assert_eq!(
        v,
        json!({ "type": "server/error", "payload": { "reason": "unsupported_version" } })
    );

    // The endpoint path and the Origin rule are enforced at the upgrade.
    assert!(
        tokio_tungstenite::connect_async(format!("ws://{addr}/other"))
            .await
            .is_err()
    );
    let mut req = tokio_tungstenite::tungstenite::client::IntoClientRequest::into_client_request(
        format!("ws://{addr}{PATH}"),
    )
    .unwrap();
    req.headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    assert!(tokio_tungstenite::connect_async(req).await.is_err());
}

#[tokio::test]
async fn test_player_without_unpaired_access_is_not_activated() {
    let (server, addr, _clock) = start().await;
    let ws = connect(addr).await;
    let (mut p, _) = TestPlayer::handshake(
        ws,
        "25519_AESGCM_SHA256",
        hello("Office", mono_and_stereo(), false),
    )
    .await;
    p.expect("server/activate").await;
    p.expect("group/update").await;
    let id = p.client_id.clone();
    let _sink = server.open(&id, 48_000);
    // No activation follows; the sink says why.
    let next = tokio::time::timeout(Duration::from_millis(300), p.recv_json()).await;
    assert!(next.is_err(), "unexpected message: {next:?}");
    let info = server.probe(&id);
    assert!(info.name.contains("needs pairing"), "{}", info.name);
}

/// The server connects to a player (as for one found over mDNS), with the
/// AES-GCM suite and a stereo 24-bit player.
#[tokio::test]
async fn test_server_initiated_connection() {
    let clock = Arc::new(MonotonicClock::new());
    let server = SendspinServer::new(clock.clone(), Identity::generate(), "Audio Ninja test");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let conn = tokio::spawn(server.clone().connect_to(addr, PATH));

    let (stream, _) = listener.accept().await.unwrap();
    let ws = tokio_tungstenite::accept_hdr_async(
        stream,
        |req: &tokio_tungstenite::tungstenite::handshake::server::Request, resp| {
            assert_eq!(req.uri().path(), PATH);
            assert!(!req.headers().contains_key("origin"), "no Origin header");
            Ok(resp)
        },
    )
    .await
    .unwrap();
    let formats = json!([{ "codec": "pcm", "channels": 2, "sample_rate": 48000, "bit_depth": 24 }]);
    let (mut p, _) =
        TestPlayer::handshake(ws, "25519_AESGCM_SHA256", hello("Den", formats, true)).await;
    p.expect("server/activate").await;
    p.expect("group/update").await;

    let id = p.client_id.clone();
    let mut sink = server.open(&id, 48_000);
    p.expect("server/activate").await;
    p.send("client/state", player_state()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    sink.shared().running.store(true, Ordering::Release);
    let pts = clock.now_ns() + LEAD_NS;
    sink.write_timed(pts, &[0.25; 960]);
    let start = p.expect("stream/start").await;
    assert_eq!(start["player"]["channels"], 2);
    assert_eq!(start["player"]["bit_depth"], 24);
    p.expect("group/update").await;
    let chunk = p.recv().await;
    assert_eq!(
        chunk.len(),
        13 + 960 * 2 * 3,
        "stereo 24-bit, channel duplicated"
    );
    assert_eq!(&chunk[13..16], &chunk[16..19], "both channels carry it");

    p.send("client/goodbye", json!({ "reason": "user_request" }))
        .await;
    let reason = tokio::time::timeout(Duration::from_secs(5), conn)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(reason.as_deref(), Some("user_request"));
}

/// Decode a FLAC stream (header and frames) to i16 samples with symphonia.
fn decode_flac(bytes: Vec<u8>) -> Vec<i16> {
    use symphonia::core::formats::TrackType;
    use symphonia::core::io::MediaSourceStream;
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(bytes)), Default::default());
    let mut hint = symphonia::core::formats::probe::Hint::new();
    hint.with_extension("flac");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, mss, Default::default(), Default::default())
        .expect("probe");
    let track = format.default_track(TrackType::Audio).unwrap();
    let params = track.codec_params.as_ref().unwrap().audio().unwrap();
    let mut dec = symphonia::default::get_codecs()
        .make_audio_decoder(params, &Default::default())
        .unwrap();
    let mut out = Vec::new();
    let mut samples = Vec::<i16>::new();
    while let Ok(Some(packet)) = format.next_packet() {
        let d = dec.decode(&packet).expect("decode");
        d.copy_to_vec_interleaved(&mut samples);
        out.extend_from_slice(&samples);
    }
    out
}

#[tokio::test]
async fn test_flac_stream_for_a_player_that_lists_it_first() {
    use base64::Engine;
    let (server, addr, clock) = start().await;
    let ws = connect(addr).await;
    let formats = json!([
        { "codec": "flac", "channels": 1, "sample_rate": 48000, "bit_depth": 16 },
        { "codec": "pcm", "channels": 1, "sample_rate": 48000, "bit_depth": 16 },
    ]);
    let (mut p, _) =
        TestPlayer::handshake(ws, "25519_ChaChaPoly_SHA256", hello("Attic", formats, true)).await;
    p.expect("server/activate").await;
    p.expect("group/update").await;
    let id = p.client_id.clone();
    let mut sink = server.open(&id, 48_000);
    p.expect("server/activate").await;
    p.send("client/state", player_state()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    sink.shared().running.store(true, Ordering::Release);
    let pts = clock.now_ns() + LEAD_NS;
    sink.write_timed(pts, &[0.5; 4800]);

    let start = p.expect("stream/start").await;
    assert_eq!(start["player"]["codec"], "flac");
    let header = base64::engine::general_purpose::STANDARD
        .decode(
            start["player"]["codec_header"]
                .as_str()
                .expect("codec_header"),
        )
        .unwrap();
    assert_eq!(header.len(), 42);
    assert_eq!(&header[..4], b"fLaC");
    p.expect("group/update").await;

    let mut stream = header;
    let mut sizes = Vec::new();
    for i in 0..5 {
        let c = p.recv().await;
        assert_eq!(c[0], 4);
        let ts = i64::from_be_bytes(c[1..9].try_into().unwrap());
        assert_eq!(ts, (pts + i * 20 * MS) / 1000);
        sizes.push(c.len() - 13);
        stream.extend_from_slice(&c[13..]);
    }
    // A constant signal codes as constant subframes: a few bytes a chunk.
    assert!(sizes.iter().all(|&n| n < 32), "chunk sizes {sizes:?}");
    let samples = decode_flac(stream);
    assert_eq!(samples.len(), 5 * 960);
    assert!(samples.iter().all(|&s| s == 16384), "0.5 as 16-bit");
}

#[tokio::test]
async fn test_player_with_no_producible_format_is_not_activated() {
    let (server, addr, _clock) = start().await;
    let ws = connect(addr).await;
    let formats =
        json!([{ "codec": "opus", "channels": 2, "sample_rate": 48000, "bit_depth": 16 }]);
    let (mut p, _) =
        TestPlayer::handshake(ws, "25519_AESGCM_SHA256", hello("Opus only", formats, true)).await;
    p.expect("server/activate").await;
    p.expect("group/update").await;
    let id = p.client_id.clone();
    let _sink = server.open(&id, 48_000);
    let next = tokio::time::timeout(Duration::from_millis(300), p.recv_json()).await;
    assert!(next.is_err(), "unexpected message: {next:?}");
    assert!(
        server.probe(&id).name.contains("no format"),
        "{}",
        server.probe(&id).name
    );
}

#[tokio::test]
async fn test_player_buffer_needs_set_the_lead() {
    let (server, addr, clock) = start().await;
    let ws = connect(addr).await;
    let (mut p, _) = TestPlayer::handshake(
        ws,
        "25519_ChaChaPoly_SHA256",
        hello("Garage", mono_and_stereo(), true),
    )
    .await;
    p.expect("server/activate").await;
    p.expect("group/update").await;
    let id = p.client_id.clone();
    let mut sink = server.open(&id, 48_000);
    p.expect("server/activate").await;
    let mut state = player_state();
    state["player"]["min_buffer_ms"] = json!(400);
    state["player"]["required_lead_time_ms"] = json!(250);
    p.send("client/state", state.clone()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(sink.lead_ns(), 420 * MS, "400 ms buffer plus margin");

    // A chunk with too little lead does not start the stream; the next,
    // far enough ahead, does.
    sink.shared().running.store(true, Ordering::Release);
    let now = clock.now_ns();
    sink.write_timed(now + 100 * MS, &[0.1; 960]);
    sink.write_timed(now + 450 * MS, &[0.1; 960]);
    p.expect("stream/start").await;
    p.expect("group/update").await;
    let c = p.recv().await;
    let ts = i64::from_be_bytes(c[1..9].try_into().unwrap());
    assert_eq!(
        ts,
        (now + 450 * MS) / 1000,
        "started on the chunk with enough lead"
    );

    // More than the engine can give: listed with the reason, lead capped.
    state["player"]["min_buffer_ms"] = json!(1000);
    p.send("client/state", state).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        server.probe(&id).name.contains("needs 1000 ms"),
        "{}",
        server.probe(&id).name
    );
    assert_eq!(sink.lead_ns(), audio_ninja::sink::sendspin::MAX_LEAD_NS);
}

#[tokio::test]
async fn test_open_refuses_rates_the_player_cannot_take() {
    let (server, addr, _clock) = start().await;
    assert!(
        server.check_rate("anyone", 96_000).is_err(),
        "not a Sendspin rate"
    );
    assert!(
        server.check_rate("anyone", 48_000).is_ok(),
        "unknown players: any Sendspin rate"
    );
    let ws = connect(addr).await;
    let formats = json!([{ "codec": "pcm", "channels": 2, "sample_rate": 44100, "bit_depth": 16 }]);
    let (mut p, _) =
        TestPlayer::handshake(ws, "25519_ChaChaPoly_SHA256", hello("Porch", formats, true)).await;
    p.expect("server/activate").await;
    let id = p.client_id.clone();
    let err = server.check_rate(&id, 48_000).unwrap_err();
    assert!(err.contains("44100"), "{err}");
    assert!(server.check_rate(&id, 44_100).is_ok());
}

#[tokio::test]
async fn test_idle_connections_count_toward_the_limit() {
    let (_server, addr, _clock) = start().await;
    // 64 sockets that never upgrade hold every slot until they time out.
    let mut idle = Vec::new();
    for _ in 0..64 {
        idle.push(TcpStream::connect(addr).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let refused = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_tungstenite::connect_async(format!("ws://{addr}{PATH}")),
    )
    .await
    .expect("answered at once");
    assert!(refused.is_err(), "a 65th connection is refused");

    // A slot frees when an idle socket goes away.
    idle.pop();
    tokio::time::sleep(Duration::from_millis(100)).await;
    connect(addr).await;
}

#[tokio::test]
async fn test_players_that_stop_answering_pings_are_dropped() {
    let (server, addr, _clock) = start().await;
    server.set_idle_timeout(Duration::from_millis(300));
    let hello = || hello("Kitchen", mono_and_stereo(), true);

    // Reading lets the WebSocket answer the server's pings: still there.
    let (mut alive, _) =
        TestPlayer::handshake(connect(addr).await, "25519_ChaChaPoly_SHA256", hello()).await;
    alive.expect("server/activate").await;
    let until = tokio::time::Instant::now() + Duration::from_millis(900);
    while tokio::time::Instant::now() < until {
        // Decrypted, so the Noise counters stay in step.
        let _ = tokio::time::timeout(Duration::from_millis(50), alive.recv()).await;
    }
    alive
        .send("client/time", json!({ "client_transmitted": 1 }))
        .await;
    alive.expect("server/time").await;

    // A player that never reads never answers: the server closes it.
    let (mut silent, _) =
        TestPlayer::handshake(connect(addr).await, "25519_ChaChaPoly_SHA256", hello()).await;
    silent.expect("server/activate").await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    let closed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match silent.ws.next().await {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                Some(Ok(_)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the silent player is closed");
}
