// SPDX-License-Identifier: Apache-2.0

//! The Snapcast and Sendspin receivers in a daemon with a null output,
//! played to over real sockets on localhost: by a small Snapcast server
//! written from the protocol's description, and by our own servers.

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{delete, get, post};
use axum::Router;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::util::ServiceExt;

use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::receiver::synced::percent_to_db;
use audio_ninja::sink::sendspin::{Identity, SendspinServer, PATH};
use audio_ninja::sink::snapcast::{self as snap, proto, SnapcastServer};
use audio_ninja::sink::SpeakerSink;
use audio_ninja_daemon::audio_engine::{AudioEngineHandle, PlayState};
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::receivers::{self, ReceiverHub};
use audio_ninja_daemon::{api, AppState, OutputKind};

const MS: i64 = 1_000_000;

struct Rig {
    app: Router,
    state: AppState,
    audio: AudioEngineHandle,
    dir: tempfile::TempDir,
}

async fn rig_in(dir: tempfile::TempDir) -> Rig {
    let store = ConfigStore::new(dir.path().join("daemon.toml"));
    let mut state = AppState::with_config(OutputKind::Null, store);
    state.receivers = Arc::new(ReceiverHub::announced(false));
    let app = Router::new()
        .route(
            "/api/v1/receivers",
            get(receivers::list).post(receivers::set_policy),
        )
        .route(
            "/api/v1/receivers/{id}",
            get(receivers::get_one).post(receivers::update),
        )
        .route(
            "/api/v1/receivers/{id}/pairing",
            post(receivers::pairing::update),
        )
        .route(
            "/api/v1/receivers/{id}/pairing/token",
            get(receivers::pairing::token),
        )
        .route(
            "/api/v1/receivers/{id}/pairing/{server}",
            delete(receivers::pairing::forget),
        )
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .with_state(state.clone());
    let audio = state.engine.read().await.audio();
    Rig {
        app,
        state,
        audio,
        dir,
    }
}

async fn rig() -> Rig {
    rig_in(tempfile::tempdir().unwrap()).await
}

impl Rig {
    async fn api(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let body = body.map_or(Body::empty(), |v| Body::from(v.to_string()));
        let resp = self
            .app
            .clone()
            .oneshot(req.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn set(&self, id: &str, body: Value) -> (StatusCode, Value) {
        self.api("POST", &format!("/api/v1/receivers/{id}"), Some(body))
            .await
    }

    async fn one(&self, id: &str) -> Value {
        self.api("GET", &format!("/api/v1/receivers/{id}"), None)
            .await
            .1
    }

    async fn active(&self) -> Value {
        self.api("GET", "/api/v1/receivers", None).await.1["active"].clone()
    }

    /// Turn on the Snapcast receiver, playing from `server`.
    async fn follow(&self, server: SocketAddr) {
        let (code, v) = self
            .set(
                "snapcast",
                json!({ "enabled": true, "name": "Den", "server": server.to_string() }),
            )
            .await;
        assert_eq!(code, StatusCode::OK, "{v}");
        assert_eq!(v["server"], server.to_string());
    }

    /// Load a file of silence and play it, as someone at the computer does.
    async fn play_file(&self) {
        let path = self.dir.path().join("own.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..48_000 * 2 * 20 {
            w.write_sample(0i16).unwrap();
        }
        w.finalize().unwrap();
        let body = json!({ "file_path": path });
        let (code, _) = self
            .api("POST", "/api/v1/transport/load-file", Some(body))
            .await;
        assert_eq!(code, StatusCode::OK);
        self.api("POST", "/api/v1/transport/play", Some(json!({})))
            .await;
        self.until("the file plays", |r| {
            let s = r.audio.snapshot();
            s.state == PlayState::Playing && s.file.is_some()
        })
        .await;
    }

    async fn until(&self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let give_up = Instant::now() + Duration::from_secs(10);
        while !ok(self) {
            assert!(
                Instant::now() < give_up,
                "waited for: {what}; {:?}",
                self.audio.snapshot()
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    async fn playing_live(&self) {
        self.until("what the server sends plays", |r| {
            let s = r.audio.snapshot();
            s.state == PlayState::Playing && s.live.is_some()
        })
        .await;
    }

    async fn stopped(&self, state: PlayState) {
        self.until("it stops", |r| r.audio.snapshot().state == state)
            .await;
    }

    async fn volume(&self, db: f32) {
        self.until("the volume", |r| {
            (r.audio.snapshot().processing.volume_db - db).abs() < 0.01
        })
        .await;
    }

    fn saved_volume(&self) -> f32 {
        self.state
            .config_view()
            .unwrap()
            .config
            .processing
            .volume_db
    }
}

/// Stops when dropped.
struct Task(JoinHandle<()>);

impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

// ===== Snapcast =====

/// A Snapcast server with one client: stereo, 48 kHz, 16-bit PCM.
struct Snapserver {
    listener: TcpListener,
    clock: Arc<MonotonicClock>,
}

type Writer = Arc<tokio::sync::Mutex<OwnedWriteHalf>>;

struct Client {
    clock: Arc<MonotonicClock>,
    out: Writer,
    hello: Value,
    /// Volumes the client reported.
    volumes: Arc<Mutex<Vec<(u64, bool)>>>,
    gone: Task,
}

impl Snapserver {
    async fn new() -> Self {
        Self {
            listener: TcpListener::bind("127.0.0.1:0").await.unwrap(),
            clock: Arc::new(MonotonicClock::new()),
        }
    }

    fn address(&self) -> SocketAddr {
        self.listener.local_addr().unwrap()
    }

    async fn client(&self) -> Client {
        let accept = tokio::time::timeout(Duration::from_secs(10), self.listener.accept());
        let (stream, _) = accept.await.expect("a client connects").unwrap();
        let (mut rd, wr) = stream.into_split();
        let (base, payload) = proto::read_message(&mut rd).await.unwrap();
        assert_eq!(base.kind, proto::HELLO);
        let hello = serde_json::from_str(proto::read_string(&payload).unwrap()).unwrap();
        let out: Writer = Arc::new(tokio::sync::Mutex::new(wr));
        let volumes = Arc::new(Mutex::new(Vec::new()));
        let (clock, reply, seen) = (self.clock.clone(), out.clone(), volumes.clone());
        let gone = Task(tokio::spawn(async move {
            while let Ok((base, payload)) = proto::read_message(&mut rd).await {
                match base.kind {
                    proto::TIME => {
                        let now = clock.now_ns();
                        let mut m = proto::time_reply(base.id, now, now - base.sent_ns);
                        proto::stamp_sent(&mut m, clock.now_ns());
                        let _ = reply.lock().await.write_all(&m).await;
                    }
                    proto::CLIENT_INFO => {
                        let v: Value =
                            serde_json::from_str(proto::read_string(&payload).unwrap()).unwrap();
                        let v = (v["volume"].as_u64().unwrap(), v["muted"].as_bool().unwrap());
                        seen.lock().unwrap().push(v);
                    }
                    _ => {}
                }
            }
        }));
        let client = Client {
            clock: self.clock.clone(),
            out,
            hello,
            volumes,
            gone,
        };
        client.settings(100, false).await;
        client
    }
}

impl Client {
    async fn send(&self, m: &[u8]) {
        self.out.lock().await.write_all(m).await.unwrap();
    }

    async fn settings(&self, volume: u8, muted: bool) {
        let p = proto::server_settings(1000, 0, volume, muted);
        self.send(&proto::message(proto::SERVER_SETTINGS, 0, &p))
            .await;
    }

    /// Send noise, 20 ms at a time, 800 ms before it is heard, until the
    /// result is dropped.
    async fn play(&self) -> Task {
        let header = proto::pcm_codec_header(48_000, 16, 2);
        self.send(&proto::message(proto::CODEC_HEADER, 0, &header))
            .await;
        let (clock, out) = (self.clock.clone(), self.out.clone());
        Task(tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            let mut at = clock.now_ns();
            let mut x = 1u32;
            loop {
                tick.tick().await;
                let mut pcm = Vec::with_capacity(3840);
                for _ in 0..1920 {
                    x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    pcm.extend_from_slice(&((x >> 16) as i16 / 4).to_le_bytes());
                }
                // The client subtracts nothing: chunks are heard
                // `bufferMs` after their timestamp.
                let m = proto::wire_chunk_message(at - 200 * MS, &pcm);
                if out.lock().await.write_all(&m).await.is_err() {
                    return;
                }
                at += 20 * MS;
            }
        }))
    }

    async fn left(&self) {
        for _ in 0..500 {
            if self.gone.0.is_finished() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("still connected");
    }

    async fn reports(&self, want: (u64, bool)) {
        for _ in 0..500 {
            if self.volumes.lock().unwrap().last() == Some(&want) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("waited for {want:?}; {:?}", self.volumes.lock().unwrap());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn snapcast_plays_and_pauses_with_its_server() {
    let rig = rig().await;
    assert_eq!(rig.one("snapcast").await["state"], "off");
    let server = Snapserver::new().await;
    rig.follow(server.address()).await;
    let client = server.client().await;
    assert_eq!(client.hello["HostName"], "Den");
    let id = client.hello["ID"].as_str().unwrap().to_string();
    assert!(id.starts_with("audio-ninja-"), "{id}");
    let v = rig.one("snapcast").await;
    assert_eq!(v["state"], "waiting", "{v}");
    assert_eq!(v["connected_to"], server.address().to_string());
    assert_eq!(v["warning"], Value::Null);
    assert_eq!(v["address"], Value::Null, "it does not listen");

    let playing = client.play().await;
    rig.playing_live().await;
    assert_eq!(rig.one("snapcast").await["state"], "active");
    let active = rig.active().await;
    assert_eq!(active["receiver"], "snapcast");
    assert_eq!(active["sender"]["address"], "127.0.0.1");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let live = rig.audio.snapshot().live.unwrap().stats;
    // A busy computer may cause one; audio at the wrong time causes many.
    assert!(live.underflows + live.overruns <= 2, "{live:?}");

    // The server's music stops, and goes on.
    drop(playing);
    rig.stopped(PlayState::Paused).await;
    let loaded = rig.audio.snapshot().load_seq;
    let _playing = client.play().await;
    rig.playing_live().await;
    assert_eq!(rig.audio.snapshot().load_seq, loaded, "not loaded again");

    // Off: it leaves and what it played stops.
    let (_, v) = rig.set("snapcast", json!({ "enabled": false })).await;
    assert_eq!(v["state"], "off");
    client.left().await;
    rig.stopped(PlayState::Stopped).await;

    // The same client after a restart, with the same server.
    rig.set("snapcast", json!({ "enabled": true })).await;
    let again = rig_in(rig.dir).await;
    let config = again.state.config_view().unwrap().config.receivers;
    let failed = again.state.receivers.restore(&again.state, &config).await;
    assert!(failed.is_empty(), "{failed:?}");
    // The first is from the daemon that is gone.
    server.client().await;
    let client = server.client().await;
    assert_eq!(client.hello["ID"], id.as_str());
}

#[tokio::test(flavor = "multi_thread")]
async fn snapcast_volume_goes_both_ways() {
    let rig = rig().await;
    let server = Snapserver::new().await;
    rig.follow(server.address()).await;
    let client = server.client().await;
    client.settings(40, false).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        rig.audio.snapshot().processing.volume_db,
        0.0,
        "not before it plays"
    );
    let _playing = client.play().await;
    rig.volume(percent_to_db(40)).await;
    client.settings(40, true).await;
    rig.volume(-80.0).await;
    client.settings(55, false).await;
    rig.volume(percent_to_db(55)).await;
    tokio::time::sleep(Duration::from_millis(1300)).await;
    assert_eq!(rig.saved_volume(), percent_to_db(55));

    // Changed on Audio Ninja: the server is told.
    let mut p = rig.audio.snapshot().processing;
    p.volume_db = percent_to_db(80);
    rig.audio.set_processing(p);
    client.reports((80, false)).await;

    // Muted when it is turned off: not left silent.
    client.settings(30, true).await;
    rig.volume(-80.0).await;
    rig.set("snapcast", json!({ "enabled": false })).await;
    rig.volume(percent_to_db(30)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn snapcast_and_other_sources_take_over_from_each_other() {
    let rig = rig().await;
    rig.play_file().await;
    let server = Snapserver::new().await;
    rig.follow(server.address()).await;
    let client = server.client().await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(rig.audio.snapshot().file.is_some(), "not before it plays");
    let playing = client.play().await;
    rig.playing_live().await;

    rig.play_file().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.audio.snapshot().file.is_some(), "the file goes on");
    assert_eq!(rig.active().await, Value::Null);
    // Until the server's music starts again.
    drop(playing);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let playing = client.play().await;
    rig.playing_live().await;
    drop(playing);

    let keep = json!({ "policy": "keep_playing" });
    rig.api("POST", "/api/v1/receivers", Some(keep)).await;
    rig.play_file().await;
    let _playing = client.play().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(rig.audio.snapshot().file.is_some(), "refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn snapcast_connects_again() {
    let rig = rig().await;
    let server = Snapserver::new().await;
    rig.follow(server.address()).await;
    let client = server.client().await;
    let playing = client.play().await;
    rig.playing_live().await;
    drop(playing);
    let address = server.address();
    drop((client, server));
    rig.stopped(PlayState::Stopped).await;
    let v = rig.one("snapcast").await;
    assert_eq!(v["state"], "waiting");
    let warning = v["warning"].as_str().unwrap();
    assert!(warning.starts_with("not connected: "), "{warning}");
    assert_eq!(v["connected_to"], Value::Null);

    let server = Snapserver {
        listener: TcpListener::bind(address).await.unwrap(),
        clock: Arc::new(MonotonicClock::new()),
    };
    let client = server.client().await;
    let _playing = client.play().await;
    rig.playing_live().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn snapcast_settings() {
    let rig = rig().await;
    // Nothing to look with, and no address.
    let (code, v) = rig.set("snapcast", json!({ "enabled": true })).await;
    assert_eq!(code, StatusCode::CONFLICT, "{v}");
    for bad in ["http://x", "a b", "x:0"] {
        let (code, _) = rig.set("snapcast", json!({ "server": bad })).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (code, v) = rig.set("dlna", json!({ "server": "x" })).await;
    assert_eq!(code, StatusCode::BAD_REQUEST, "{v}");

    // Another server: it changes over.
    let (a, b) = (Snapserver::new().await, Snapserver::new().await);
    rig.follow(a.address()).await;
    let client = a.client().await;
    let to = b.address().to_string();
    rig.set("snapcast", json!({ "server": to })).await;
    client.left().await;
    b.client().await;

    // Its own server would play what it is played.
    let own = SnapcastServer::new(Arc::new(MonotonicClock::new()));
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(own.clone().serve(listener));
    assert!(snap::install(own.clone()).is_ok());
    let to = format!("localhost:{port}");
    rig.set("snapcast", json!({ "server": to })).await;
    for _ in 0..100 {
        let v = rig.one("snapcast").await;
        if v["warning"].as_str().is_some_and(|w| w.contains("own")) {
            assert!(own.clients().is_empty());
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{}", rig.one("snapcast").await);
}

// ===== Sendspin =====

impl Rig {
    /// Turn on the Sendspin receiver, on a port of its own.
    async fn sendspin(&self) -> SocketAddr {
        for _ in 0..5 {
            let free = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
            let port = free.local_addr().unwrap().port();
            drop(free);
            let body = json!({ "enabled": true, "port": port, "name": "Den" });
            if self.set("sendspin", body).await.0 == StatusCode::OK {
                return SocketAddr::from(([127, 0, 0, 1], port));
            }
        }
        panic!("no free port");
    }

    fn player_id(&self) -> String {
        let key = self.dir.path().join("sendspin-player-key");
        assert!(key.exists());
        Identity::load_or_create(&key).unwrap().id()
    }
}

struct Music {
    server: Arc<SendspinServer>,
    clock: Arc<MonotonicClock>,
    connection: Task,
}

impl Music {
    fn new(player: SocketAddr, name: &str) -> Self {
        let clock = Arc::new(MonotonicClock::new());
        let server = SendspinServer::new(clock.clone(), Identity::generate(), name);
        let s = server.clone();
        let connection = Task(tokio::spawn(async move {
            let _ = s.connect_to(player, PATH).await;
        }));
        Self {
            server,
            clock,
            connection,
        }
    }

    /// Play noise until the result is dropped.
    async fn play(&self, id: &str) -> Task {
        let mut sink = self.server.open(id, 48_000);
        tokio::time::sleep(Duration::from_millis(700)).await;
        sink.shared().running.store(true, Ordering::Release);
        let clock = self.clock.clone();
        Task(tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(20));
            let mut at = clock.now_ns() + 700 * MS;
            let mut x = 1u32;
            loop {
                tick.tick().await;
                let block: Vec<f32> = (0..960)
                    .map(|_| {
                        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        f32::from((x >> 16) as i16) / 131_072.0
                    })
                    .collect();
                sink.write_timed(at, &block);
                at += 20 * MS;
            }
        }))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn sendspin_plays_from_a_server() {
    let rig = rig().await;
    let addr = rig.sendspin().await;
    let v = rig.one("sendspin").await;
    assert_eq!(v["state"], "waiting", "{v}");
    let warning = v["warning"].as_str().unwrap();
    assert!(warning.contains("--no-mdns"), "{warning}");
    let id = rig.player_id();

    let music = Music::new(addr, "Music box");
    let playing = music.play(&id).await;
    rig.playing_live().await;
    let active = rig.active().await;
    assert_eq!(active["receiver"], "sendspin");
    assert_eq!(active["sender"]["name"], "Music box");
    assert_eq!(music.server.players()[0].name, "Den (Sendspin)");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let live = rig.audio.snapshot().live.unwrap().stats;
    // A busy computer may cause one; audio at the wrong time causes many.
    assert!(live.underflows + live.overruns <= 2, "{live:?}");

    // Played on Audio Ninja: the server's audio is dropped.
    rig.play_file().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.audio.snapshot().file.is_some());
    assert_eq!(rig.active().await, Value::Null);
    drop(playing);

    // Off: the server is let go.
    rig.set("sendspin", json!({ "enabled": false })).await;
    for _ in 0..300 {
        if music.connection.0.is_finished() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(music.connection.0.is_finished(), "still connected");
    // Which server played is kept, and so is the player's key.
    let saved = rig.state.config_view().unwrap().config.receivers;
    assert_eq!(
        saved.get("sendspin").last_server,
        Some(music.server.server_id())
    );
    rig.set("sendspin", json!({ "enabled": true })).await;
    assert_eq!(rig.player_id(), id);
}

#[tokio::test(flavor = "multi_thread")]
async fn sendspin_pairs_and_keeps_strangers_out() {
    let rig = rig().await;
    let pairing = "/api/v1/receivers/sendspin/pairing";
    // Only what pairs, and only while it runs.
    let open = || Some(json!({ "open": true }));
    let (code, _) = rig
        .api("POST", "/api/v1/receivers/dlna/pairing", open())
        .await;
    assert_eq!(code, StatusCode::NOT_FOUND);
    assert_eq!(
        rig.api("POST", pairing, open()).await.0,
        StatusCode::CONFLICT
    );
    let addr = rig.sendspin().await;
    let v = rig.one("sendspin").await;
    assert_eq!(
        v["pairing"],
        json!({ "unpaired_access": true, "open": false, "wrong_codes": 0, "servers": [] })
    );

    // Paired with the token.
    let (code, v) = rig.api("GET", &format!("{pairing}/token"), None).await;
    assert_eq!(code, StatusCode::OK);
    let token = v["token"].as_str().unwrap().to_string();
    let id = rig.player_id();
    let music = Music::new(addr, "Music box");
    let connected = |m: &Music| m.server.player_infos().iter().any(|p| p.connected);
    rig.until("connected", |_| connected(&music)).await;
    music.server.start_pairing(&id, Some(&token)).unwrap();
    let paired = |m: &Music| m.server.player_infos().iter().any(|p| p.paired);
    rig.until("paired", |_| paired(&music)).await;
    let mut v = Value::Null;
    for _ in 0..200 {
        v = rig.one("sendspin").await["pairing"].clone();
        if v["servers"][0]["connected"] == true {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(v["just_paired"], "Music box", "{v}");
    assert_eq!(v["servers"][0]["name"], "Music box");
    assert_eq!(v["servers"][0]["id"], music.server.server_id());

    // Nobody else plays now, also after a restart.
    let (code, v) = rig
        .api("POST", pairing, Some(json!({ "unpaired_access": false })))
        .await;
    assert_eq!(
        (code, &v["pairing"]["unpaired_access"]),
        (StatusCode::OK, &json!(false))
    );
    let playing = music.play(&id).await;
    rig.playing_live().await;
    rig.play_file().await;
    drop((playing, music));
    rig.set("sendspin", json!({ "enabled": false })).await;
    rig.set("sendspin", json!({ "enabled": true })).await;
    let v = rig.one("sendspin").await;
    assert_eq!(v["pairing"]["unpaired_access"], false);
    let server = v["pairing"]["servers"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let saved = rig.state.config_view().unwrap().config.receivers;
    assert_eq!(saved.get("sendspin").unpaired_access, Some(false));
    let stranger = Music::new(addr, "Stranger");
    rig.until("connected", |_| connected(&stranger)).await;
    let _playing = stranger.play(&id).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(rig.audio.snapshot().file.is_some(), "not taken over");
    let name = stranger.server.players()[0].name.clone();
    assert!(name.contains("needs pairing"), "{name}");

    // The stranger asks, and gets a code once the user wants it to.
    stranger.server.start_pairing(&id, None).unwrap();
    for _ in 0..200 {
        if rig.one("sendspin").await["pairing"]["waiting"] == "Stranger" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(rig.api("POST", pairing, open()).await.0, StatusCode::OK);
    let mut code = Value::Null;
    for _ in 0..200 {
        code = rig.one("sendspin").await["pairing"]["code"].clone();
        if code.is_string() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(code.as_str().map(str::len), Some(6), "{code}");
    let stop = json!({ "open": false });
    rig.api("POST", pairing, Some(stop)).await;

    let forget = format!("{pairing}/{server}");
    assert_eq!(rig.api("DELETE", &forget, None).await.0, StatusCode::OK);
    let (code, _) = rig.api("DELETE", &forget, None).await;
    assert_eq!(code, StatusCode::NOT_FOUND);
}
