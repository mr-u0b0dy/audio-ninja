// SPDX-License-Identifier: Apache-2.0

//! The Snapcast server over real TCP on localhost, with a test client that
//! speaks the protocol from its specification.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::sink::snapcast::proto::{self, Base, Hello};
use audio_ninja::sink::snapcast::{SnapcastServer, BUFFER_MS, LEAD_NS};
use audio_ninja::sink::{SinkKind, SpeakerSink};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const MS: i64 = 1_000_000;

async fn start() -> (Arc<SnapcastServer>, SocketAddr, Arc<MonotonicClock>) {
    let clock = Arc::new(MonotonicClock::new());
    let server = SnapcastServer::new(clock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server.clone().serve(listener));
    (server, addr, clock)
}

struct Client {
    stream: TcpStream,
}

impl Client {
    async fn connect(addr: SocketAddr, id: &str) -> Self {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let hello = Hello {
            id: id.into(),
            host_name: format!("{id}-host"),
            client_name: "Snapclient".into(),
            version: "0.0.0".into(),
            instance: 1,
            protocol_version: 2,
            ..Hello::default()
        };
        let json = serde_json::to_string(&hello).unwrap();
        let msg = proto::message(proto::HELLO, 0, &proto::string_payload(&json));
        stream.write_all(&msg).await.unwrap();
        Self { stream }
    }

    async fn next(&mut self) -> (Base, Vec<u8>) {
        tokio::time::timeout(
            Duration::from_secs(2),
            proto::read_message(&mut self.stream),
        )
        .await
        .expect("a message in time")
        .expect("a well-formed message")
    }

    async fn next_of(&mut self, kind: u16) -> (Base, Vec<u8>) {
        loop {
            let m = self.next().await;
            if m.0.kind == kind {
                return m;
            }
        }
    }

    /// Skip the settings and codec header sent on connect.
    async fn handshake(addr: SocketAddr, id: &str) -> Self {
        let mut c = Self::connect(addr, id).await;
        c.next_of(proto::CODEC_HEADER).await;
        c
    }
}

async fn wait_for(mut cond: impl FnMut() -> bool) {
    for _ in 0..200 {
        if cond() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("condition not met in 2 s");
}

#[test]
fn test_base_round_trip() {
    let base = Base {
        kind: proto::TIME,
        id: 7,
        refers_to: 3,
        sent_ns: -1_500_000_000,
        received_ns: 1_234_567_000,
        size: 8,
    };
    assert_eq!(Base::decode(&base.encode()), base);
    assert_eq!(proto::to_tv(-1), (-1, 999_999));
    assert_eq!(proto::from_tv(-1, 999_999), -1000);
}

#[test]
fn test_pcm_codec_header() {
    let p = proto::pcm_codec_header(44_100, 16, 1);
    let (codec, riff) = proto::parse_codec_header(&p).unwrap();
    assert_eq!(codec, "pcm");
    assert_eq!(riff.len(), 44);
    assert_eq!(&riff[0..4], b"RIFF");
    assert_eq!(&riff[8..16], b"WAVEfmt ");
    let u16_at = |i: usize| u16::from_le_bytes([riff[i], riff[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes(riff[i..i + 4].try_into().unwrap());
    assert_eq!(u16_at(20), 1, "integer PCM");
    assert_eq!(u16_at(22), 1, "channels");
    assert_eq!(u32_at(24), 44_100);
    assert_eq!(u32_at(28), 88_200, "byte rate");
    assert_eq!(u16_at(32), 2, "block align");
    assert_eq!(u16_at(34), 16, "bits");
}

#[test]
fn test_wire_chunk_layout() {
    let m = proto::wire_chunk_message(2_500_000_000, &[1, 2, 3, 4]);
    let base = Base::decode(m[..proto::BASE_LEN].try_into().unwrap());
    assert_eq!(base.kind, proto::WIRE_CHUNK);
    assert_eq!(base.size as usize, m.len() - proto::BASE_LEN);
    let (ts, data) = proto::parse_wire_chunk(&m[proto::BASE_LEN..]).unwrap();
    assert_eq!(ts, 2_500_000_000);
    assert_eq!(data, &[1, 2, 3, 4]);
}

#[tokio::test]
async fn test_hello_gets_settings_then_codec_header() {
    let (server, addr, _) = start().await;
    let mut c = Client::connect(addr, "c1").await;

    let (base, payload) = c.next().await;
    assert_eq!(base.kind, proto::SERVER_SETTINGS);
    let settings: serde_json::Value =
        serde_json::from_str(proto::read_string(&payload).unwrap()).unwrap();
    assert_eq!(settings["bufferMs"], BUFFER_MS);
    assert_eq!(settings["volume"], 100);
    assert_eq!(settings["muted"], false);

    let (base, payload) = c.next().await;
    assert_eq!(base.kind, proto::CODEC_HEADER);
    let (codec, riff) = proto::parse_codec_header(&payload).unwrap();
    assert_eq!(codec, "pcm");
    assert_eq!(u32::from_le_bytes(riff[24..28].try_into().unwrap()), 48_000);

    wait_for(|| !server.clients().is_empty()).await;
    let clients = server.clients();
    assert_eq!(clients.len(), 1);
    assert_eq!(clients[0].id, "snapcast:c1");
    assert_eq!(clients[0].name, "c1-host (Snapcast)");
    assert_eq!(clients[0].kind, SinkKind::Snapcast);
    assert_eq!(clients[0].capabilities.max_channels, 1);
}

#[tokio::test]
async fn test_time_reply_carries_server_offset() {
    let (_server, addr, clock) = start().await;
    let mut c = Client::handshake(addr, "c1").await;

    // A client whose clock is 5 s behind the server's.
    let sent = clock.now_ns() - 5_000 * MS;
    let request = proto::message_with(
        Base {
            kind: proto::TIME,
            id: 42,
            sent_ns: sent,
            ..Base::default()
        },
        &proto::time_payload(0),
    );
    c.stream.write_all(&request).await.unwrap();

    let (base, payload) = c.next_of(proto::TIME).await;
    assert_eq!(base.refers_to, 42);
    let latency = proto::parse_time(&payload).unwrap();
    // latency = server receive − client send: the offset plus transit.
    assert!(
        (5_000 * MS..5_100 * MS).contains(&latency),
        "latency {latency}"
    );
    // The receive stamp is consistent with it, and sent follows received.
    let sent_us = sent / 1000 * 1000;
    assert!((base.received_ns - (sent_us + latency)).abs() <= 2_000);
    assert!(base.sent_ns >= base.received_ns - 1_000);
}

#[tokio::test]
async fn test_sink_sends_chunks_stamped_for_their_presentation_time() {
    let (server, addr, clock) = start().await;
    let mut c = Client::handshake(addr, "c1").await;
    wait_for(|| !server.clients().is_empty()).await;

    let mut sink = server.open("c1", 44_100);
    assert_eq!(sink.channels(), 1);
    assert_eq!(sink.lead_ns(), LEAD_NS);
    // Opening at a new rate restarts the client's stream in that format.
    let (_, payload) = c.next_of(proto::CODEC_HEADER).await;
    let (_, riff) = proto::parse_codec_header(&payload).unwrap();
    assert_eq!(u32::from_le_bytes(riff[24..28].try_into().unwrap()), 44_100);

    let pts = (clock.now_ns() + 300 * MS) / 1000 * 1000;
    assert_eq!(sink.write_timed(pts, &[0.0, 0.5, -1.0, 1.5]), 4);
    let (_, payload) = c.next_of(proto::WIRE_CHUNK).await;
    let (ts, data) = proto::parse_wire_chunk(&payload).unwrap();
    assert_eq!(ts, pts - BUFFER_MS * MS, "played at pts after the buffer");
    let samples: Vec<i16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| i16::from_le_bytes(b))
        .collect();
    assert_eq!(samples, [0, 16384, -32767, 32767]);

    // Without a timestamp, audio follows on from what is queued.
    sink.write_interleaved(&[0.25; 441]);
    let (_, payload) = c.next_of(proto::WIRE_CHUNK).await;
    let (ts, data) = proto::parse_wire_chunk(&payload).unwrap();
    let after = pts + 4 * 1_000_000_000 / 44_100;
    assert!((ts - (after - BUFFER_MS * MS)).abs() <= 1_000, "ts {ts}");
    assert_eq!(data.len(), 441 * 2);
}

#[tokio::test]
async fn test_sink_plays_frames_as_their_time_comes() {
    let (server, _addr, clock) = start().await;
    // No client: audio is dropped, but time still passes for the engine.
    let mut sink = server.open("nobody", 48_000);
    assert!(!sink.connected());
    let sh = sink.shared().clone();
    sh.running.store(true, Ordering::Release);

    let pts = clock.now_ns() + 50 * MS;
    let block = vec![0.1f32; 4800]; // 100 ms
    assert_eq!(sink.write_timed(pts, &block), 4800);
    assert_eq!(sink.queued_frames(), 4800);
    assert_eq!(sh.frames_played.load(Ordering::Relaxed), 0);

    tokio::time::sleep(Duration::from_millis(100)).await;
    let played = sh.frames_played.load(Ordering::Relaxed);
    assert!((1..4800).contains(&played), "played {played} mid-way");
    // The heard marker says when frame `heard_frame` plays, exactly.
    let frame = sh.heard_frame.load(Ordering::Relaxed);
    let at = sh.heard_at_ns.load(Ordering::Acquire);
    assert!(at > 0);
    let at_engine = clock.ns_at(audio_ninja::sink::time_origin() + Duration::from_nanos(at as u64));
    let expected = pts + (frame as i64) * 1_000_000_000 / 48_000;
    assert!(
        (at_engine - expected).abs() < MS,
        "heard {at_engine} vs {expected}"
    );

    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(sh.frames_played.load(Ordering::Relaxed), 4800);
    assert_eq!(sink.queued_frames(), 0);
    assert_eq!(sh.underruns.load(Ordering::Relaxed), 1, "ran dry once");
    assert_eq!(sh.device_errors.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn test_flush_restarts_the_client_stream() {
    let (server, addr, clock) = start().await;
    let mut c = Client::handshake(addr, "c1").await;
    wait_for(|| !server.clients().is_empty()).await;
    let mut sink = server.open("c1", 48_000);
    sink.write_timed(clock.now_ns() + 300 * MS, &[0.0; 1024]);
    c.next_of(proto::WIRE_CHUNK).await;

    assert!(sink.shared().flush_and_wait(Duration::from_secs(1)));
    assert_eq!(sink.queued_frames(), 0, "flushed audio is not queued");
    c.next_of(proto::CODEC_HEADER).await;
}

#[tokio::test]
async fn test_open_sink_survives_a_reconnect() {
    let (server, addr, clock) = start().await;
    let mut sink = server.open("c1", 48_000);
    assert_eq!(
        server.probe("c1").name,
        "c1 (Snapcast, not connected)",
        "an open sink is known before its client connects"
    );

    let c = Client::handshake(addr, "c1").await;
    wait_for(|| sink.connected()).await;
    drop(c);
    wait_for(|| server.clients().is_empty()).await;
    assert!(!sink.connected());
    sink.write_timed(clock.now_ns() + 300 * MS, &[0.0; 256]);

    let mut c = Client::handshake(addr, "c1").await;
    wait_for(|| sink.connected()).await;
    let pts = (clock.now_ns() + 300 * MS) / 1000 * 1000;
    sink.write_timed(pts, &[0.5; 256]);
    let (_, payload) = c.next_of(proto::WIRE_CHUNK).await;
    let (ts, data) = proto::parse_wire_chunk(&payload).unwrap();
    assert_eq!(ts, pts - BUFFER_MS * MS);
    assert_eq!(data.len(), 512);
}

#[tokio::test]
async fn test_closed_client_is_forgotten_unless_open() {
    let (server, addr, _) = start().await;
    let c = Client::handshake(addr, "gone").await;
    wait_for(|| !server.clients().is_empty()).await;
    drop(c);
    wait_for(|| server.clients().is_empty()).await;
    assert_eq!(server.probe("gone").name, "gone (Snapcast, not connected)");
}

#[tokio::test]
async fn test_bad_peers_are_disconnected() {
    let (server, addr, _) = start().await;

    // Not a Hello.
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(&proto::message(proto::TIME, 0, &proto::time_payload(0)))
        .await
        .unwrap();
    let mut buf = [0u8; 1];
    let n = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf))
        .await
        .unwrap()
        .unwrap_or(0);
    assert_eq!(n, 0, "closed without a reply");

    // An oversized message.
    let mut s = TcpStream::connect(addr).await.unwrap();
    let base = Base {
        kind: proto::HELLO,
        size: proto::MAX_PAYLOAD + 1,
        ..Base::default()
    };
    s.write_all(&base.encode()).await.unwrap();
    let n = tokio::time::timeout(Duration::from_secs(2), s.read(&mut buf))
        .await
        .unwrap()
        .unwrap_or(0);
    assert_eq!(n, 0);
    assert!(server.clients().is_empty());
}

#[tokio::test]
async fn test_quiet_clients_are_dropped() {
    let (server, addr, _clock) = start().await;
    server.set_idle_timeout(Duration::from_millis(300));

    // Time requests keep a client connected...
    let mut busy = Client::handshake(addr, "busy").await;
    for i in 0..8 {
        let msg = proto::message(proto::TIME, i, &[0u8; 8]);
        busy.stream.write_all(&msg).await.unwrap();
        busy.next_of(proto::TIME).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    // ...and a client that says nothing after its hello is closed.
    let mut quiet = Client::handshake(addr, "quiet").await;
    let end = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if proto::read_message(&mut quiet.stream).await.is_err() {
                break;
            }
        }
    })
    .await;
    assert!(end.is_ok(), "the quiet client is closed");
}
