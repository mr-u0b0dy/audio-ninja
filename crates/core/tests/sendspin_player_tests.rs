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
use audio_ninja::receiver::sendspin::pairing::Status;
use audio_ninja::receiver::sendspin::Player;
use audio_ninja::receiver::synced::schedule::LEAD_NS;
use audio_ninja::receiver::synced::{Command, Event, Volume};
use audio_ninja::receiver::TrackInfo;
use audio_ninja::sink::sendspin::cpace::{Keys, Role};
use audio_ninja::sink::sendspin::pairing::{self, Sealed};
use audio_ninja::sink::sendspin::pairs::Progress;
use audio_ninja::sink::sendspin::trust::TrustStore;
use audio_ninja::sink::sendspin::{proto, Identity, PlayerInfo, SendspinServer, PATH};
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
    rig_with(Arc::default()).await
}

/// With a player that keeps its pairings in `trust`.
async fn rig_with(trust: Arc<TrustStore>) -> Rig {
    let ours = Arc::new(MonotonicClock::new());
    let theirs: Arc<dyn Clock> = Arc::new(SkewedClock {
        base: ours.clone(),
        offset_ns: 7_200_000 * MS,
        drift_ppm: -40.0,
    });
    let player = Player::new(ours.clone(), Identity::generate(), "Living room", None);
    let player = Arc::new(player.with_trust(trust));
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
    /// The key it asked for was not the player's.
    fell_back: bool,
    /// It answers what the player asks of the time.
    answers: bool,
}

const PUBLISHED: (&str, [u8; 32]) = ("sn", proto::SENTINEL_PSK);

fn initiator(
    key: &snow::Keypair,
    client: &[u8; 32],
    prologue: &[u8],
    psk: &[u8; 32],
) -> snow::HandshakeState {
    snow::Builder::new("Noise_KKpsk2_25519_ChaChaPoly_SHA256".parse().unwrap())
        .local_private_key(&key.private)
        .unwrap()
        .remote_public_key(client)
        .unwrap()
        .prologue(prologue)
        .unwrap()
        .psk(2, psk)
        .unwrap()
        .build_initiator()
        .unwrap()
}

fn keypair() -> snow::Keypair {
    snow::Builder::new("Noise_KKpsk2_25519_ChaChaPoly_SHA256".parse().unwrap())
        .generate_keypair()
        .unwrap()
}

/// Noise message 1 of `hs`, naming its key.
fn message_1(hs: &mut snow::HandshakeState, (category, psk): (&str, [u8; 32])) -> Value {
    let payload = json!({ "psk_id": proto::psk_id(&psk), "psk_category": category }).to_string();
    let mut buf = vec![0; 65_535];
    let n = hs.write_message(payload.as_bytes(), &mut buf).unwrap();
    json!({ "data": proto::b64url(&buf[..n]) })
}

/// Whether the player's answer has the key that was named.
fn message_2(hs: &mut snow::HandshakeState, v: &Value) -> bool {
    assert_eq!(v["type"], "noise/handshake");
    let data = proto::from_b64url(v["payload"]["data"].as_str().unwrap()).unwrap();
    let mut buf = vec![0; 65_535];
    match hs.read_message(&data, &mut buf) {
        Ok(n) => {
            assert_eq!(&buf[..n], b"{}");
            true
        }
        Err(_) => false,
    }
}

impl Server {
    /// Connect as the server with `key` and get to `client/hello`.
    async fn connect(rig: &Rig, key: snow::Keypair) -> Self {
        Self::connect_with(rig, key, PUBLISHED).await
    }

    /// The same, with this key for the session.
    async fn connect_with(rig: &Rig, key: snow::Keypair, psk: (&str, [u8; 32])) -> Self {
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
        let mut hs = initiator(&key, &client_key, &prologue, &psk.1);
        let first = proto::envelope("noise/handshake", message_1(&mut hs, psk));
        ws.send(Message::text(first)).await.unwrap();
        let Message::Text(second) = ws.next().await.unwrap().unwrap() else {
            panic!("expected noise message 2");
        };
        let second = serde_json::from_str(&second).unwrap();
        let fell_back = !message_2(&mut hs, &second);
        if fell_back {
            hs.set_psk(2, &proto::SENTINEL_PSK).unwrap();
            assert!(message_2(&mut hs, &second));
        }
        let hash = hs.get_handshake_hash().to_vec();
        let mut me = Self {
            ws,
            noise: hs.into_transport_mode().unwrap(),
            hash,
            key,
            client_key,
            clock: rig.theirs.clone(),
            hello: Value::Null,
            fell_back,
            answers: true,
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

    /// Change the session's key.
    async fn rekey(&mut self, psk: (&str, [u8; 32])) {
        let mut hs = initiator(&self.key, &self.client_key, &self.hash, &psk.1);
        let first = message_1(&mut hs, psk);
        self.send("noise/handshake", first).await;
        self.answers = false;
        let second = self.next().await.unwrap();
        self.answers = true;
        assert!(message_2(&mut hs, &second));
        self.hash = hs.get_handshake_hash().to_vec();
        self.noise = hs.into_transport_mode().unwrap();
    }

    async fn activate_pairing(&mut self, pairing: Value) {
        let p = json!({ "activities": ["pairing"], "active_roles": [], "pairing": pairing });
        self.send("server/activate", p).await;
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
            if !self.answers {
                continue;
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

    s.rekey(PUBLISHED).await;
    s.activate(true).await;
    // The stream and what it had sent are still there.
    s.send_numbers(at + 40_000, 1921, 1).await;
    let serve = async {
        s.idle(1500).await;
    };
    let (got, ()) = tokio::join!(conn.samples(5760), serve);
    assert_eq!(got, numbers(1..2881));
}

// ===== Pairing =====

fn digits() -> Value {
    json!({ "method": "dynamic_pairing_code", "format": "digits" })
}

fn field32(p: &Value, name: &str) -> [u8; 32] {
    proto::key_from_b64url(p[name].as_str().unwrap()).unwrap()
}

fn bytes(p: &Value, name: &str) -> Vec<u8> {
    proto::from_b64url(p[name].as_str().unwrap()).unwrap()
}

impl Rig {
    /// The code the player shows, once it does.
    async fn code(&self) -> String {
        for _ in 0..500 {
            if let Some(code) = self.player.pairing().code {
                return code;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("no code within 5 s")
    }
}

impl Server {
    /// A round with this code: the player's answer to the server's tag.
    async fn round(&mut self, code: &str, index: u32, round: u32) -> (Value, Vec<u8>, Keys) {
        let sid = pairing::session_id(&self.hash, index, round);
        let ours = pairing::exchange(Role::Initiator, code, &sid);
        let p = json!({ "pake_msg_1": proto::b64url(ours.share()) });
        self.send("server/pair-auth", p).await;
        let theirs = field32(&self.expect("client/pair-auth").await, "pake_msg_2");
        let keys = ours.finish(&theirs).unwrap();
        let p = json!({ "server_kc": proto::b64url(&keys.tag()) });
        self.send("server/pair-confirm", p).await;
        (self.next().await.unwrap(), sid, keys)
    }
}

#[tokio::test]
async fn test_pairs_with_the_code_it_shows() {
    let rig = rig().await;
    let mut s = Server::connect(&rig, keypair()).await;
    let methods = &s.hello["supported_pair_methods"];
    assert_eq!(methods["pairing_psk"], json!({}));
    assert_eq!(
        methods["dynamic_pairing_code"]["formats"],
        json!(["digits"])
    );
    s.activate_pairing(digits()).await;
    let p = s.expect("client/pair-pending").await;
    assert_eq!(p["pairing_index"], 1);
    assert!(p["message"].as_str().unwrap().len() <= 200);
    // Nothing happens until its user wants it to.
    s.idle(200).await;
    let waits = rig.player.pairing();
    assert_eq!((waits.open, waits.code), (false, None));
    assert_eq!(waits.waiting.as_deref(), Some("Music server"));

    rig.player.open_pairing();
    let init = s.expect("client/pair-init").await;
    assert_eq!(init["pairing_index"], 1);
    let nonce_a = [7u8; 32];
    let p = json!({ "nonce_A": proto::b64url(&nonce_a) });
    s.send("server/pair-init", p).await;
    let code = rig.code().await;

    // A wrong one first: the same code is good for another try.
    let wrong = if code == "000000" { "000001" } else { "000000" };
    let (answer, ..) = s.round(wrong, 1, 1).await;
    assert_eq!(answer["type"], "client/pair-retry");
    s.send("server/pair-init", json!({})).await;
    s.idle(100).await;
    assert_eq!(rig.code().await, code);
    assert_eq!(rig.player.pairing().wrong_codes, 1);

    let (answer, sid, keys) = s.round(&code, 1, 2).await;
    assert_eq!(answer["type"], "client/pair-confirm");
    let p = &answer["payload"];
    assert!(keys.verify(&bytes(p, "client_kc").try_into().unwrap()));
    let suite = proto::SUITES[0];
    let open = |what, sealed: &[u8]| pairing::open(suite, what, &sid, &keys.isk, sealed).unwrap();
    let nonce_b = open(Sealed::Nonce, &bytes(p, "wrapped_nonce_B"));
    assert_eq!(pairing::commit(&nonce_b), field32(&init, "commit_B"));
    assert_eq!(pairing::dynamic_code(&s.hash, &nonce_a, &nonce_b), code);
    let p = s.expect("client/pair-finalize").await;
    let psk = open(Sealed::Psk, &bytes(&p, "wrapped_psk"));
    assert!(p["long_term_psk"].is_null());

    s.send("server/pair-finalize", json!({})).await;
    s.rekey(("lt", psk)).await;
    s.activate(true).await;
    s.expect("client/state").await;
    let done = rig.player.pairing();
    assert_eq!((done.open, done.code), (false, None));
    assert_eq!(done.paired.as_deref(), Some("Music server"));

    // It is recognised when it comes back, and only it.
    let key = snow::Keypair {
        private: s.key.private.clone(),
        public: s.key.public.clone(),
    };
    assert!(rig.player.is_connected(&proto::b64url(&key.public)));
    drop(s);
    let back = Server::connect_with(&rig, key, ("lt", psk)).await;
    assert!(!back.fell_back);
}

#[tokio::test]
async fn test_pairs_with_its_token_and_then_only_paired_servers_play() {
    let trust = Arc::new(TrustStore::default());
    let rig = rig_with(trust.clone()).await;
    let token = pairing::token(
        &proto::key_from_b64url(&rig.client_id).unwrap(),
        &trust.pairing_psk().unwrap(),
    );
    let (_, psk) = pairing::parse_token(&token).unwrap();
    let mut s = Server::connect(&rig, keypair()).await;
    // Its method goes with its key only.
    let by_token = json!({ "method": "pairing_psk" });
    s.activate_pairing(by_token.clone()).await;
    assert_eq!(
        s.expect("pair/abort").await,
        json!({ "pairing_index": 1, "reason": "method_not_supported" })
    );
    s.rekey(("pr", psk)).await;
    s.activate_pairing(by_token).await;
    let p = s.expect("client/pair-init").await;
    assert_eq!(p, json!({ "pairing_index": 1 }));
    let lt = field32(&s.expect("client/pair-finalize").await, "long_term_psk");
    s.send("server/pair-finalize", json!({})).await;
    s.rekey(("lt", lt)).await;
    s.activate(true).await;
    s.expect("client/state").await;
    let mine = proto::b64url(&s.key.public);
    assert_eq!(trust.get(&mine).unwrap().name, "Music server");

    // Others are turned away now, unless they pair.
    rig.player.set_unpaired_access(false);
    s.idle(100).await;
    let mut other = Server::connect(&rig, keypair()).await;
    assert_eq!(other.hello["unpaired_access"]["enabled"], false);
    other.activate(true).await;
    let p = other.expect("client/goodbye").await;
    assert_eq!(p["reason"], "pairing_required");
    // Another server's key is not its own.
    let ended = handshake_ends(rig.addr, &rig.client_id, ("lt", lt)).await;
    assert!(ended, "closed without an answer");

    // The server gives the pairing up.
    s.send("server/unpair", json!({})).await;
    assert_eq!(s.expect("client/goodbye").await["reason"], "unpaired");
    assert!(trust.get(&mine).is_none());
    // A server that did not notice finds out.
    let key = keypair();
    let s = Server::connect_with(&rig, key, ("lt", lt)).await;
    assert!(s.fell_back);
}

/// Whether the player closes the connection of a stranger that names `psk`.
async fn handshake_ends(addr: SocketAddr, client_id: &str, psk: (&str, [u8; 32])) -> bool {
    let key = keypair();
    let tcp = TcpStream::connect(addr).await.unwrap();
    let url = format!("ws://{addr}{PATH}");
    let (mut ws, _) = tokio_tungstenite::client_async(url, tcp).await.unwrap();
    let Message::Text(init) = ws.next().await.unwrap().unwrap() else {
        panic!("expected client/init");
    };
    let server_init = proto::envelope(
        "server/init",
        json!({ "server_id": proto::b64url(&key.public), "version": 1 }),
    );
    let prologue = [init.as_bytes(), server_init.as_bytes()].concat();
    ws.send(Message::text(server_init)).await.unwrap();
    let client_key = proto::key_from_b64url(client_id).unwrap();
    let mut hs = initiator(&key, &client_key, &prologue, &psk.1);
    let first = proto::envelope("noise/handshake", message_1(&mut hs, psk));
    ws.send(Message::text(first)).await.unwrap();
    !matches!(ws.next().await, Some(Ok(Message::Text(_))))
}

#[tokio::test]
async fn test_unpaired_access_is_turned_off_while_one_plays() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    rig.player.set_unpaired_access(false);
    let p = s.expect("client/goodbye").await;
    assert_eq!(p["reason"], "pairing_required");
    // Idle, a server may stay, and pair.
    let mut s = Server::connect(&rig, keypair()).await;
    s.activate(false).await;
    s.idle(100).await;
    s.activate_pairing(digits()).await;
    s.expect("client/pair-pending").await;
    rig.player.set_unpaired_access(true);
    assert_eq!(s.expect("client/goodbye").await["reason"], "restart");
}

#[tokio::test]
async fn test_what_is_not_offered_is_refused_and_playing_goes_on() {
    let rig = rig().await;
    let mut s = Server::connect(&rig, keypair()).await;
    for (i, pairing) in [
        json!({ "method": "static_pairing_code" }),
        json!({ "method": "dynamic_pairing_code", "format": "qr_code" }),
        json!({ "method": "telepathy" }),
    ]
    .into_iter()
    .enumerate()
    {
        s.activate_pairing(pairing).await;
        assert_eq!(
            s.expect("pair/abort").await,
            json!({ "pairing_index": i + 1, "reason": "method_not_supported" })
        );
    }
    s.activate(true).await;
    s.expect("client/state").await;
}

#[tokio::test]
async fn test_a_cancelled_attempt_and_what_comes_too_late() {
    let rig = rig().await;
    let mut s = Server::connect(&rig, keypair()).await;
    rig.player.open_pairing();
    s.activate_pairing(digits()).await;
    s.expect("client/pair-init").await;
    let nonce = json!({ "nonce_A": proto::b64url(&[1; 32]) });
    s.send("server/pair-init", nonce.clone()).await;
    rig.code().await;
    rig.player.cancel_pairing();
    assert_eq!(
        s.expect("pair/abort").await,
        json!({ "pairing_index": 1, "reason": "user_cancelled" })
    );
    assert_eq!(rig.player.pairing(), Status::default());
    // The server had not seen that yet.
    s.send("server/pair-auth", json!({ "pake_msg_1": "x" }))
        .await;
    s.idle(100).await;

    // The server calls the next one off.
    rig.player.open_pairing();
    s.activate_pairing(digits()).await;
    assert_eq!(s.expect("client/pair-init").await["pairing_index"], 2);
    s.send("server/pair-init", nonce.clone()).await;
    rig.code().await;
    s.activate(true).await;
    s.expect("client/state").await;
    assert_eq!(rig.player.pairing().code, None);
    // Out of turn, it is an error.
    s.send("server/pair-init", nonce).await;
    assert!(s.next().await.is_none());
}

#[tokio::test]
async fn test_too_many_wrong_codes_close_the_window() {
    let rig = rig().await;
    let mut s = Server::connect(&rig, keypair()).await;
    rig.player.open_pairing();
    s.activate_pairing(digits()).await;
    s.expect("client/pair-init").await;
    let nonce = json!({ "nonce_A": proto::b64url(&[1; 32]) });
    s.send("server/pair-init", nonce).await;
    let code = rig.code().await;
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for round in 1..20 {
        assert_eq!(
            s.round(wrong, 1, round).await.0["type"],
            "client/pair-retry"
        );
        s.send("server/pair-init", json!({})).await;
    }
    let (last, ..) = s.round(wrong, 1, 20).await;
    assert_eq!(last["payload"]["reason"], "pairing_code_mismatch");
    // Its user has to ask for more.
    s.activate_pairing(digits()).await;
    s.expect("client/pair-pending").await;
    rig.player.open_pairing();
    s.expect("client/pair-init").await;
}

#[tokio::test]
async fn test_a_server_is_not_heard_or_seen_while_the_player_pairs() {
    let rig = rig().await;
    let (mut s, _) = Server::playing(&rig, keypair()).await;
    let mut conn = rig.conn().await;
    conn.event().await;
    s.start_pcm().await;
    rig.player.open_pairing();
    let state = json!({ "metadata": { "timestamp": 0, "title": "Your code is 123456" } });
    s.send("server/state", state).await;
    s.send_numbers(rig.server_us() + 600_000, 1, 2).await;
    assert_eq!(conn.samples(3840).await, vec![0; 3840]);
    rig.player.cancel_pairing();
    match conn.event().await {
        Event::Track(t) => assert_eq!(t.title.as_deref(), Some("Your code is 123456")),
        e => panic!("{e:?}"),
    }
}

/// Our own server and our own player, through the functions the daemon
/// uses.
#[tokio::test]
async fn test_our_server_pairs_our_player() {
    let (theirs, ours) = (Arc::new(TrustStore::default()), Arc::default());
    let rig = rig_with(theirs.clone()).await;
    rig.player.set_unpaired_access(false);
    let server = SendspinServer::with_trust(
        rig.theirs.clone(),
        Identity::generate(),
        "Audio Ninja",
        Arc::clone(&ours),
    );
    let connect = || {
        let (s, addr) = (server.clone(), rig.addr);
        tokio::spawn(async move { s.connect_to(addr, PATH).await })
    };
    let link = connect();
    let id = rig.client_id.clone();
    let until = |what: &'static str, f: fn(&PlayerInfo) -> bool| {
        let server = server.clone();
        async move {
            for _ in 0..500 {
                if let Some(p) = server.player_infos().into_iter().find(|p| f(p)) {
                    return p;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("never {what}: {:?}", server.player_infos());
        }
    };
    let p = until("connected", |p| p.connected).await;
    assert!(!p.paired && !p.unpaired_access && p.methods.token && p.methods.dynamic_code);
    assert!(server.players()[0].name.contains("needs pairing"));
    let _sink = server.open(&id, 48_000);

    // With the code, at the second try.
    server.start_pairing(&id, None).unwrap();
    let p = until("waiting", |p| {
        matches!(&p.pairing, Some(Progress::Waiting { message: Some(_) }))
    })
    .await;
    assert!(
        matches!(p.pairing, Some(Progress::Waiting { message: Some(m) }) if m.contains("Pair"))
    );
    assert!(server.enter_code(&id, "123456").is_err(), "not asked for");
    rig.player.open_pairing();
    let asks = |p: &PlayerInfo| {
        matches!(
            p.pairing,
            Some(Progress::EnterCode {
                digits: 6,
                dynamic: true,
                ..
            })
        )
    };
    until("asked for a code", asks).await;
    let code = rig.code().await;
    assert!(server.enter_code(&id, "12").is_err());
    let wrong = if code == "000000" { "000001" } else { "000000" };
    server.enter_code(&id, wrong).unwrap();
    until("asked again", |p| {
        matches!(p.pairing, Some(Progress::EnterCode { wrong_codes: 1, .. }))
    })
    .await;
    let spaced = format!("{} {}", &code[..3], &code[3..]);
    server.enter_code(&id, &spaced).unwrap();
    let p = until("paired", |p| p.paired).await;
    assert_eq!(p.pairing, None);
    for _ in 0..200 {
        if rig.player.last_server().is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        rig.player.last_server(),
        Some(server.server_id()),
        "it plays"
    );
    assert_eq!(theirs.records()[0].psk, ours.records()[0].psk);

    // Paired again with the token, from a paired session.
    let old = ours.records()[0].psk;
    let key = proto::key_from_b64url(&id).unwrap();
    let token = pairing::token(&key, &theirs.pairing_psk().unwrap());
    server.start_pairing(&id, Some(&token)).unwrap();
    for _ in 0..500 {
        if theirs.records()[0].psk != old && rig.player.is_connected(&server.server_id()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_ne!(theirs.records()[0].psk, old);
    assert!(server.start_pairing(&id, Some("SP:0AAAA")).is_err());
    let other = pairing::token(&[9; 32], &[8; 32]);
    assert!(server.start_pairing(&id, Some(&other)).is_err());

    // The player forgets it: the server says so, and does not play.
    theirs.remove(&server.server_id()).unwrap();
    let reason = link.await.unwrap().unwrap();
    assert_eq!(reason.as_deref(), Some("restart"));
    let link = connect();
    let p = until("back", |p| p.connected).await;
    assert!(p.forgot && p.paired);
    assert!(server.players()[0].name.contains("needs pairing again"));

    // Given up here too, and a wrong token ends it.
    assert!(server.unpair(&id).unwrap());
    assert!(!server.unpair(&id).unwrap());
    let wrong = pairing::token(&key, &[8; 32]);
    server.start_pairing(&id, Some(&wrong)).unwrap();
    until("refused", |p| {
        matches!(p.pairing, Some(Progress::Failed(_)))
    })
    .await;
    assert_eq!(link.await.unwrap().unwrap(), None);
}

#[tokio::test]
async fn test_our_server_unpairs_and_cancels() {
    let rig = rig().await;
    let server = SendspinServer::new(rig.theirs.clone(), Identity::generate(), "Audio Ninja");
    let (s, addr) = (server.clone(), rig.addr);
    let link = tokio::spawn(async move { s.connect_to(addr, PATH).await });
    let id = rig.client_id.clone();
    let wait = |f: Box<dyn Fn() -> bool>| async move {
        for _ in 0..500 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never");
    };
    let s = server.clone();
    wait(Box::new(move || s.player_infos().len() == 1)).await;
    rig.player.open_pairing();
    server.start_pairing(&id, None).unwrap();
    rig.code().await;
    server.cancel_pairing(&id);
    let p = rig.player.clone();
    wait(Box::new(move || p.pairing().code.is_none())).await;
    // The window is still open, and the next attempt gets a new code.
    server.start_pairing(&id, None).unwrap();
    let code = rig.code().await;
    let s = server.clone();
    wait(Box::new(move || {
        matches!(
            s.player_infos()[0].pairing,
            Some(Progress::EnterCode { .. })
        )
    }))
    .await;
    server.enter_code(&id, &code).unwrap();
    let s = server.clone();
    wait(Box::new(move || s.player_infos()[0].paired)).await;
    let (p, sid) = (rig.player.clone(), server.server_id());
    wait(Box::new(move || p.is_connected(&sid))).await;
    assert!(server.unpair(&id).unwrap());
    let reason = link.await.unwrap().unwrap();
    assert_eq!(reason.as_deref(), Some("unpaired"));
    assert!(rig.player.pairing().paired.is_some());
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
