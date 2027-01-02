// SPDX-License-Identifier: Apache-2.0

//! The daemon and an MQTT broker, over a real socket on localhost: what Home
//! Assistant is told, and what its commands do.

#[path = "support/mock_broker.rs"]
mod mock_broker;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::{get, post};
use axum::Router;
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja::receiver::synced::percent_to_db;
use audio_ninja_daemon::audio_engine::PlayState;
use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::receivers::{self, ReceiverHub};
use audio_ninja_daemon::{api, events, mqtt, queue, AppState, OutputKind};
use mock_broker::MockBroker;

const PASSWORD: &str = "correct-horse-battery";

struct Rig {
    app: Router,
    state: AppState,
    dir: Arc<tempfile::TempDir>,
}

async fn rig_in(dir: Arc<tempfile::TempDir>) -> Rig {
    let store = ConfigStore::new(dir.path().join("daemon.toml"));
    let mut state = AppState::with_config(OutputKind::Null, store);
    state.receivers = Arc::new(ReceiverHub::announced(false));
    let app = Router::new()
        .route("/api/v1/mqtt", get(mqtt::get_mqtt).post(mqtt::set_mqtt))
        .route("/api/v1/config", get(api::get_config))
        .route("/api/v1/queue", post(queue::add))
        .route("/api/v1/transport/load-file", post(api::load_audio_file))
        .route("/api/v1/transport/play", post(api::transport_play))
        .route("/api/v1/receivers/{id}", post(receivers::update))
        .route("/api/v1/processing", post(api::set_processing))
        .with_state(state.clone());
    Rig { app, state, dir }
}

async fn rig() -> Rig {
    rig_in(Arc::new(tempfile::tempdir().unwrap())).await
}

impl Rig {
    async fn api(&self, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/v1{uri}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let resp = self.app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn set(&self, body: Value) -> Value {
        let (code, v) = self.api("POST", "/mqtt", body).await;
        assert_eq!(code, StatusCode::OK, "{v}");
        v
    }

    async fn mqtt(&self) -> Value {
        self.api("GET", "/mqtt", json!({})).await.1
    }

    /// Wait until `GET /mqtt` is as wanted.
    async fn until(&self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..1000 {
            let v = self.mqtt().await;
            if done(&v) {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("not {what}: {}", self.mqtt().await);
    }

    async fn connect(&self, broker: &MockBroker) {
        self.set(json!({ "broker": broker.address.to_string() }))
            .await;
        broker.wait("audio-ninja/availability", "online").await;
    }

    async fn play_state(&self) -> PlayState {
        self.state.engine.read().await.audio().snapshot().state
    }

    /// Twenty seconds of silence.
    fn wav(&self) -> std::path::PathBuf {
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
        path
    }

    fn files(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("daemon.toml")).unwrap_or_default()
    }
}

fn discovery(broker: &MockBroker) -> Vec<(String, Value)> {
    let log = broker.log();
    let sent = log.iter().filter(|m| m.topic.ends_with("/config"));
    sent.map(|m| {
        assert!(!m.retain || m.payload.is_empty());
        let v = serde_json::from_str(&m.payload).unwrap_or(Value::Null);
        (m.topic.clone(), v)
    })
    .collect()
}

#[tokio::test]
async fn test_off_until_a_broker_is_set() {
    let r = rig().await;
    r.state.restore().await;
    let v = r.mqtt().await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["broker"], Value::Null);
    assert_eq!(v["base_topic"], "audio-ninja");
    assert_eq!(v["discovery_prefix"], "homeassistant");
    assert_eq!(v["password_set"], false);
    assert_eq!(r.state.events.clients(), 0, "nothing samples for it");
}

#[tokio::test]
async fn test_home_assistant_is_told_about_the_device() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.connect(&broker).await;
    r.until("connected", |v| v["state"] == "connected").await;

    let sent = discovery(&broker);
    let (topic, d) = &sent[0];
    let id = d["device"]["identifiers"][0].as_str().unwrap();
    assert_eq!(topic, &format!("homeassistant/device/{id}/config"));
    let c = &d["components"];
    assert_eq!(c["playback"]["platform"], "sensor");
    assert_eq!(c["volume"]["command_topic"], "audio-ninja/volume/set");
    assert_eq!(c["source"]["platform"], "select");
    assert_eq!(c["play"]["payload_press"], "play");
    assert_eq!(c["shuffle"]["platform"], "switch");
    assert_eq!(c["repeat"]["options"], json!(["off", "all", "one"]));
    for receiver in ["dlna", "airplay", "snapcast", "sendspin"] {
        assert_eq!(c[format!("receiver_{receiver}")]["platform"], "switch");
    }
    let states = broker.retained();
    assert_eq!(states["audio-ninja/state"], "stopped");
    assert_eq!(states["audio-ninja/volume"], "100");
    assert_eq!(states["audio-ninja/shuffle"], "OFF");
    assert_eq!(states["audio-ninja/repeat"], "off");
    assert_eq!(states["audio-ninja/underruns"], "0");
    assert_eq!(states["audio-ninja/receivers/dlna"], "OFF");

    // The device is the same one after a restart.
    r.set(json!({ "broker": "" })).await;
    let again = rig_in(r.dir.clone()).await;
    again.state.restore().await;
    let other = MockBroker::start(None).await;
    again.connect(&other).await;
    assert_eq!(discovery(&other)[0].0, *topic);
}

#[tokio::test]
async fn test_changes_are_published_and_commands_obeyed() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.connect(&broker).await;

    // Nothing to play: refused, and nothing changes.
    broker.publish("audio-ninja/transport/set", "play", false);
    // The queue is what Play starts when nothing is loaded.
    let (code, _) = r.api("POST", "/queue", json!({ "file": r.wav() })).await;
    assert!(code.is_success());
    broker.publish("audio-ninja/transport/set", "play", false);
    broker.wait("audio-ninja/state", "playing").await;
    broker.wait("audio-ninja/source", "Play queue").await;
    broker.publish("audio-ninja/transport/set", "pause", false);
    broker.wait("audio-ninja/state", "paused").await;
    assert_eq!(r.play_state().await, PlayState::Paused);
    broker.publish("audio-ninja/transport/set", "stop", false);
    broker.wait("audio-ninja/state", "stopped").await;

    // Another source, then the queue again.
    r.api(
        "POST",
        "/transport/load-file",
        json!({ "file_path": r.wav() }),
    )
    .await;
    r.api("POST", "/transport/play", json!({})).await;
    broker.wait("audio-ninja/source", "None").await;
    broker.publish("audio-ninja/source/set", "Play queue", false);
    broker.wait("audio-ninja/source", "Play queue").await;
    broker.wait("audio-ninja/state", "playing").await;
    // A source that isn't there leaves things as they are.
    broker.publish("audio-ninja/source/set", "No such input", false);

    broker.publish("audio-ninja/volume/set", "50", false);
    broker.wait("audio-ninja/volume", "50").await;
    let volume_db = r.state.config_view().unwrap().config.processing.volume_db;
    assert_eq!(volume_db, percent_to_db(50));
    assert_eq!(r.play_state().await, PlayState::Playing);
    // Changed in the app.
    r.api("POST", "/processing", json!({ "volume_db": -80.0 }))
        .await;
    broker.wait("audio-ninja/volume", "0").await;

    broker.publish("audio-ninja/shuffle/set", "ON", false);
    broker.wait("audio-ninja/shuffle", "ON").await;
    broker.publish("audio-ninja/repeat/set", "one", false);
    broker.wait("audio-ninja/repeat", "one").await;
    let queue = r.state.config_view().unwrap().config.queue;
    assert_eq!((queue.shuffle, queue.repeat), (true, queue::Repeat::One));

    // Snapcast connects out, so it takes no port here.
    let (code, _) = r
        .api(
            "POST",
            "/receivers/snapcast",
            json!({ "server": "127.0.0.1:1" }),
        )
        .await;
    assert_eq!(code, StatusCode::OK);
    broker.publish("audio-ninja/receivers/snapcast/set", "ON", false);
    broker.wait("audio-ninja/receivers/snapcast", "ON").await;
    broker.publish("audio-ninja/receivers/snapcast/set", "OFF", false);
    broker.wait("audio-ninja/receivers/snapcast", "OFF").await;
}

#[tokio::test]
async fn test_the_track_and_its_cover_are_published() {
    let fixture = |name: &str| {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        dir.join("../core/tests/fixtures").join(name)
    };
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.connect(&broker).await;
    broker.wait("audio-ninja/title", "None").await;
    let load = |name| json!({ "file_path": fixture(name) });
    r.api("POST", "/transport/load-file", load("cover.flac"))
        .await;
    broker.wait("audio-ninja/title", "Low Water").await;
    broker.wait("audio-ninja/artist", "The Lowlands").await;
    let attributes = &broker.retained()["audio-ninja/attributes"];
    assert!(attributes.contains("\"media_album_name\":\"Tidal Lines\""));
    let png = std::fs::read(fixture("cover.png")).unwrap();
    broker
        .until("cover", |b| {
            b.raw("audio-ninja/cover").as_ref() == Some(&png)
        })
        .await;

    broker
        .wait("audio-ninja/cover/availability", "online")
        .await;

    // One without a cover takes the last one back.
    r.api("POST", "/transport/load-file", load("tone-5.1.opus"))
        .await;
    broker.wait("audio-ninja/title", "tone-5.1").await;
    broker
        .until("no cover", |b| {
            !b.retained().contains_key("audio-ninja/cover")
        })
        .await;
    broker
        .wait("audio-ninja/cover/availability", "offline")
        .await;
    let covers = broker.log().into_iter();
    let covers = covers.filter(|m| m.topic == "audio-ninja/cover").count();
    assert_eq!(covers, 3, "none, one, none");
}

#[tokio::test]
async fn test_retained_and_bad_commands_do_nothing() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    broker.publish("audio-ninja/volume/set", "10", true);
    r.connect(&broker).await;
    for (topic, payload) in [
        ("volume/set", "150"),
        ("volume/set", "NaN"),
        ("receivers/nope/set", "ON"),
        ("nope/set", "1"),
        ("transport/set", "\u{0}"),
    ] {
        broker.publish(&format!("audio-ninja/{topic}"), payload, false);
    }
    // Done in order, so the ones before it have been looked at.
    broker.publish("audio-ninja/volume/set", "70", false);
    broker.wait("audio-ninja/volume", "70").await;
    let volumes: Vec<_> = broker
        .log()
        .into_iter()
        .filter(|m| m.topic == "audio-ninja/volume")
        .map(|m| m.payload)
        .collect();
    assert_eq!(volumes, ["100", "70"]);
}

#[tokio::test]
async fn test_it_answers_home_assistants_start_and_comes_back() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.connect(&broker).await;
    assert_eq!(discovery(&broker).len(), 1);
    broker.publish("homeassistant/status", "offline", false);
    broker.publish("homeassistant/status", "online", false);
    broker
        .until("second discovery", |b| discovery(b).len() == 2)
        .await;

    // The broker tells the others when it loses the daemon.
    broker.kick();
    broker.wait("audio-ninja/availability", "offline").await;
    broker.wait("audio-ninja/availability", "online").await;
    broker
        .until("third discovery", |b| discovery(b).len() == 3)
        .await;
    broker.publish("audio-ninja/volume/set", "30", false);
    broker.wait("audio-ninja/volume", "30").await;
}

#[tokio::test]
async fn test_turning_it_off_takes_the_device_back() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.connect(&broker).await;

    // Another base topic is the same device with other topics.
    r.set(json!({ "base_topic": "home/den" })).await;
    broker.wait("home/den/availability", "online").await;
    assert!(broker.retained().keys().all(|t| t.starts_with("home/den/")));
    let sent = discovery(&broker);
    assert_eq!(sent.len(), 2, "not removed in between");
    assert_eq!(sent[0].0, sent[1].0);

    let v = r.set(json!({ "broker": "" })).await;
    assert_eq!(v["state"], "off");
    assert_eq!(v["base_topic"], "home/den", "kept for next time");
    broker
        .until("empty broker", |b| b.retained().is_empty())
        .await;
    assert_eq!(discovery(&broker).last().unwrap().1, Value::Null);
    for _ in 0..500 {
        if r.state.events.clients() == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("still sampling");
}

#[tokio::test]
async fn test_bad_settings_are_refused() {
    let r = rig().await;
    for body in [
        json!({ "broker": "mqtt://x" }),
        json!({ "broker": "x:0" }),
        json!({ "broker": "x", "base_topic": "a/#" }),
        json!({ "broker": "x", "discovery_prefix": "/a" }),
        json!({ "broker": "x", "username": "u", "password": "p\n" }),
        json!({ "broker": "x", "password": PASSWORD }),
    ] {
        let (code, v) = r.api("POST", "/mqtt", body.clone()).await;
        assert_eq!(code, StatusCode::BAD_REQUEST, "{body}");
        assert!(!v.to_string().contains(PASSWORD));
    }
    assert_eq!(r.mqtt().await["state"], "off");
    assert!(!r.files().contains("mqtt"));
}

/// Collects what is logged.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn test_the_password_goes_to_the_broker_and_nowhere_else() {
    let log = Log::default();
    let writer = log.clone();
    // Tests that run at the same time log from the same lines of code, and have no
    // subscriber. While the one below is the only one, the first of them to reach a line
    // turns it off for every thread. This one listens everywhere and keeps the lines on.
    let _ = tracing::subscriber::set_global_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(std::io::sink)
            .finish(),
    );
    // On this thread, where the test's tasks run too. Everything there is.
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer(move || writer.clone())
            .finish(),
    );
    let r = rig().await;
    let broker = MockBroker::start(Some(("audio", PASSWORD))).await;
    let address = broker.address.to_string();
    let mut events = r.state.events.subscribe(&r.state);

    // Refused first, to see what the error says.
    r.set(json!({ "broker": address, "username": "audio", "password": "wrong-one" }))
        .await;
    let v = r.until("refused", |v| v["last_error"].is_string()).await;
    assert_eq!(v["state"], "connecting");
    assert_eq!(
        v["last_error"],
        "the broker refused the user name or password"
    );
    let v = r.set(json!({ "password": PASSWORD })).await;
    assert_eq!(v["password_set"], true);
    broker.wait("audio-ninja/availability", "online").await;
    assert_eq!(
        broker.logins().last().unwrap().1,
        Some(("audio".to_string(), PASSWORD.to_string()))
    );

    let mut shown = vec![
        r.mqtt().await.to_string(),
        r.api("GET", "/config", json!({})).await.1.to_string(),
        r.files(),
        format!("{:?}", broker.log()),
        format!("{:?}", r.state.config_view()),
    ];
    // The setup goes out as an event too.
    let mut config_events = 0;
    tokio::time::sleep(events::TICK * 4).await;
    while let Ok(e) = events.try_recv() {
        config_events += usize::from(e.json.contains(&address));
        shown.push(e.json.clone());
    }
    assert!(config_events > 0);
    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("MQTT: connected"), "{logged}");
    shown.push(logged);
    for s in &shown {
        assert!(!s.contains(PASSWORD) && !s.contains("wrong-one"), "{s}");
    }

    let file = r.dir.path().join(mqtt::PASSWORD_FILE);
    assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), PASSWORD);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // Kept over a restart.
    let again = rig_in(r.dir.clone()).await;
    let before = broker.logins().len();
    again.state.restore().await;
    broker
        .until("login after the restart", |b| {
            b.logins()[before..]
                .iter()
                .any(|l| l.1.as_ref().is_some_and(|l| l.1 == PASSWORD))
        })
        .await;
}

#[tokio::test]
async fn test_the_password_is_not_sent_to_another_broker() {
    let r = rig().await;
    let broker = MockBroker::start(None).await;
    r.set(json!({
        "broker": broker.address.to_string(), "username": "audio", "password": PASSWORD,
    }))
    .await;
    broker.wait("audio-ninja/availability", "online").await;

    let other = MockBroker::start(None).await;
    let v = r.set(json!({ "broker": other.address.to_string() })).await;
    assert_eq!(v["password_set"], false);
    other.wait("audio-ninja/availability", "online").await;
    assert_eq!(
        other.logins()[0].1,
        Some(("audio".to_string(), String::new()))
    );
    assert!(!r.dir.path().join(mqtt::PASSWORD_FILE).exists());
    assert!(broker.retained().is_empty(), "gone from the old one");
}
