// SPDX-License-Identifier: Apache-2.0

//! The Sendspin player over real WebSockets on localhost: played to by our
//! own Sendspin server, and by a test server written from the
//! specification that also does what ours does not.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Mutex};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;

use audio_ninja::artwork::Artwork;
use audio_ninja::clock::{Clock, MonotonicClock, SkewedClock};
use audio_ninja::receiver::sendspin::Player;
use audio_ninja::receiver::synced::schedule::LEAD_NS;
use audio_ninja::receiver::synced::{Command, Event, Volume};
use audio_ninja::receiver::TrackInfo;
use audio_ninja::sink::sendspin::{proto, Identity, SendspinServer, PATH};
use audio_ninja::sink::SpeakerSink;

const MS: i64 = 1_000_000;

/// What one connection told whoever plays its audio.
struct Conn {
    events: mpsc::Receiver<Event>,
    commands: Option<mpsc::Sender<Command>>,
    end: JoinHandle<Result<(), String>>,
}

struct Rig {
    addr: SocketAddr,
    client_id: String,
    player: Arc<Player>,
    ours: Arc<MonotonicClock>,
    /// The servers' clock: far from the player's.
    theirs: Arc<dyn Clock>,
    conns: Mutex<mpsc::Receiver<Conn>>,
}

async fn rig() -> Rig {
    let ours = Arc::new(MonotonicClock::new());
    let theirs: Arc<dyn Clock> = Arc::new(SkewedClock {
        base: ours.clone(),
        offset_ns: 7_200_000 * MS,
        drift_ppm: -40.0,
    });
    let player = Arc::new(Player::new(
        ours.clone(),
        Identity::generate(),
        "Living room",
        None,
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, conns) = mpsc::channel(8);
    let p = player.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (events_tx, events) = mpsc::channel(4096);
            let (commands, mut orders) = mpsc::channel(8);
            let p = p.clone();
            let end = tokio::spawn(async move {
                let volume = Volume {
                    percent: 35,
                    muted: false,
                };
                p.serve(stream, volume, &events_tx, &mut orders).await
            });
            let conn = Conn {
                events,
                commands: Some(commands),
                end,
            };
            tx.send(conn).await.unwrap();
        }
    });
    Rig {
        addr,
        client_id: player.client_id(),
        player,
        ours,
        theirs,
        conns: Mutex::new(conns),
    }
}

impl Rig {
    async fn conn(&self) -> Conn {
        self.conns.lock().await.recv().await.unwrap()
    }

    fn server_us(&self) -> i64 {
        self.theirs.now_ns() / 1000
    }
}

impl Conn {
    async fn event(&mut self) -> Event {
        tokio::time::timeout(Duration::from_secs(5), self.events.recv())
            .await
            .expect("an event within 5 s")
            .expect("still connected")
    }

    async fn tell(&self, c: Command) {
        self.commands.as_ref().unwrap().send(c).await.unwrap();
    }

    /// The next `n` samples, as 16-bit integers.
    async fn samples(&mut self, n: usize) -> Vec<i16> {
        let mut got = Vec::new();
        while got.len() < n {
            match self.event().await {
                Event::Frames(f) => got.extend(f.iter().map(|x| (x * 32_768.0).round() as i16)),
                Event::Start { rate, channels } => assert_eq!((rate, channels), (48_000, 2)),
                e => panic!("{e:?}"),
            }
        }
        got
    }
}

fn noise(frames: usize) -> Vec<i16> {
    let mut x = 0x0bad_cafe_u32;
    (0..frames)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x >> 16) as i16 / 2
        })
        .collect()
}

// ===== Our own server =====

#[tokio::test]
async fn test_our_server_plays_to_our_player() {
    let rig = rig().await;
    let server = SendspinServer::new(rig.theirs.clone(), Identity::generate(), "Audio Ninja");
    let (s, addr) = (server.clone(), rig.addr);
    tokio::spawn(async move { s.connect_to(addr, PATH).await });
    let mut conn = rig.conn().await;
    assert_eq!(conn.event().await, Event::Server("Audio Ninja".into()));

    // Routing a speaker to it is what approves it.
    let mut sink = server.open(&rig.client_id, 48_000);
    tokio::time::sleep(Duration::from_millis(700)).await;
    let listed = server.players();
    assert_eq!(listed[0].name, "Living room (Sendspin)");
    assert!(sink.lead_ns() <= 450 * MS, "{}", sink.lead_ns());

    sink.shared().running.store(true, Ordering::Release);
    let sent = noise(48_000);
    let start = rig.theirs.now_ns() + 700 * MS;
    let due = rig.ours.now_ns() + 700 * MS - LEAD_NS;
    for (i, block) in sent.chunks(960).enumerate() {
        let block: Vec<f32> = block.iter().map(|v| f32::from(*v) / 32_768.0).collect();
        sink.write_timed(start + i as i64 * 20 * MS, &block);
    }
    assert!(matches!(conn.event().await, Event::Start { .. }));
    // 24-bit FLAC on the way, so nothing but the server's own scaling
    // (to 2²³ − 1) is between them.
    let mut got = Vec::new();
    // A busy computer can be late with some of it, not with all of it, and
    // nothing may come early.
    let mut off = Vec::new();
    while got.len() < 2 * sent.len() {
        let at = got.len() as i64 / 2 * 1_000_000_000 / 48_000;
        got.extend(conn.samples(1).await);
        off.push(rig.ours.now_ns() - due - at);
    }
    let best = *off.iter().min().unwrap();
    assert!((-3 * MS..30 * MS).contains(&best), "off by {best} ns");
    for (i, (pair, want)) in got.as_chunks::<2>().0.iter().zip(&sent).enumerate() {
        assert_eq!(pair, &[*want; 2], "frame {i}");
    }

    sink.shared().flush.store(true, Ordering::Release);
    assert_eq!(conn.event().await, Event::Stop);
    // Turned off: it says goodbye and leaves.
    conn.commands = None;
    assert_eq!(conn.end.await.unwrap(), Ok(()));
}

// ===== A test server =====

struct Server {
    ws: WebSocketStream<TcpStream>,
    noise: snow::TransportState,
    hash: Vec<u8>,
    key: snow::Keypair,
    client_key: [u8; 32],
    clock: Arc<dyn Clock>,
    hello: Value,
}

fn initiator(key: &snow::Keypair, client: &[u8; 32], prologue: &[u8]) -> snow::HandshakeState {
    snow::Builder::new("Noise_KKpsk2_25519_ChaChaPoly_SHA256".parse().unwrap())
        .local_private_key(&key.private)
        .unwrap()
        .remote_public_key(client)
        .unwrap()
        .prologue(prologue)
        .unwrap()
        .psk(2, &proto::SENTINEL_PSK)
        .unwrap()
        .build_initiator()
        .unwrap()
}

fn keypair() -> snow::Keypair {
    snow::Builder::new("Noise_KKpsk2_25519_ChaChaPoly_SHA256".parse().unwrap())
        .generate_keypair()
        .unwrap()
}

/// Noise message 1 of `hs`, naming the published key.
fn message_1(hs: &mut snow::HandshakeState) -> Value {
    let payload = json!({ "psk_id": proto::SENTINEL_PSK_ID, "psk_category": "sn" }).to_string();
    let mut buf = vec![0; 65_535];
    let n = hs.write_message(payload.as_bytes(), &mut buf).unwrap();
    json!({ "data": proto::b64url(&buf[..n]) })
}

fn message_2(hs: &mut snow::HandshakeState, v: &Value) {
    assert_eq!(v["type"], "noise/handshake");
    let data = proto::from_b64url(v["payload"]["data"].as_str().unwrap()).unwrap();
    let mut buf = vec![0; 65_535];
    let n = hs.read_message(&data, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"{}");
}

impl Server {
    /// Connect as the server with `key` and get to `client/hello`.
    async fn connect(rig: &Rig, key: snow::Keypair) -> Self {
        let tcp = TcpStream::connect(rig.addr).await.unwrap();
        let url = format!("ws://{}{PATH}", rig.addr);
        let (mut ws, _) = tokio_tungstenite::client_async(url, tcp).await.unwrap();
        let Message::Text(init) = ws.next().await.unwrap().unwrap() else {
            panic!("expected client/init");
        };
        let v: Value = serde_json::from_str(&init).unwrap();
        assert_eq!(v["type"], "client/init");
        assert_eq!(v["payload"]["client_id"], rig.client_id);
        let client_key = proto::key_from_b64url(&rig.client_id).unwrap();
        let server_init = proto::envelope(
            "server/init",
            json!({ "server_id": proto::b64url(&key.public), "version": 1 }),
        );
        let mut prologue = init.as_bytes().to_vec();
        prologue.extend_from_slice(server_init.as_bytes());
        ws.send(Message::text(server_init)).await.unwrap();
        let mut hs = initiator(&key, &client_key, &prologue);
        let first = proto::envelope("noise/handshake", message_1(&mut hs));
        ws.send(Message::text(first)).await.unwrap();
        let Message::Text(second) = ws.next().await.unwrap().unwrap() else {
            panic!("expected noise message 2");
        };
        message_2(&mut hs, &serde_json::from_str(&second).unwrap());
        let hash = hs.get_handshake_hash().to_vec();
        let mut me = Self {
            ws,
            noise: hs.into_transport_mode().unwrap(),
            hash,
            key,
            client_key,
            clock: rig.theirs.clone(),
            hello: Value::Null,
        };
        me.send("server/hello", json!({ "name": "Music\u{7} server" }))
            .await;
        me.hello = me.expect("client/hello").await;
        me
    }

    /// Connected, active and with the player's first state.
    async fn playing(rig: &Rig, key: snow::Keypair) -> (Self, Value) {
        let mut s = Self::connect(rig, key).await;
        s.activate(true).await;
        let state = s.expect("client/state").await;
        (s, state)
    }

    async fn activate(&mut self, playback: bool) {
        let p = if playback {
            json!({ "activities": ["playback"], "active_roles": ["player@v1", "metadata@v1", "artwork@v1"] })
        } else {
            json!({ "activities": [], "active_roles": [] })
        };
        self.send("server/activate", p).await;
    }

    async fn send(&mut self, kind: &str, payload: Value) {
        let mut plain = vec![0u8];
        plain.extend_from_slice(proto::envelope(kind, payload).as_bytes());
        self.send_plain(&plain).await;
    }

    async fn send_plain(&mut self, plain: &[u8]) {
        let mut buf = vec![0u8; plain.len() + 16];
        let n = self.noise.write_message(plain, &mut buf).unwrap();
        self.ws
            .send(Message::binary(buf[..n].to_vec()))
            .await
            .unwrap();
    }

    /// The next message that is not about the time; those are answered.
    /// `None` once the player has closed the connection.
    async fn next(&mut self) -> Option<Value> {
        loop {
            let m = tokio::time::timeout(Duration::from_secs(5), self.ws.next())
                .await
                .expect("a message within 5 s");
            let received = self.clock.now_ns() / 1000;
            let b = match m {
                Some(Ok(Message::Binary(b))) => b,
                Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                Some(Ok(_)) => continue,
            };
            let mut plain = vec![0u8; b.len()];
            let n = self.noise.read_message(&b, &mut plain).unwrap();
            assert_eq!(plain[0], 0, "a player only sends JSON");
            let v: Value = serde_json::from_slice(&plain[1..n]).unwrap();
            if v["type"] != "client/time" {
                return Some(v);
            }
            let p = json!({
                "client_transmitted": v["payload"]["client_transmitted"],
                "server_received": received,
                "server_transmitted": self.clock.now_ns() / 1000,
            });
            self.send("server/time", p).await;
        }
    }

    async fn expect(&mut self, kind: &str) -> Value {
        let v = self.next().await.expect("still connected");
        assert_eq!(v["type"], kind, "{v}");
        v["payload"].clone()
    }

    /// Answer time messages for a while; nothing else may come.
    async fn idle(&mut self, ms: u64) {
        let r = tokio::time::timeout(Duration::from_millis(ms), self.next()).await;
        assert!(r.is_err(), "unexpected {r:?}");
    }

    async fn start_pcm(&mut self) {
        let player = json!({
            "codec": "pcm", "sample_rate": 48000, "channels": 2, "bit_depth": 16,
        });
        let p = json!({ "server_transmitted": 0, "player": player });
        self.send("stream/start", p).await;
    }

    /// 20 ms chunks of stereo frames that hold their own number, heard from
    /// `at` (µs) on.
    async fn send_numbers(&mut self, at: i64, first: i16, chunks: i16) {
        for i in 0..chunks {
            let mut data = Vec::new();
            for f in 0..960 {
                let v = (first + i * 960 + f).to_le_bytes();
                data.extend([v, v].concat());
            }
            let at = at + i64::from(i) * 20_000;
            self.send_plain(&proto::audio_chunk(at, 0, &data)).await;
        }
    }
}

fn numbers(range: std::ops::Range<i16>) -> Vec<i16> {
    range.flat_map(|v| [v, v]).collect()
}

#[tokio::test]
async fn test_says_what_it_is() {
    let rig = rig().await;
    let (s, state) = Server::playing(&rig, keypair()).await;
    let hello = &s.hello;
    assert_eq!(hello["name"], "Living room");
    assert_eq!(
        hello["supported_roles"],
        json!(["player@v1", "metadata@v1", "artwork@v1"])
    );
    assert_eq!(hello["unpaired_access"]["enabled"], true);
    assert_eq!(
        hello["player@v1_support"]["supported_formats"][0],
        json!({ "codec": "flac", "channels": 2, "sample_rate": 48000, "bit_depth": 24 })
    );
    assert_eq!(state["available"], true);
    assert_eq!(state["player"]["volume"], 35);
    assert_eq!(state["player"]["muted"], false);
    assert_eq!(state["artwork"]["channels"][0]["source"], "album");
    assert!(state["player"]["min_buffer_ms"].as_i64().unwrap() >= LEAD_NS / MS);
}

#[tokio::test]
async fn test_seek_clears_and_end_stops() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    assert_eq!(conn.event().await, Event::Server("Music server".into()));
    s.start_pcm().await;
    let at = rig.server_us() + 500_000;
    s.send_numbers(at, 1, 5).await;
    assert_eq!(conn.samples(9600).await, numbers(1..4801));

    // Something else from the third chunk on: one that is not due yet.
    let at = rig.server_us() + 1_000_000;
    s.send_numbers(at, 1, 5).await;
    let p = json!({ "server_transmitted": 0, "from_timestamp": at + 40_000, "roles": ["player"] });
    s.send("stream/clear", p).await;
    s.send_numbers(at + 40_000, 10_000, 1).await;
    let mut got = conn_after_stop(&mut conn, 5760).await;
    assert_eq!(got.split_off(3840), numbers(10_000..10_960));
    assert_eq!(got, numbers(1..1921));

    // A seek drops everything.
    s.send_numbers(rig.server_us() + 1_000_000, 1, 5).await;
    s.send("stream/clear", json!({ "server_transmitted": 0 }))
        .await;
    s.send_numbers(rig.server_us() + 600_000, 20_000, 1).await;
    assert_eq!(
        conn_after_stop(&mut conn, 1920).await,
        numbers(20_000..20_960)
    );
    s.send("stream/end", json!({ "roles": ["player"] })).await;
    assert_eq!(conn.event().await, Event::Stop);
}

/// `n` samples that come after the last audio has stopped.
async fn conn_after_stop(conn: &mut Conn, n: usize) -> Vec<i16> {
    assert_eq!(conn.event().await, Event::Stop);
    conn.samples(n).await
}

#[tokio::test]
async fn test_volume_goes_both_ways() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    for (command, percent, muted) in [
        (json!({ "command": "volume", "volume": 60 }), 60, false),
        (json!({ "command": "mute", "mute": true }), 60, true),
        (json!({ "command": "volume", "volume": 50 }), 50, true),
    ] {
        s.send("server/command", json!({ "player": command })).await;
        assert_eq!(conn.event().await, Event::Volume(Volume { percent, muted }));
        let state = s.expect("client/state").await;
        assert_eq!(state["player"]["volume"], percent);
        assert_eq!(state["player"]["muted"], muted);
    }
    conn.tell(Command::Volume(Volume {
        percent: 20,
        muted: false,
    }))
    .await;
    let state = s.expect("client/state").await;
    assert_eq!(state["player"]["volume"], 20);
    assert_eq!(state["player"]["muted"], false);

    // Something else is played here now.
    conn.tell(Command::Leave).await;
    assert_eq!(s.expect("client/leave").await, json!({}));
}

#[tokio::test]
async fn test_track_changes_when_it_is_heard() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    let track = |title: &str| {
        Event::Track(TrackInfo {
            title: Some(title.into()),
            artist: Some("Somebody".into()),
            album: None,
            duration_ms: Some(180_000),
        })
    };
    let state = |at: i64, title: &str| {
        json!({ "metadata": {
            "timestamp": at, "title": title, "artist": "Somebody",
            "progress": { "track_progress": 0, "track_duration": 180_000, "playback_speed": 1000 },
        }})
    };
    let now = rig.server_us();
    s.send("server/state", state(now, "One")).await;
    assert_eq!(conn.event().await, track("One"));
    s.send("server/state", state(now + 400_000, "Two")).await;
    assert_eq!(conn.event().await, track("Two"));
    let off = rig.server_us() - (now + 400_000);
    assert!((-2_000..60_000).contains(&off), "off by {off} µs");
}

#[tokio::test]
async fn test_a_cover_comes_with_the_track_and_goes() {
    let png = include_bytes!("fixtures/cover.png");
    let rig = rig().await;
    let (mut s, state) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    let start = json!({ "server_transmitted": 0, "artwork": state["artwork"] });
    s.send("stream/start", start).await;
    let announce = |at: i64, size: u32| {
        let at = at.to_be_bytes();
        [&[8, 2][..], &at, &size.to_be_bytes()].concat()
    };
    let now = rig.server_us();
    s.send_plain(&announce(now + 300_000, png.len() as u32))
        .await;
    for part in png.chunks(40) {
        s.send_plain(&[&[8, 0], part].concat()).await;
    }
    let cover = Artwork::new(png);
    assert!(cover.is_some());
    assert_eq!(conn.event().await, Event::Artwork(cover));
    let off = rig.server_us() - (now + 300_000);
    assert!((-2_000..60_000).contains(&off), "off by {off} µs");
    let end = json!({ "server_transmitted": 0, "roles": ["artwork"] });
    s.send("stream/end", end).await;
    assert_eq!(conn.event().await, Event::Artwork(None));

    // What the specification calls malformed ends the connection.
    s.send_plain(&[8, 3]).await;
    assert!(conn.end.await.unwrap().is_err());
}

#[tokio::test]
async fn test_new_keys_in_the_middle() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    s.start_pcm().await;
    let at = rig.server_us() + 1_200_000;
    s.send_numbers(at, 1, 2).await;

    let mut hs = initiator(&s.key, &s.client_key, &s.hash);
    let first = message_1(&mut hs);
    s.send("noise/handshake", first).await;
    let second = s.next().await.unwrap();
    message_2(&mut hs, &second);
    s.noise = hs.into_transport_mode().unwrap();
    s.activate(true).await;
    // The stream and what it had sent are still there.
    s.send_numbers(at + 40_000, 1921, 1).await;
    let serve = async {
        s.idle(1500).await;
    };
    let (got, ()) = tokio::join!(conn.samples(5760), serve);
    assert_eq!(got, numbers(1..2881));
}

#[tokio::test]
async fn test_pairing_is_refused_and_playing_goes_on() {
    let rig = rig().await;
    let mut s = Server::connect(&rig, keypair()).await;
    for i in 1..=2 {
        let p = json!({
            "activities": ["pairing"], "active_roles": [],
            "pairing": { "method": "dynamic_pairing_code", "format": "digits" },
        });
        s.send("server/activate", p).await;
        assert_eq!(
            s.expect("pair/abort").await,
            json!({ "pairing_index": i, "reason": "method_not_supported" })
        );
    }
    s.activate(true).await;
    s.expect("client/state").await;
}

#[tokio::test]
async fn test_one_server_at_a_time() {
    let rig = rig().await;
    let (mut a, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    // One that does not play loses to one that does.
    let mut idle = Server::connect(&rig, keypair()).await;
    idle.activate(false).await;
    let p = idle.expect("client/goodbye").await;
    assert_eq!(p["reason"], "concurrent_attempt");
    assert!(idle.next().await.is_none(), "closed");

    // One that wants to play takes over.
    let key = keypair();
    let id = proto::b64url(&key.public);
    let mut b = Server::connect(&rig, key).await;
    b.activate(true).await;
    assert_eq!(a.expect("client/goodbye").await["reason"], "another_server");
    b.expect("client/state").await;
    assert_eq!(rig.player.last_server(), Some(id));
}

#[tokio::test]
async fn test_what_breaks_the_rules_ends_the_connection() {
    for bad in ["format", "volume", "group", "short chunk", "text"] {
        let rig = rig().await;
        let (mut s, _) = Server::playing(&rig, keypair()).await;
        let conn = rig.conn().await;
        match bad {
            "format" => {
                let player = json!({
                    "codec": "pcm", "sample_rate": 44100, "channels": 2, "bit_depth": 16,
                });
                let p = json!({ "server_transmitted": 0, "player": player });
                s.send("stream/start", p).await;
            }
            "volume" => {
                let p = json!({ "player": { "command": "volume", "volume": 101 } });
                s.send("server/command", p).await;
            }
            "group" => s.send("group/update", json!({ "group_id": "x" })).await,
            "short chunk" => s.send_plain(&[4, 0, 0]).await,
            _ => s.ws.send(Message::text("{}")).await.unwrap(),
        }
        while s.next().await.is_some() {}
        assert!(conn.end.await.unwrap().is_err(), "{bad}");
    }
}

#[tokio::test]
async fn test_a_role_it_does_not_have_and_messages_it_does_not_know() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    s.send("server/future", json!({ "x": 1 })).await;
    s.send_plain(&[200, 1, 2, 3]).await;
    s.idle(200).await;
    let p = json!({ "activities": ["playback"], "active_roles": ["source@v1"] });
    s.send("server/activate", p).await;
    assert_eq!(s.expect("client/goodbye").await["reason"], "unauthorized");
}

#[tokio::test]
async fn test_browsers_and_other_paths_are_refused() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let rig = rig().await;
    for (path, extra, code) in [
        ("/other", "", "404"),
        (PATH, "Origin: http://example.com\r\n", "403"),
    ] {
        let mut tcp = TcpStream::connect(rig.addr).await.unwrap();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n{extra}\r\n"
        );
        tcp.write_all(request.as_bytes()).await.unwrap();
        let mut answer = vec![0; 256];
        let n = tcp.read(&mut answer).await.unwrap();
        let head = String::from_utf8_lossy(&answer[..n]).into_owned();
        assert!(head.starts_with(&format!("HTTP/1.1 {code}")), "{head}");
    }
}
