// SPDX-License-Identifier: Apache-2.0

//! A mock Google Cast device for tests: CASTV2 over TLS with a certificate it
//! signs itself, a Default Media Receiver that can be launched, loaded and
//! stopped, volume, and the heartbeat. Like a real device it ignores senders
//! that did not open a virtual connection. It can fetch the stream it is told
//! to load, and act up: be taken over, drop its connections, refuse a load.

#![allow(dead_code)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use audio_ninja::sink::cast::proto::CastMessage;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{json, Value};

pub const ID: &str = "5f9ec1b3ed5979bb4530745bdbe1f4a0";
const MEDIA_APP: &str = "CC1AD845";
const RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";

#[derive(Clone, Copy, Default)]
pub struct Options {
    /// Refuse the first load.
    pub fail_first_load: bool,
    /// Fetch the stream once loaded, and stay connected to it, keeping this
    /// many bytes of body.
    pub fetch_bytes: usize,
    /// The volume cannot be changed.
    pub fixed_volume: bool,
}

/// What runs on the device: an app and its session.
#[derive(Clone)]
struct App {
    id: String,
    session: String,
}

#[derive(Default)]
struct State {
    received: Mutex<Vec<(CastMessage, Value)>>,
    app: Mutex<Option<App>>,
    sessions: AtomicUsize,
    media_session: AtomicUsize,
    volume: Mutex<f64>,
    failed_once: AtomicBool,
    fetched: Mutex<Vec<u8>>,
    connections: AtomicUsize,
    /// Connections made before the last `drop_connections` end.
    epoch: AtomicUsize,
    /// Messages for every sender: each connection sends those it has not yet.
    outbox: Mutex<Vec<(String, String, Value)>>,
}

impl State {
    fn status(&self, opts: Options) -> Value {
        let applications: Vec<Value> = self
            .app
            .lock()
            .unwrap()
            .iter()
            .map(|a| {
                json!({
                    "appId": a.id,
                    "displayName": a.id,
                    "isIdleScreen": false,
                    "namespaces": [{ "name": MEDIA }],
                    "sessionId": a.session,
                    "statusText": "",
                    "transportId": a.session,
                })
            })
            .collect();
        json!({
            "applications": applications,
            "volume": {
                "controlType": if opts.fixed_volume { "fixed" } else { "attenuation" },
                "level": *self.volume.lock().unwrap(),
                "muted": false,
            },
        })
    }

    fn new_app(&self, id: &str) -> App {
        let n = self.sessions.fetch_add(1, Ordering::AcqRel) + 1;
        App {
            id: id.into(),
            session: format!("session-{n}"),
        }
    }
}

pub struct MockCast {
    pub addr: SocketAddr,
    state: Arc<State>,
    opts: Options,
}

impl MockCast {
    pub fn start(opts: Options) -> Self {
        let made = rcgen::generate_simple_self_signed(vec!["cast.test".into()]).unwrap();
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
        #[allow(deprecated)] // see sink/cast/channel.rs
        let provider = rustls::crypto::ring::default_provider();
        let config = Arc::new(
            ServerConfig::builder_with_provider(Arc::new(provider))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![made.cert.der().clone()], key)
                .unwrap(),
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(State {
            volume: Mutex::new(0.25),
            ..Default::default()
        });
        let st = state.clone();
        std::thread::spawn(move || {
            for tcp in listener.incoming().flatten() {
                let (st, config) = (st.clone(), config.clone());
                std::thread::spawn(move || serve(tcp, config, &st, opts));
            }
        });
        Self { addr, state, opts }
    }

    /// The payloads of `kind` ("LOAD", "STOP") received so far.
    pub fn received(&self, kind: &str) -> Vec<Value> {
        self.state
            .received
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, v)| v["type"] == kind)
            .map(|(_, v)| v.clone())
            .collect()
    }

    pub fn count(&self, kind: &str) -> usize {
        self.received(kind).len()
    }

    /// Wait until `n` messages of `kind` came; the last such payload.
    pub fn wait_for(&self, kind: &str, n: usize, timeout: Duration) -> Option<Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let got = self.received(kind);
            if got.len() >= n {
                return got.last().cloned();
            }
            if Instant::now() > deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    pub fn volume(&self) -> f64 {
        *self.state.volume.lock().unwrap()
    }

    /// The app running now, if any.
    pub fn app(&self) -> Option<String> {
        self.state
            .app
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| a.id.clone())
    }

    /// What was fetched of the stream, HTTP headers included.
    pub fn fetched(&self) -> Vec<u8> {
        self.state.fetched.lock().unwrap().clone()
    }

    /// Connections accepted so far.
    pub fn connections(&self) -> usize {
        self.state.connections.load(Ordering::Acquire)
    }

    /// Hang up on every sender.
    pub fn drop_connections(&self) {
        self.state.epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Someone casts another app to the device, or (`None`) stops it.
    pub fn take_over(&self, app: Option<&str>) {
        *self.state.app.lock().unwrap() = app.map(|id| self.state.new_app(id));
        self.broadcast_status();
    }

    fn broadcast_status(&self) {
        let status = self.state.status(self.opts);
        self.state.outbox.lock().unwrap().push((
            "receiver-0".into(),
            RECEIVER.into(),
            json!({ "type": "RECEIVER_STATUS", "requestId": 0, "status": status }),
        ));
    }

    /// The player changes state by itself ("PAUSED"; "IDLE" and "ERROR").
    pub fn player(&self, state: &str, idle_reason: Option<&str>) {
        let session = self
            .state
            .app
            .lock()
            .unwrap()
            .as_ref()
            .map(|a| a.session.clone())
            .expect("an app is running");
        let id = self.state.media_session.load(Ordering::Acquire);
        self.state.outbox.lock().unwrap().push((
            session,
            MEDIA.into(),
            json!({ "type": "MEDIA_STATUS", "requestId": 0, "status": [
                { "mediaSessionId": id, "playerState": state, "idleReason": idle_reason }
            ]}),
        ));
    }
}

fn serve(tcp: TcpStream, config: Arc<ServerConfig>, st: &Arc<State>, opts: Options) {
    st.connections.fetch_add(1, Ordering::AcqRel);
    let epoch = st.epoch.load(Ordering::Acquire);
    let mut sent = st.outbox.lock().unwrap().len();
    let mut tls = StreamOwned::new(ServerConnection::new(config).unwrap(), tcp);
    while tls.conn.is_handshaking() {
        if tls.conn.complete_io(&mut tls.sock).is_err() {
            return;
        }
    }
    tls.sock
        .set_read_timeout(Some(Duration::from_millis(10)))
        .unwrap();
    let mut open: Vec<(String, String)> = Vec::new();
    let mut buf = Vec::new();
    // A real device pings its senders; do it at once so tests see the answer.
    let mut pinged = false;
    while st.epoch.load(Ordering::Acquire) == epoch {
        let news: Vec<_> = st.outbox.lock().unwrap()[sent..].to_vec();
        sent += news.len();
        for (from, namespace, payload) in news {
            if !say(&mut tls, &from, "*", &namespace, &payload) {
                return;
            }
        }
        let mut chunk = [0u8; 4096];
        match tls.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
        while let Some(msg) = CastMessage::take_from(&mut buf).expect("a valid message") {
            let v: Value = serde_json::from_str(&msg.payload).expect("JSON");
            st.received.lock().unwrap().push((msg.clone(), v.clone()));
            let pair = (msg.source.clone(), msg.destination.clone());
            if msg.namespace == CONNECTION {
                if v["type"] == "CONNECT" {
                    open.push(pair);
                }
                if !std::mem::replace(&mut pinged, true) {
                    let ping = json!({ "type": "PING" });
                    if !say(&mut tls, "receiver-0", &msg.source, HEARTBEAT, &ping) {
                        return;
                    }
                }
                continue;
            }
            if !open.contains(&pair) {
                continue;
            }
            for (namespace, answer) in answers(&msg, &v, st, opts) {
                if !say(&mut tls, &msg.destination, &msg.source, namespace, &answer) {
                    return;
                }
            }
        }
    }
}

fn say(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    from: &str,
    to: &str,
    namespace: &str,
    payload: &Value,
) -> bool {
    let frame = CastMessage {
        source: from.into(),
        destination: to.into(),
        namespace: namespace.into(),
        payload: payload.to_string(),
    }
    .frame()
    .unwrap();
    tls.write_all(&frame).and_then(|()| tls.flush()).is_ok()
}

fn answers(
    msg: &CastMessage,
    v: &Value,
    st: &Arc<State>,
    opts: Options,
) -> Vec<(&'static str, Value)> {
    let id = v["requestId"].clone();
    let status = |st: &State| {
        (
            RECEIVER,
            json!({ "type": "RECEIVER_STATUS", "requestId": id, "status": st.status(opts) }),
        )
    };
    match (msg.namespace.as_str(), v["type"].as_str().unwrap_or("")) {
        (HEARTBEAT, "PING") => vec![(HEARTBEAT, json!({ "type": "PONG" }))],
        (RECEIVER, "GET_STATUS") => vec![status(st)],
        (RECEIVER, "LAUNCH") => {
            assert_eq!(v["appId"], MEDIA_APP);
            let mut app = st.app.lock().unwrap();
            if app.as_ref().is_none_or(|a| a.id != MEDIA_APP) {
                *app = Some(st.new_app(MEDIA_APP));
            }
            drop(app);
            vec![status(st)]
        }
        (RECEIVER, "STOP") => {
            let mut app = st.app.lock().unwrap();
            if app.as_ref().is_some_and(|a| v["sessionId"] == *a.session) {
                *app = None;
            }
            drop(app);
            vec![status(st)]
        }
        (RECEIVER, "SET_VOLUME") => {
            *st.volume.lock().unwrap() = v["volume"]["level"].as_f64().unwrap();
            vec![status(st)]
        }
        (MEDIA, "LOAD") => {
            if opts.fail_first_load && !st.failed_once.swap(true, Ordering::AcqRel) {
                return vec![(MEDIA, json!({ "type": "LOAD_FAILED", "requestId": id }))];
            }
            let media = st.media_session.fetch_add(1, Ordering::AcqRel) + 1;
            if opts.fetch_bytes > 0 {
                let url = v["media"]["contentId"].as_str().unwrap().to_string();
                let st = st.clone();
                std::thread::spawn(move || fetch(&url, &st, media, opts.fetch_bytes));
            }
            // As devices do: first the answer, then word that the media it
            // replaced was interrupted.
            let mut out = vec![(
                MEDIA,
                json!({ "type": "MEDIA_STATUS", "requestId": id, "status": [
                    { "mediaSessionId": media, "playerState": "PLAYING" }
                ]}),
            )];
            if media > 1 {
                out.push((
                    MEDIA,
                    json!({ "type": "MEDIA_STATUS", "requestId": 0, "status": [
                        { "mediaSessionId": media - 1, "playerState": "IDLE",
                          "idleReason": "INTERRUPTED" }
                    ]}),
                ));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Fetch `url` until the media is replaced or the app ends, keeping the first
/// `keep` bytes.
fn fetch(url: &str, st: &State, media: usize, keep: usize) {
    let rest = url.strip_prefix("http://").expect("an http URL");
    let (host, path) = rest.split_once('/').expect("a path");
    let mut tcp = TcpStream::connect(host).unwrap();
    tcp.set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    write!(
        tcp,
        "GET /{path} HTTP/1.0\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    st.fetched.lock().unwrap().clear();
    let mut chunk = [0u8; 8192];
    while st.media_session.load(Ordering::Acquire) == media && st.app.lock().unwrap().is_some() {
        match tcp.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                let mut got = st.fetched.lock().unwrap();
                let room = keep.saturating_sub(got.len());
                got.extend_from_slice(&chunk[..n.min(room)]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) => {}
            Err(_) => return,
        }
    }
}
