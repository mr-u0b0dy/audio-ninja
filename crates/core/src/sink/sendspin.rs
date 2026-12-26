// SPDX-License-Identifier: Apache-2.0

//! A Sendspin server for players: every connected Sendspin player becomes a
//! one-channel sink `sendspin:<client id>`.
//!
//! Implemented from the Sendspin specification text (Community
//! Specification License 1.0), pinned to [`SPEC_COMMIT`] of
//! `github.com/Sendspin/spec`, core version 1. Part of it:
//!
//! - Both connection directions: players connect to the WebSocket endpoint
//!   [`PATH`] ([`SendspinServer::serve`], announced as
//!   [`SERVER_SERVICE`]), or the server connects to players announced as
//!   [`CLIENT_SERVICE`] ([`SendspinServer::discover_players`]).
//! - Noise `KKpsk2` with both cipher suites, the server as initiator, keyed
//!   with the Sentinel PSK only: every session is unpaired. Pairing is not
//!   implemented, so a player must allow unpaired access.
//! - Unpaired access is approved by the operator routing a speaker to the
//!   player (the specification's implied approval). Until then the player
//!   is connected with no activities.
//! - The `player@v1` role with PCM or FLAC (16- or 24-bit, mono or stereo)
//!   at 44.1 or 48 kHz, as the player prefers (FLAC from
//!   [`crate::flac`]). Other roles are never activated (section 4.1 lets a
//!   server decline them). Player volume and mute are not sent.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::StatusCode;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use tracing::{debug, info, warn};

use super::net::{frames_to_ns, PacedOutput};
use super::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use proto::Format;

/// Sink ids of Sendspin players start with this.
pub const PREFIX: &str = "sendspin:";
/// The specification commit this implementation follows.
pub const SPEC_COMMIT: &str = "5240573c2c18e1ae237c17efba6c6552d1f98111";
/// The port players connect to unless told otherwise.
pub const DEFAULT_PORT: u16 = 8927;
/// The WebSocket endpoint.
pub const PATH: &str = "/sendspin";
/// mDNS service of players waiting for a server to connect.
pub const CLIENT_SERVICE: &str = "_sendspin._tcp.local.";
/// mDNS service this server announces for players that connect themselves.
pub const SERVER_SERVICE: &str = "_sendspin-server._tcp.local.";
/// Audio is sent this long before it is due. It must fit, with a block to
/// spare, in a local master's 0.5 s queue.
pub const LEAD_NS: i64 = 300_000_000;
/// The most lead the sink asks of the engine, whose queue holds 0.5 s.
pub const MAX_LEAD_NS: i64 = 450_000_000;
/// Margin over a player's requested lead.
const LEAD_MARGIN_NS: i64 = 20_000_000;
/// Audio chunk length (the specification allows 15–150 ms).
const CHUNK_NS: i64 = 20_000_000;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CONNECTIONS: usize = 64;
/// WebSocket Ping/Pong is the specification's liveness check: a session
/// silent this long (Pongs included) is closed.
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Commands queued for one player: several seconds of 20 ms chunks.
const QUEUE_LEN: usize = 512;
/// The rates the server streams at.
pub const SAMPLE_RATES: [u32; 2] = [44_100, 48_000];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Message layouts and helpers from the specification.
pub mod proto {
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use base64::Engine;
    use serde::{Deserialize, Serialize};
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    /// The Noise cipher suites a server must support.
    pub const SUITES: [&str; 2] = ["25519_ChaChaPoly_SHA256", "25519_AESGCM_SHA256"];
    /// `SHA-256("sendspin-sentinel-psk-v1")`, a published constant.
    pub const SENTINEL_PSK: [u8; 32] = [
        0x1b, 0x5e, 0x24, 0xdb, 0xc1, 0xae, 0xd9, 0x5f, 0xc2, 0xa5, 0xa3, 0x38, 0xa9, 0x0c, 0x05,
        0xdf, 0x44, 0xbd, 0x10, 0xf5, 0xec, 0x1f, 0x4c, 0xd6, 0x6c, 0xbf, 0x86, 0x27, 0x27, 0x67,
        0xb9, 0xd3,
    ];
    /// `psk_id` of the Sentinel PSK.
    pub const SENTINEL_PSK_ID: &str = "GFsV9tLaSQm9HcFWpKsgYQOr7wFTvNUtkmFwuVz3zoo";
    /// Largest cleartext handshake message.
    pub const MAX_CLEARTEXT: usize = 16_384;
    /// Largest Noise transport message.
    pub const MAX_NOISE: usize = 65_535;
    pub const TAG_LEN: usize = 16;
    pub const MSG_JSON: u8 = 0;
    pub const MSG_FRAGMENT: u8 = 1;
    pub const MSG_AUDIO: u8 = 4;
    /// Bytes before the audio in an audio chunk.
    pub const AUDIO_HEADER: usize = 13;

    pub fn b64url(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    pub fn b64std(bytes: &[u8]) -> String {
        STANDARD.encode(bytes)
    }

    /// A 32-byte value in its 43-character base64url form.
    pub fn key_from_b64url(s: &str) -> Option<[u8; 32]> {
        if s.len() != 43 {
            return None;
        }
        URL_SAFE_NO_PAD.decode(s).ok()?.try_into().ok()
    }

    pub fn from_b64std(s: &str) -> Option<Vec<u8>> {
        STANDARD.decode(s).ok()
    }

    pub fn from_b64url(s: &str) -> Option<Vec<u8>> {
        URL_SAFE_NO_PAD.decode(s).ok()
    }

    /// `base64url(SHA-256("sendspin-psk-id-v1" || psk))`.
    pub fn psk_id(psk: &[u8; 32]) -> String {
        let mut h = Sha256::new();
        h.update(b"sendspin-psk-id-v1");
        h.update(psk);
        b64url(&h.finalize())
    }

    /// The full Noise protocol name for a suite.
    pub fn noise_name(suite: &str) -> String {
        format!("Noise_KKpsk2_{suite}")
    }

    /// `{"type": kind, "payload": payload}`.
    pub fn envelope(kind: &str, payload: Value) -> String {
        serde_json::json!({ "type": kind, "payload": payload }).to_string()
    }

    /// Why a `client/init` was refused, as sent in `server/error`.
    #[derive(Debug, PartialEq, Eq)]
    pub enum InitError {
        UnsupportedVersion,
        UnsupportedSuite,
        Malformed,
    }

    impl InitError {
        pub fn reason(&self) -> &'static str {
            match self {
                Self::UnsupportedVersion => "unsupported_version",
                Self::UnsupportedSuite => "unsupported_suite",
                Self::Malformed => "malformed",
            }
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    pub struct ClientInit {
        pub client_id: String,
        pub client_key: [u8; 32],
        pub suite: &'static str,
    }

    /// Check a `client/init`: version first, then suite, then the rest.
    pub fn parse_client_init(bytes: &[u8]) -> Result<ClientInit, InitError> {
        let v: Value = serde_json::from_slice(bytes).map_err(|_| InitError::Malformed)?;
        if v.get("type").and_then(Value::as_str) != Some("client/init") {
            return Err(InitError::Malformed);
        }
        let p = v
            .get("payload")
            .filter(|p| p.is_object())
            .ok_or(InitError::Malformed)?;
        match p.get("version").and_then(integer) {
            Some(1) => {}
            Some(_) => return Err(InitError::UnsupportedVersion),
            None => return Err(InitError::Malformed),
        }
        let suite = p
            .get("suite")
            .and_then(Value::as_str)
            .ok_or(InitError::Malformed)?;
        let suite = SUITES
            .iter()
            .find(|s| **s == suite)
            .ok_or(InitError::UnsupportedSuite)?;
        let id = p
            .get("client_id")
            .and_then(Value::as_str)
            .ok_or(InitError::Malformed)?;
        let key = key_from_b64url(id).ok_or(InitError::Malformed)?;
        Ok(ClientInit {
            client_id: id.to_string(),
            client_key: key,
            suite,
        })
    }

    /// A JSON integer: a number without a fractional part.
    pub fn integer(v: &Value) -> Option<i64> {
        v.as_i64().or_else(|| {
            v.as_f64()
                .filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15)
                .map(|f| f as i64)
        })
    }

    /// An audio format a player lists.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct Format {
        pub codec: String,
        pub channels: u32,
        pub sample_rate: u32,
        pub bit_depth: u32,
    }

    /// Whether the server produces `f` (PCM or FLAC, 16- or 24-bit, mono
    /// or stereo) at the engine rate `rate`.
    pub fn producible(f: &Format, rate: u32) -> bool {
        matches!(f.codec.as_str(), "pcm" | "flac")
            && f.sample_rate == rate
            && matches!(f.bit_depth, 16 | 24)
            && matches!(f.channels, 1 | 2)
    }

    /// The format to stream at `rate`: the player's current preference if
    /// the server produces it, else the highest-priority (first) listed
    /// format it produces.
    pub fn choose_format(
        formats: &[Format],
        preferred: Option<&Format>,
        rate: u32,
    ) -> Option<Format> {
        if let Some(p) = preferred.filter(|p| producible(p, rate) && formats.contains(p)) {
            return Some(p.clone());
        }
        formats.iter().find(|f| producible(f, rate)).cloned()
    }

    /// One channel of `f32` audio as little-endian PCM, the channel repeated
    /// on every output channel.
    pub fn encode_pcm(samples: &[f32], channels: u32, bit_depth: u32, out: &mut Vec<u8>) {
        for &s in samples {
            let s = s.clamp(-1.0, 1.0);
            for _ in 0..channels {
                if bit_depth == 24 {
                    let v = (s * 8_388_607.0).round() as i32;
                    out.extend_from_slice(&v.to_le_bytes()[..3]);
                } else {
                    let v = (s * i16::MAX as f32).round() as i16;
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
    }

    /// The plaintext of an audio chunk.
    pub fn audio_chunk(timestamp_us: i64, send_ahead_us: i64, audio: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(AUDIO_HEADER + audio.len());
        out.push(MSG_AUDIO);
        out.extend_from_slice(&timestamp_us.to_be_bytes());
        // Saturates: 0 when late, u32::MAX when the lead does not fit.
        let ahead = send_ahead_us.clamp(0, u32::MAX as i64) as u32;
        out.extend_from_slice(&ahead.to_be_bytes());
        out.extend_from_slice(audio);
        out
    }

    /// Reassembles fragmented binary messages.
    #[derive(Default)]
    pub struct Reassembler {
        in_flight: Option<(u8, Vec<u8>)>,
        limit: usize,
    }

    impl Reassembler {
        pub fn new(limit: usize) -> Self {
            Self {
                in_flight: None,
                limit,
            }
        }

        /// Feed one decrypted binary message. Returns a complete message
        /// (type, body), nothing while a fragmented one is incomplete, or an
        /// error for a malformed sequence.
        pub fn push(&mut self, plain: &[u8]) -> Result<Option<(u8, Vec<u8>)>, &'static str> {
            let (&kind, rest) = plain.split_first().ok_or("empty message")?;
            if kind != MSG_FRAGMENT {
                if self.in_flight.is_some() {
                    return Err("message inside a fragmented one");
                }
                return Ok(Some((kind, rest.to_vec())));
            }
            let (&flags, rest) = rest.split_first().ok_or("fragment without flags")?;
            if flags & !0b11 != 0 {
                return Err("reserved fragment flags");
            }
            let (first, last) = (flags & 0b10 != 0, flags & 0b01 != 0);
            let data = if first {
                if self.in_flight.is_some() {
                    return Err("first fragment inside a fragmented message");
                }
                let (&orig, data) = rest.split_first().ok_or("first fragment without type")?;
                if orig == MSG_FRAGMENT {
                    return Err("fragment of fragments");
                }
                self.in_flight = Some((orig, Vec::new()));
                data
            } else {
                if self.in_flight.is_none() {
                    return Err("fragment without a first one");
                }
                rest
            };
            let (_, buf) = self.in_flight.as_mut().expect("in flight");
            if buf.len() + data.len() > self.limit {
                return Err("fragmented message too large");
            }
            buf.extend_from_slice(data);
            if last {
                return Ok(self.in_flight.take());
            }
            Ok(None)
        }
    }
}

/// The server's Curve25519 identity; its public key is the `server_id`.
#[derive(Clone)]
pub struct Identity {
    pub(crate) secret: [u8; 32],
    public: [u8; 32],
}

impl Identity {
    /// A new identity from the system's CSPRNG.
    pub fn generate() -> Self {
        let params = proto::noise_name(proto::SUITES[0])
            .parse()
            .expect("noise name");
        let kp = snow::Builder::new(params)
            .generate_keypair()
            .expect("generate Curve25519 keypair");
        Self {
            secret: kp.private.as_slice().try_into().expect("32-byte key"),
            public: kp.public.as_slice().try_into().expect("32-byte key"),
        }
    }

    /// The identity kept in `path`, created (readable by the owner only)
    /// if the file does not exist.
    pub fn load_or_create(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let mut lines = text.lines().map(str::trim);
                let (Some(s), Some(p)) = (lines.next(), lines.next()) else {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "bad key file"));
                };
                match (proto::key_from_b64url(s), proto::key_from_b64url(p)) {
                    (Some(secret), Some(public)) => Ok(Self { secret, public }),
                    _ => Err(io::Error::new(io::ErrorKind::InvalidData, "bad key file")),
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let id = Self::generate();
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                let mut opts = std::fs::OpenOptions::new();
                opts.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    opts.mode(0o600);
                }
                use std::io::Write;
                let mut f = opts.open(path)?;
                writeln!(
                    f,
                    "{}\n{}",
                    proto::b64url(&id.secret),
                    proto::b64url(&id.public)
                )?;
                Ok(id)
            }
            Err(e) => Err(e),
        }
    }

    /// The `server_id`: the public key, base64url.
    pub fn id(&self) -> String {
        proto::b64url(&self.public)
    }
}

/// What the engine asks of a player's connection.
enum Cmd {
    /// Approve (or withdraw approval of) unpaired playback.
    Approve(bool),
    /// One chunk of the speaker's channel, due at `pts_ns` (engine clock).
    Audio {
        pts_ns: i64,
        rate: u32,
        samples: Vec<f32>,
    },
    /// Drop what was sent: the stream ends.
    Flush,
}

/// One counted connection (see [`SendspinServer::take_slot`]).
struct Slot(Arc<SendspinServer>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.connections.fetch_sub(1, Ordering::AcqRel);
    }
}

/// WebSocket limits for both directions: nothing a peer sends may exceed
/// the largest Noise message (handshake text is smaller still), so a peer
/// cannot make us buffer tungstenite's default of 64 MiB.
fn ws_config() -> tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
    tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
        .max_message_size(Some(proto::MAX_NOISE))
        .max_frame_size(Some(proto::MAX_NOISE))
}

/// Upgrade an accepted connection at [`PATH`], for a server or a player:
/// both refuse other paths, and browsers.
pub(crate) async fn accept_ws(
    stream: TcpStream,
) -> Result<WebSocketStream<TcpStream>, SessionError> {
    // The error type is tungstenite's callback signature.
    #[allow(clippy::result_large_err)]
    let check = |req: &Request, resp: Response| -> Result<Response, ErrorResponse> {
        let refuse = |code: StatusCode| {
            let mut r = ErrorResponse::new(None);
            *r.status_mut() = code;
            Err(r)
        };
        if req.uri().path() != PATH {
            return refuse(StatusCode::NOT_FOUND);
        }
        // Browsers send Origin; the other side never does.
        if req.headers().contains_key("origin") {
            return refuse(StatusCode::FORBIDDEN);
        }
        Ok(resp)
    };
    timeout(async {
        let upgrade =
            tokio_tungstenite::accept_hdr_async_with_config(stream, check, Some(ws_config()));
        Ok(upgrade.await?)
    })
    .await
}

/// One player, known from its connections.
struct Player {
    id: String,
    name: Mutex<String>,
    /// Why it cannot play, if it cannot.
    problem: Mutex<Option<String>>,
    tx: Mutex<Option<(u64, mpsc::Sender<Cmd>)>>,
    /// Open sinks: routing a speaker to the player approves it.
    opens: AtomicUsize,
    /// Lead the player asks for (buffer and output delay), in ns.
    wants_lead_ns: AtomicI64,
    /// Of `SAMPLE_RATES`, those the player lists a producible format at
    /// (known once it has connected).
    rates: Mutex<Vec<u32>>,
}

impl Player {
    fn new(id: &str) -> Self {
        Self {
            id: id.to_string(),
            name: Mutex::new(String::new()),
            problem: Mutex::new(None),
            tx: Mutex::new(None),
            opens: AtomicUsize::new(0),
            wants_lead_ns: AtomicI64::new(0),
            rates: Mutex::new(Vec::new()),
        }
    }

    fn connected(&self) -> bool {
        lock(&self.tx).is_some()
    }

    fn send(&self, cmd: Cmd) -> bool {
        match lock(&self.tx).as_ref() {
            Some((_, tx)) => tx.try_send(cmd).is_ok(),
            None => false,
        }
    }

    fn info(&self) -> SinkInfo {
        sink_info(
            &self.id,
            &lock(&self.name),
            self.connected(),
            lock(&self.problem).as_deref(),
        )
    }
}

fn sink_info(id: &str, name: &str, connected: bool, problem: Option<&str>) -> SinkInfo {
    let short: String = id.chars().take(8).collect();
    let who = if name.is_empty() {
        short.as_str()
    } else {
        name
    };
    let state = match (connected, problem) {
        (false, _) => " (Sendspin, not connected)".to_string(),
        (true, Some(p)) => format!(" (Sendspin, {p})"),
        (true, None) => " (Sendspin)".to_string(),
    };
    SinkInfo {
        id: format!("{PREFIX}{id}"),
        name: format!("{who}{state}"),
        kind: SinkKind::Sendspin,
        channels: 1,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: 1,
            sample_rates: SAMPLE_RATES.to_vec(),
            stereo_zone: false,
        },
        // Players follow the server clock through the protocol's time sync.
        clock_domain: "sendspin".to_string(),
        is_default: false,
        codec: None,
        local: None,
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SessionError {
    #[error("websocket: {0}")]
    Ws(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("noise: {0}")]
    Noise(#[from] snow::Error),
    #[error("timed out")]
    Timeout,
    #[error("closed")]
    Closed,
    #[error("protocol error: {0}")]
    Protocol(String),
}

pub(crate) fn protocol(msg: impl Into<String>) -> SessionError {
    SessionError::Protocol(msg.into())
}

/// Hands out Sendspin players as sinks.
pub struct SendspinServer {
    clock: Arc<dyn Clock>,
    identity: Identity,
    name: String,
    group_id: String,
    players: Mutex<HashMap<String, Arc<Player>>>,
    connections: AtomicUsize,
    next_conn: AtomicU64,
    /// Close a session that sends nothing, not even a Pong, for this long,
    /// in ms. A session quiet for a third of it is pinged.
    idle_timeout_ms: AtomicU64,
}

impl SendspinServer {
    /// How long a connection may send nothing before it is closed
    /// (default 30 s).
    pub fn set_idle_timeout(&self, timeout: Duration) {
        self.idle_timeout_ms
            .store(timeout.as_millis().max(1) as u64, Ordering::Release);
    }

    fn idle_timeout(&self) -> Duration {
        Duration::from_millis(self.idle_timeout_ms.load(Ordering::Acquire))
    }
    /// `name` is shown to players (at most 64 bytes are sent).
    pub fn new(clock: Arc<dyn Clock>, identity: Identity, name: &str) -> Arc<Self> {
        let mut name = name.to_string();
        while name.len() > 64 {
            name.pop();
        }
        Arc::new(Self {
            clock,
            identity,
            name,
            group_id: proto::b64url(&rand::random::<[u8; 32]>()),
            players: Mutex::new(HashMap::new()),
            connections: AtomicUsize::new(0),
            idle_timeout_ms: AtomicU64::new(IDLE_TIMEOUT.as_millis() as u64),
            next_conn: AtomicU64::new(1),
        })
    }

    /// Count a connection, if there is room; it is uncounted when the slot
    /// drops.
    fn take_slot(self: &Arc<Self>) -> Option<Slot> {
        if self.connections.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
            self.connections.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Slot(self.clone()))
    }

    pub fn server_id(&self) -> String {
        self.identity.id()
    }

    fn now_us(&self) -> i64 {
        self.clock.now_ns() / 1000
    }

    /// Accept players that connect themselves, until the task is dropped.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) -> io::Result<()> {
        loop {
            let (stream, addr) = match listener.accept().await {
                Ok(c) => c,
                Err(e) => {
                    debug!("sendspin accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            // Counted from accept, so sockets that never upgrade hold a
            // slot too (until the handshake timeout).
            let Some(slot) = self.take_slot() else {
                debug!("refusing sendspin connection from {addr}: too many");
                continue;
            };
            let server = self.clone();
            tokio::spawn(async move {
                let _slot = slot;
                match accept_ws(stream).await {
                    Ok(ws) => {
                        server.run_session(ws, addr).await;
                    }
                    Err(e) => debug!("sendspin upgrade from {addr} failed: {e}"),
                }
            });
        }
    }

    /// Connect to a player at `addr` (its WebSocket endpoint `path`) and
    /// serve it until the connection ends. Returns the player's goodbye
    /// reason, if it gave one.
    pub async fn connect_to(
        self: Arc<Self>,
        addr: SocketAddr,
        path: &str,
    ) -> io::Result<Option<String>> {
        let _slot = self
            .take_slot()
            .ok_or_else(|| io::Error::other("too many sendspin connections"))?;
        let stream = TcpStream::connect(addr).await?;
        let host = match addr.ip() {
            IpAddr::V6(ip) => format!("[{ip}]:{}", addr.port()),
            IpAddr::V4(ip) => format!("{ip}:{}", addr.port()),
        };
        let url = format!("ws://{host}{path}");
        // No Origin header, and redirects are never followed.
        let (ws, _) = tokio::time::timeout(
            HANDSHAKE_TIMEOUT,
            tokio_tungstenite::client_async_with_config(url.as_str(), stream, Some(ws_config())),
        )
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "websocket upgrade timed out"))?
        .map_err(io::Error::other)?;
        Ok(self.run_session(ws, addr).await)
    }

    /// Find players announced over mDNS and keep connected to each, until
    /// the task is dropped.
    pub async fn discover_players(self: Arc<Self>) -> Result<(), mdns_sd::Error> {
        let daemon = mdns_sd::ServiceDaemon::new()?;
        let events = daemon.browse(CLIENT_SERVICE)?;
        let mut running: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
        loop {
            let event = match events.recv_async().await {
                Ok(e) => e,
                Err(_) => return Ok(()),
            };
            match event {
                mdns_sd::ServiceEvent::ServiceResolved(info) => {
                    let full = info.get_fullname().to_string();
                    // This computer's own player would play what it plays.
                    if crate::receiver::sendspin::is_own_player(&full) {
                        continue;
                    }
                    if running.get(&full).is_some_and(|t| !t.is_finished()) {
                        continue;
                    }
                    let path = info.get_property_val_str("path").unwrap_or("").to_string();
                    let Some(addr) = advertised_target(&info, &path) else {
                        debug!("ignoring sendspin player {full}: unusable address or path");
                        continue;
                    };
                    let server = self.clone();
                    running.insert(
                        full.clone(),
                        tokio::spawn(async move { server.keep_connected(addr, path, full).await }),
                    );
                }
                mdns_sd::ServiceEvent::ServiceRemoved(_, full) => {
                    if let Some(t) = running.remove(&full) {
                        t.abort();
                    }
                }
                _ => {}
            }
        }
    }

    /// Reconnect to an announced player after drops, with backoff, unless
    /// it said not to.
    async fn keep_connected(self: Arc<Self>, addr: SocketAddr, path: String, name: String) {
        let mut backoff = Duration::from_secs(1);
        loop {
            match self.clone().connect_to(addr, &path).await {
                Ok(Some(reason)) if !matches!(reason.as_str(), "shutdown" | "restart") => {
                    info!("sendspin player {name} said goodbye ({reason}); not reconnecting");
                    return;
                }
                Ok(_) => backoff = Duration::from_secs(1),
                Err(e) => debug!("cannot reach sendspin player {name} at {addr}: {e}"),
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(60));
        }
    }

    /// The player `id`, remembered.
    fn player(&self, id: &str) -> Arc<Player> {
        lock(&self.players)
            .entry(id.to_string())
            .or_insert_with(|| Arc::new(Player::new(id)))
            .clone()
    }

    /// Players connected now.
    pub fn players(&self) -> Vec<SinkInfo> {
        let mut out: Vec<SinkInfo> = lock(&self.players)
            .values()
            .filter(|p| p.connected())
            .map(|p| p.info())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Describe the sink for player `id`, connected or not.
    pub fn probe(&self, id: &str) -> SinkInfo {
        match lock(&self.players).get(id) {
            Some(p) => p.info(),
            None => sink_info(id, "", false, None),
        }
    }

    /// Open the sink for player `id`. Opening it approves the player for
    /// unpaired playback; dropping the last sink withdraws that.
    /// Why the player cannot be opened at `rate`, if it cannot: the server
    /// streams at 44.1 or 48 kHz, and a connected player may take only one.
    pub fn check_rate(&self, id: &str, rate: u32) -> Result<(), String> {
        if !SAMPLE_RATES.contains(&rate) {
            return Err(format!("Sendspin streams at 44.1 or 48 kHz, not {rate} Hz"));
        }
        let player = self.player(id);
        let rates = lock(&player.rates).clone();
        if player.connected() && !rates.is_empty() && !rates.contains(&rate) {
            return Err(format!(
                "player {} takes {} Hz, not {rate} Hz",
                lock(&player.name),
                rates[0]
            ));
        }
        Ok(())
    }

    pub fn open(&self, id: &str, sample_rate: u32) -> SendspinSink {
        let player = self.player(id);
        if player.opens.fetch_add(1, Ordering::AcqRel) == 0 {
            player.send(Cmd::Approve(true));
        }
        let epoch = Arc::new(AtomicU64::new(0));
        let on_flush = {
            let (player, epoch) = (player.clone(), epoch.clone());
            Box::new(move || {
                epoch.fetch_add(1, Ordering::AcqRel);
                player.send(Cmd::Flush);
            })
        };
        let paced = PacedOutput::start(
            "audio-ninja-sendspin-sink",
            self.clock.clone(),
            sample_rate,
            on_flush,
        );
        SendspinSink {
            info: player.info(),
            rate: sample_rate,
            player,
            paced,
            epoch,
            seen_epoch: 0,
            pending: Vec::new(),
            pending_pts: 0,
            chunk_frames: (sample_rate as i64 * CHUNK_NS / 1_000_000_000) as usize,
        }
    }

    async fn run_session<S>(
        self: Arc<Self>,
        ws: WebSocketStream<S>,
        addr: SocketAddr,
    ) -> Option<String>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let result = self.session(ws).await;
        match result {
            Ok(reason) => reason,
            Err(e) => {
                debug!("sendspin connection {addr} ended: {e}");
                None
            }
        }
    }

    /// One connection, from `client/init` to the end.
    async fn session<S>(
        self: &Arc<Self>,
        mut ws: WebSocketStream<S>,
    ) -> Result<Option<String>, SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        // Cleartext init exchange.
        let init_bytes = timeout(next_text(&mut ws)).await?;
        let init = match proto::parse_client_init(&init_bytes) {
            Ok(i) => i,
            Err(e) => {
                let msg = proto::envelope("server/error", json!({ "reason": e.reason() }));
                let _ = ws.send(Message::text(msg)).await;
                let _ = ws.close(None).await;
                return Err(protocol(format!("client/init refused: {}", e.reason())));
            }
        };
        let server_init = proto::envelope(
            "server/init",
            json!({ "server_id": self.identity.id(), "version": 1 }),
        );
        let mut prologue = init_bytes.clone();
        prologue.extend_from_slice(server_init.as_bytes());

        // Noise KKpsk2, server as initiator, Sentinel PSK.
        let params = proto::noise_name(init.suite).parse()?;
        let mut hs = snow::Builder::new(params)
            .local_private_key(&self.identity.secret)?
            .remote_public_key(&init.client_key)?
            .prologue(&prologue)?
            .psk(2, &proto::SENTINEL_PSK)?
            .build_initiator()?;
        let payload = json!({ "psk_id": proto::SENTINEL_PSK_ID, "psk_category": "sn" }).to_string();
        let mut buf = vec![0u8; proto::MAX_NOISE];
        let n = hs.write_message(payload.as_bytes(), &mut buf)?;
        let msg1 = proto::envelope(
            "noise/handshake",
            json!({ "data": proto::b64url(&buf[..n]) }),
        );
        ws.send(Message::text(server_init)).await?;
        ws.send(Message::text(msg1)).await?;

        let reply = timeout(next_text(&mut ws)).await?;
        let reply: Value =
            serde_json::from_slice(&reply).map_err(|_| protocol("bad noise message 2"))?;
        if reply["type"] != "noise/handshake" {
            return Err(protocol("expected noise/handshake"));
        }
        let data = reply["payload"]["data"]
            .as_str()
            .and_then(proto::from_b64url)
            .ok_or_else(|| protocol("bad noise data"))?;
        let mut plain = vec![0u8; proto::MAX_NOISE];
        let n = hs.read_message(&data, &mut plain)?;
        if &plain[..n] != b"{}" {
            return Err(protocol("noise message 2 payload is not {}"));
        }
        let mut chan = Channel::new(self.clock.clone(), hs.into_transport_mode()?);

        // Encrypted hello exchange.
        chan.send_json(&mut ws, "server/hello", json!({ "name": self.name }))
            .await?;
        let hello = loop {
            let (kind, body) = timeout(chan.recv(&mut ws)).await?;
            if kind != proto::MSG_JSON {
                continue;
            }
            let v: Value = serde_json::from_slice(&body).map_err(|_| protocol("bad JSON"))?;
            match v["type"].as_str() {
                Some("client/hello") => break v["payload"].clone(),
                Some("client/goodbye") => return Ok(goodbye_reason(&v)),
                _ => return Err(protocol("expected client/hello")),
            }
        };
        let hello = Hello::parse(&hello)?;

        // Register: a newer connection for the same player replaces older ones.
        let player = self.player(&init.client_id);
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let (tx, mut rx) = mpsc::channel(QUEUE_LEN);
        *lock(&player.name) = hello.name.clone();
        *lock(&player.rates) = SAMPLE_RATES
            .into_iter()
            .filter(|&r| hello.formats.iter().any(|f| proto::producible(f, r)))
            .collect();
        *lock(&player.tx) = Some((conn, tx));
        info!(
            "sendspin player {} ({}) connected",
            hello.name, init.client_id
        );

        let mut s = Session {
            hello,
            approved: player.opens.load(Ordering::Acquire) > 0,
            activated: None,
            available: false,
            player_state: None,
            stream: None,
            flac: None,
            outstanding: VecDeque::new(),
            outstanding_bytes: 0,
            pcm: Vec::new(),
        };
        *lock(&player.problem) = s.problem();
        let result = self
            .drive(&mut ws, &mut chan, &mut s, &player, &mut rx)
            .await;

        {
            let mut tx = lock(&player.tx);
            if tx.as_ref().is_some_and(|(c, _)| *c == conn) {
                *tx = None;
            }
        }
        if player.opens.load(Ordering::Acquire) == 0 && !player.connected() {
            lock(&self.players).remove(&player.id);
        }
        info!("sendspin player {} disconnected", s.hello.name);
        let _ = ws.close(None).await;
        result
    }

    /// The connection's main loop.
    async fn drive<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        chan: &mut Channel,
        s: &mut Session,
        player: &Player,
        rx: &mut mpsc::Receiver<Cmd>,
    ) -> Result<Option<String>, SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        self.activate(ws, chan, s).await?;
        chan.send_json(ws, "group/update", self.group_update(false))
            .await?;
        let idle = self.idle_timeout();
        let mut ping = tokio::time::interval(idle / 3);
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    // Only a quiet session is pinged: a working player
                    // sends time-sync bursts at least every 10 s.
                    let quiet = chan.last_heard.elapsed();
                    if quiet > idle {
                        return Err(SessionError::Timeout);
                    }
                    if quiet >= idle / 3 {
                        ws.send(Message::Ping(Default::default())).await?;
                    }
                }
                msg = chan.recv(ws) => {
                    let received = self.now_us();
                    let (kind, body) = msg?;
                    if kind != proto::MSG_JSON {
                        continue; // binary types of roles we never activate
                    }
                    let v: Value = serde_json::from_slice(&body).map_err(|_| protocol("bad JSON"))?;
                    let payload = &v["payload"];
                    match v["type"].as_str() {
                        Some("client/time") => {
                            let t1 = payload["client_transmitted"].as_i64()
                                .ok_or_else(|| protocol("client/time without client_transmitted"))?;
                            let p = json!({
                                "client_transmitted": t1,
                                "server_received": received,
                                "server_transmitted": 0,
                            });
                            chan.send_json(ws, "server/time", p).await?;
                        }
                        Some("client/state") => {
                            s.available = payload["available"].as_bool()
                                .ok_or_else(|| protocol("client/state without available"))?;
                            if s.activated == Some(true) {
                                if let Some(p) = payload.get("player") {
                                    let state = PlayerState::parse(p);
                                    let wants = state.wanted_lead_ns();
                                    player.wants_lead_ns.store(wants, Ordering::Release);
                                    *lock(&player.problem) = (state.min_lead_us() * 1000 + LEAD_MARGIN_NS > MAX_LEAD_NS)
                                        .then(|| format!(
                                            "needs {} ms of buffer, more than the {} ms Audio Ninja sends ahead",
                                            state.min_lead_us() / 1000,
                                            MAX_LEAD_NS / 1_000_000
                                        ))
                                        .or_else(|| s.problem());
                                    s.player_state = Some(state);
                                }
                            }
                            if !s.available && s.stream.is_some() {
                                self.end_stream(ws, chan, s).await?;
                            }
                        }
                        Some("client/goodbye") => return Ok(goodbye_reason(&v)),
                        _ => {} // ignored: unknown or for inactive roles
                    }
                }
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else {
                        return Err(SessionError::Closed); // replaced by a newer connection
                    };
                    match cmd {
                        Cmd::Approve(yes) => {
                            s.approved = yes;
                            *lock(&player.problem) = s.problem();
                            self.activate(ws, chan, s).await?;
                        }
                        Cmd::Flush => {
                            if s.stream.is_some() {
                                self.end_stream(ws, chan, s).await?;
                            }
                        }
                        Cmd::Audio { pts_ns, rate, samples } => {
                            self.play(ws, chan, s, player, pts_ns, rate, &samples).await?;
                        }
                    }
                }
            }
        }
    }

    /// Send `server/activate` if the activation should change.
    async fn activate<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        chan: &mut Channel,
        s: &mut Session,
    ) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let want = s.can_play();
        if s.activated == Some(want) {
            return Ok(());
        }
        if !want && s.stream.is_some() {
            self.end_stream(ws, chan, s).await?;
        }
        let p = if want {
            json!({ "activities": ["playback"], "active_roles": ["player@v1"] })
        } else {
            json!({ "activities": [], "active_roles": [] })
        };
        chan.send_json(ws, "server/activate", p).await?;
        if !want {
            s.player_state = None;
        }
        s.activated = Some(want);
        Ok(())
    }

    fn group_update(&self, playing: bool) -> Value {
        json!({
            "playback_state": if playing { "playing" } else { "stopped" },
            "group_id": self.group_id,
            "group_name": self.name,
        })
    }

    async fn end_stream<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        chan: &mut Channel,
        s: &mut Session,
    ) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        chan.send_json(ws, "stream/end", json!({ "roles": ["player"] }))
            .await?;
        s.stream = None;
        s.flac = None;
        s.outstanding.clear();
        s.outstanding_bytes = 0;
        chan.send_json(ws, "group/update", self.group_update(false))
            .await
    }

    /// Send one chunk, starting the stream first if needed.
    #[allow(clippy::too_many_arguments)]
    async fn play<S>(
        &self,
        ws: &mut WebSocketStream<S>,
        chan: &mut Channel,
        s: &mut Session,
        player: &Player,
        pts_ns: i64,
        rate: u32,
        samples: &[f32],
    ) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        if s.activated != Some(true) || !s.available {
            return Ok(());
        }
        let Some(state) = s.player_state.clone() else {
            return Ok(()); // no binary data before the player's state
        };
        if s.stream.as_ref().is_some_and(|f| f.sample_rate != rate) {
            self.end_stream(ws, chan, s).await?;
        }
        if s.stream.is_none() && pts_ns / 1000 - self.now_us() < state.min_lead_us() {
            // The first chunk of a stream must give the player its minimum
            // buffer; start on a later one.
            return Ok(());
        }
        if s.stream.is_none() {
            let Some(format) = proto::choose_format(&s.hello.formats, state.format.as_ref(), rate)
            else {
                let problem = format!("no PCM or FLAC format at {rate} Hz");
                if lock(&player.problem).as_deref() != Some(problem.as_str()) {
                    warn!("sendspin player {}: {problem}", s.hello.name);
                    *lock(&player.problem) = Some(problem);
                }
                return Ok(());
            };
            let mut player_obj = json!({
                "codec": format.codec,
                "sample_rate": format.sample_rate,
                "channels": format.channels,
                "bit_depth": format.bit_depth,
            });
            s.flac = None;
            if format.codec == "flac" {
                let enc = crate::flac::FlacEncoder::new(
                    format.sample_rate,
                    format.channels as usize,
                    format.bit_depth,
                );
                // Chunks are at most CHUNK_NS long.
                let max_block = (format.sample_rate as i64 * CHUNK_NS / 1_000_000_000) as u16;
                let header = enc.header(crate::flac::MIN_BLOCK as u16, max_block);
                player_obj["codec_header"] = json!(proto::b64std(&header));
                s.flac = Some(enc);
            }
            let p = json!({ "server_transmitted": 0, "player": player_obj });
            chan.send_json(ws, "stream/start", p).await?;
            chan.send_json(ws, "group/update", self.group_update(true))
                .await?;
            s.stream = Some(format);
        }
        let format = s.stream.clone().expect("stream");

        // Buffer accounting: chunks count until they have played out.
        let now = self.now_us();
        let delay_us = state.output_delay_ms as i64 * 1000;
        while s
            .outstanding
            .front()
            .is_some_and(|(end, _)| end - delay_us <= now)
        {
            let (_, bytes) = s.outstanding.pop_front().expect("front");
            s.outstanding_bytes -= bytes;
        }
        s.pcm.clear();
        if let Some(enc) = s.flac.as_mut() {
            if samples.len() < crate::flac::MIN_BLOCK {
                // FLAC allows shorter blocks only at a stream's end.
                return Ok(());
            }
            let scale = ((1i64 << (format.bit_depth - 1)) - 1) as f32;
            let ch = format.channels as usize;
            let mut ints = Vec::with_capacity(samples.len() * ch);
            for &x in samples {
                let v = (x.clamp(-1.0, 1.0) * scale).round() as i32;
                ints.extend(std::iter::repeat_n(v, ch));
            }
            s.pcm = enc.encode_frame(&ints);
        } else {
            proto::encode_pcm(samples, format.channels, format.bit_depth, &mut s.pcm);
        }
        let size = (proto::AUDIO_HEADER + s.pcm.len()) as u64;
        if s.outstanding_bytes + size > s.hello.buffer_capacity {
            debug!(
                "sendspin player {}: buffer full, chunk dropped",
                s.hello.name
            );
            return Ok(());
        }
        let ts = pts_ns / 1000;
        let end = ts + frames_to_ns(samples.len() as u64, rate) / 1000;
        s.outstanding.push_back((end, size));
        s.outstanding_bytes += size;
        let now = self.now_us();
        chan.send(ws, &proto::audio_chunk(ts, ts - now, &s.pcm))
            .await
    }
}

/// Decrypted, reassembled messages over a WebSocket.
pub(crate) struct Channel {
    clock: Arc<dyn Clock>,
    pub(crate) noise: snow::TransportState,
    buf: Vec<u8>,
    reassembler: proto::Reassembler,
    /// When the peer last sent anything, control frames included.
    pub(crate) last_heard: tokio::time::Instant,
}

impl Channel {
    pub(crate) fn new(clock: Arc<dyn Clock>, noise: snow::TransportState) -> Self {
        Self {
            clock,
            noise,
            buf: vec![0; proto::MAX_NOISE],
            reassembler: proto::Reassembler::new(1 << 20),
            last_heard: tokio::time::Instant::now(),
        }
    }

    async fn send<S>(
        &mut self,
        ws: &mut WebSocketStream<S>,
        plain: &[u8],
    ) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        if plain.len() + proto::TAG_LEN > proto::MAX_NOISE {
            return Err(protocol("message too large to send unfragmented"));
        }
        let n = self.noise.write_message(plain, &mut self.buf)?;
        ws.send(Message::binary(self.buf[..n].to_vec())).await?;
        Ok(())
    }

    /// Send a JSON message. A `server_transmitted` field is stamped now,
    /// immediately before encryption.
    pub(crate) async fn send_json<S>(
        &mut self,
        ws: &mut WebSocketStream<S>,
        kind: &str,
        mut payload: Value,
    ) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        if let Some(t) = payload.get_mut("server_transmitted") {
            *t = json!(self.clock.now_ns() / 1000);
        }
        let mut plain = vec![proto::MSG_JSON];
        plain.extend_from_slice(proto::envelope(kind, payload).as_bytes());
        self.send(ws, &plain).await
    }

    /// The next complete message: (type, body).
    pub(crate) async fn recv<S>(
        &mut self,
        ws: &mut WebSocketStream<S>,
    ) -> Result<(u8, Vec<u8>), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        loop {
            let msg = ws.next().await.ok_or(SessionError::Closed)??;
            self.last_heard = tokio::time::Instant::now();
            let data = match msg {
                Message::Binary(b) => b,
                Message::Text(_) => return Err(protocol("cleartext message in transport mode")),
                Message::Close(_) => return Err(SessionError::Closed),
                _ => continue, // ping/pong
            };
            if data.len() > proto::MAX_NOISE {
                return Err(protocol("transport message too large"));
            }
            let mut plain = vec![0u8; data.len()];
            let n = self.noise.read_message(&data, &mut plain)?;
            match self.reassembler.push(&plain[..n]).map_err(protocol)? {
                Some(msg) => return Ok(msg),
                None => continue,
            }
        }
    }
}

/// What a player said about itself in `client/hello`.
struct Hello {
    name: String,
    player: bool,
    formats: Vec<Format>,
    buffer_capacity: u64,
    unpaired_access: bool,
}

impl Hello {
    fn parse(p: &Value) -> Result<Self, SessionError> {
        let name = p["name"]
            .as_str()
            .ok_or_else(|| protocol("client/hello without name"))?;
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>()
            .chars()
            .take(64)
            .collect();
        let roles: Vec<&str> = p["supported_roles"]
            .as_array()
            .ok_or_else(|| protocol("client/hello without supported_roles"))?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let support = &p["player@v1_support"];
        let player = roles.contains(&"player@v1") && support.is_object();
        let formats = support["supported_formats"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| serde_json::from_value::<Format>(f.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            name,
            player,
            formats,
            buffer_capacity: support["buffer_capacity"].as_u64().unwrap_or(0),
            unpaired_access: p["unpaired_access"]["enabled"].as_bool().unwrap_or(false),
        })
    }
}

#[derive(Clone, Debug, Default)]
struct PlayerState {
    output_delay_ms: u32,
    min_buffer_ms: u32,
    required_lead_time_ms: u32,
    format: Option<Format>,
}

impl PlayerState {
    fn parse(p: &Value) -> Self {
        let ms = |k: &str| p[k].as_u64().unwrap_or(0).min(5000) as u32;
        Self {
            output_delay_ms: ms("output_delay_ms"),
            min_buffer_ms: ms("min_buffer_ms"),
            required_lead_time_ms: ms("required_lead_time_ms"),
            format: serde_json::from_value(p["format"].clone()).ok(),
        }
    }

    /// The least send-ahead for a stream's first chunk (a MUST):
    /// `min_buffer_ms + output_delay_ms`.
    fn min_lead_us(&self) -> i64 {
        (self.min_buffer_ms as i64 + self.output_delay_ms as i64) * 1000
    }

    /// The lead to aim for: also covering the start-up hint (audio here is
    /// buffered, so the longer lead adds no latency a live source would feel).
    fn wanted_lead_ns(&self) -> i64 {
        (self.min_buffer_ms.max(self.required_lead_time_ms) as i64 + self.output_delay_ms as i64)
            * 1_000_000
    }
}

struct Session {
    hello: Hello,
    approved: bool,
    /// What the last `server/activate` declared (playback or not).
    activated: Option<bool>,
    available: bool,
    player_state: Option<PlayerState>,
    stream: Option<Format>,
    /// The stream's encoder when it is FLAC.
    flac: Option<crate::flac::FlacEncoder>,
    /// Sent chunks not yet played out: (end µs, bytes).
    outstanding: VecDeque<(i64, u64)>,
    outstanding_bytes: u64,
    pcm: Vec<u8>,
}

impl Session {
    fn can_play(&self) -> bool {
        self.approved && self.hello.unpaired_access && self.hello.player && self.has_format()
    }

    /// Whether the player lists any format the server produces, at any
    /// rate the engine runs at.
    fn has_format(&self) -> bool {
        self.hello
            .formats
            .iter()
            .any(|f| SAMPLE_RATES.iter().any(|&r| proto::producible(f, r)))
    }

    fn problem(&self) -> Option<String> {
        if !self.hello.player {
            Some("not a player".into())
        } else if !self.has_format() {
            Some("lists no format Audio Ninja produces (PCM or FLAC, 44.1 or 48 kHz)".into())
        } else if self.approved && !self.hello.unpaired_access {
            Some("needs pairing, which Audio Ninja does not support yet".into())
        } else {
            None
        }
    }
}

fn goodbye_reason(v: &Value) -> Option<String> {
    v["payload"]["reason"].as_str().map(str::to_string)
}

pub(crate) async fn timeout<T>(
    f: impl std::future::Future<Output = Result<T, SessionError>>,
) -> Result<T, SessionError> {
    tokio::time::timeout(HANDSHAKE_TIMEOUT, f)
        .await
        .map_err(|_| SessionError::Timeout)?
}

/// The next cleartext (text) message.
pub(crate) async fn next_text<S>(ws: &mut WebSocketStream<S>) -> Result<Vec<u8>, SessionError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    loop {
        match ws.next().await.ok_or(SessionError::Closed)?? {
            Message::Text(t) => {
                if t.len() > proto::MAX_CLEARTEXT {
                    return Err(protocol("cleartext message too large"));
                }
                return Ok(t.as_bytes().to_vec());
            }
            Message::Binary(_) => return Err(protocol("binary message during handshake")),
            Message::Close(_) => return Err(SessionError::Closed),
            _ => continue,
        }
    }
}

/// A usable address for an announced player: not loopback or unspecified
/// (also as IPv4-mapped IPv6), with a valid absolute path.
fn advertised_target(info: &mdns_sd::ServiceInfo, path: &str) -> Option<SocketAddr> {
    if !valid_path(path) {
        return None;
    }
    let mut addrs: Vec<IpAddr> = info
        .get_addresses()
        .iter()
        .copied()
        .filter(|ip| usable_ip(*ip))
        .collect();
    addrs.sort_by_key(|a| !a.is_ipv4());
    addrs
        .first()
        .map(|ip| SocketAddr::new(*ip, info.get_port()))
}

fn usable_ip(ip: IpAddr) -> bool {
    let ip = match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    };
    !ip.is_loopback() && !ip.is_unspecified()
}

/// RFC 3986 `path-absolute`: `/` and, unless empty, a segment that is not
/// empty, then any segments; characters are pchars or percent-encodings.
fn valid_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    if rest.starts_with('/') {
        return false;
    }
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'%' {
            if !(b.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
            {
                return false;
            }
            i += 3;
            continue;
        }
        let ok = c.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/".contains(&c);
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}

static SERVER: OnceLock<Arc<SendspinServer>> = OnceLock::new();

/// Make `server` the one `sendspin:` sink ids refer to. Only the first call
/// takes effect; later servers are handed back.
pub fn install(server: Arc<SendspinServer>) -> Result<(), Arc<SendspinServer>> {
    SERVER.set(server)
}

/// The installed server, if the Sendspin server is on.
pub fn installed() -> Option<&'static Arc<SendspinServer>> {
    SERVER.get()
}

/// Announces the server as `_sendspin-server._tcp` for players that
/// connect themselves. Stops when dropped.
pub struct Advertisement {
    daemon: mdns_sd::ServiceDaemon,
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

pub fn advertise(port: u16, instance: &str) -> Result<Advertisement, mdns_sd::Error> {
    let host: String = instance
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let daemon = mdns_sd::ServiceDaemon::new()?;
    let props = HashMap::from([
        ("path".to_string(), PATH.to_string()),
        ("name".to_string(), instance.to_string()),
    ]);
    let service = mdns_sd::ServiceInfo::new(
        SERVER_SERVICE,
        instance,
        &format!("{host}.local."),
        "",
        port,
        Some(props),
    )?
    .enable_addr_auto();
    daemon.register(service)?;
    Ok(Advertisement { daemon })
}

/// A one-channel sink streaming to one Sendspin player.
pub struct SendspinSink {
    info: SinkInfo,
    rate: u32,
    player: Arc<Player>,
    paced: PacedOutput,
    /// Bumped by flushes; audio gathered before one is dropped.
    epoch: Arc<AtomicU64>,
    seen_epoch: u64,
    pending: Vec<f32>,
    pending_pts: i64,
    chunk_frames: usize,
}

impl SendspinSink {
    /// Whether the player is connected now.
    pub fn connected(&self) -> bool {
        self.player.connected()
    }

    fn send_chunk(&mut self, frames: usize) {
        let samples: Vec<f32> = self.pending.drain(..frames).collect();
        let cmd = Cmd::Audio {
            pts_ns: self.pending_pts,
            rate: self.rate,
            samples,
        };
        if self.player.connected() && !self.player.send(cmd) {
            self.paced
                .shared()
                .device_errors
                .fetch_add(1, Ordering::Relaxed);
        }
        self.pending_pts += frames_to_ns(frames as u64, self.rate);
    }
}

impl SpeakerSink for SendspinSink {
    fn info(&self) -> &SinkInfo {
        &self.info
    }
    fn sample_rate(&self) -> u32 {
        self.rate
    }
    fn shared(&self) -> &Arc<SinkShared> {
        self.paced.shared()
    }
    fn queued_frames(&self) -> usize {
        self.paced.queued_frames()
    }
    fn free_frames(&self) -> usize {
        (self.rate as usize).saturating_sub(self.queued_frames())
    }

    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        let pts = self.paced.next_pts(LEAD_NS);
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let epoch = self.epoch.load(Ordering::Acquire);
        if epoch != self.seen_epoch {
            self.seen_epoch = epoch;
            self.pending.clear();
        }
        // Audio that does not follow on starts a new chunk.
        let expected = self.pending_pts + frames_to_ns(self.pending.len() as u64, self.rate);
        if !self.pending.is_empty() && (pts_ns - expected).abs() > 1_000_000 {
            let n = self.pending.len();
            self.send_chunk(n);
        }
        if self.pending.is_empty() {
            self.pending_pts = pts_ns;
        }
        self.pending.extend_from_slice(samples);
        while self.pending.len() >= self.chunk_frames {
            self.send_chunk(self.chunk_frames);
        }
        self.paced.wrote(pts_ns, samples.len() as u64);
        samples.len()
    }

    fn lead_ns(&self) -> i64 {
        let wants = self.player.wants_lead_ns.load(Ordering::Acquire) + LEAD_MARGIN_NS;
        wants.clamp(LEAD_NS, MAX_LEAD_NS)
    }
}

impl Drop for SendspinSink {
    fn drop(&mut self) {
        if self.player.opens.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.player.send(Cmd::Approve(false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn test_sentinel_constants_match_the_spec() {
        let psk: [u8; 32] = Sha256::digest(b"sendspin-sentinel-psk-v1").into();
        assert_eq!(psk, proto::SENTINEL_PSK);
        assert_eq!(proto::psk_id(&psk), proto::SENTINEL_PSK_ID);
        let id = proto::from_b64url(proto::SENTINEL_PSK_ID).unwrap();
        assert_eq!(id[..4], [0x18, 0x5b, 0x15, 0xf6], "spec hex 0x185b15f6...");
    }

    #[test]
    fn test_client_init_checks_version_then_suite() {
        let key = proto::b64url(&[7u8; 32]);
        let init = |v: &str, suite: &str, id: &str| {
            format!(
                r#"{{"type":"client/init","payload":{{"client_id":"{id}","version":{v},"suite":"{suite}"}}}}"#
            )
        };
        let ok =
            proto::parse_client_init(init("1", "25519_AESGCM_SHA256", &key).as_bytes()).unwrap();
        assert_eq!(ok.client_key, [7u8; 32]);
        assert_eq!(ok.suite, "25519_AESGCM_SHA256");
        assert!(
            proto::parse_client_init(init("1.0", "25519_ChaChaPoly_SHA256", &key).as_bytes())
                .is_ok()
        );
        assert_eq!(
            proto::parse_client_init(init("2", "nope", "x").as_bytes()),
            Err(proto::InitError::UnsupportedVersion)
        );
        assert_eq!(
            proto::parse_client_init(init("1", "25519_ChaChaPoly_BLAKE2s", &key).as_bytes()),
            Err(proto::InitError::UnsupportedSuite)
        );
        assert_eq!(
            proto::parse_client_init(init("1", "25519_AESGCM_SHA256", "short").as_bytes()),
            Err(proto::InitError::Malformed)
        );
        assert_eq!(
            proto::parse_client_init(b"not json"),
            Err(proto::InitError::Malformed)
        );
    }

    #[test]
    fn test_choose_format() {
        let f = |codec: &str, ch, rate, bits| Format {
            codec: codec.into(),
            channels: ch,
            sample_rate: rate,
            bit_depth: bits,
        };
        let list = vec![
            f("flac", 2, 48_000, 24),
            f("pcm", 2, 48_000, 16),
            f("pcm", 1, 48_000, 16),
            f("pcm", 2, 44_100, 16),
        ];
        // The first listed format the server produces.
        assert_eq!(
            proto::choose_format(&list, None, 48_000),
            Some(f("flac", 2, 48_000, 24))
        );
        let pref = f("pcm", 2, 48_000, 16);
        assert_eq!(proto::choose_format(&list, Some(&pref), 48_000), Some(pref));
        // A preference that is not listed counts as absent.
        let odd = f("pcm", 2, 48_000, 24);
        assert_eq!(
            proto::choose_format(&list, Some(&odd), 48_000),
            Some(f("flac", 2, 48_000, 24))
        );
        assert_eq!(
            proto::choose_format(&list, None, 44_100),
            Some(f("pcm", 2, 44_100, 16))
        );
        assert_eq!(proto::choose_format(&list, None, 96_000), None);
        assert_eq!(
            proto::choose_format(
                &[f("opus", 2, 48_000, 16), f("flac", 1, 48_000, 32)],
                None,
                48_000
            ),
            None,
            "neither Opus nor 32-bit is produced"
        );
    }

    #[test]
    fn test_pcm_and_chunk_layout() {
        let mut out = Vec::new();
        proto::encode_pcm(&[0.5, -1.0], 2, 16, &mut out);
        assert_eq!(out, [0x00, 0x40, 0x00, 0x40, 0x01, 0x80, 0x01, 0x80]);
        out.clear();
        proto::encode_pcm(&[1.0], 1, 24, &mut out);
        assert_eq!(out, [0xff, 0xff, 0x7f]);
        let c = proto::audio_chunk(-2, 5_000_000_000, &[9]);
        assert_eq!(c[0], 4);
        assert_eq!(&c[1..9], &(-2i64).to_be_bytes());
        assert_eq!(&c[9..13], &u32::MAX.to_be_bytes(), "saturates");
        assert_eq!(c[13], 9);
        assert_eq!(&proto::audio_chunk(0, -5, &[])[9..13], &[0, 0, 0, 0]);
    }

    #[test]
    fn test_reassembly_rules() {
        let mut r = proto::Reassembler::new(10);
        assert_eq!(r.push(&[0, b'{']).unwrap(), Some((0, vec![b'{'])));
        assert_eq!(r.push(&[1, 0b10, 4, 1, 2]).unwrap(), None);
        assert!(r.push(&[0, 1]).is_err(), "other message mid-fragment");
        let mut r = proto::Reassembler::new(10);
        r.push(&[1, 0b10, 4, 1, 2]).unwrap();
        assert_eq!(r.push(&[1, 0b01, 3]).unwrap(), Some((4, vec![1, 2, 3])));
        assert!(r.push(&[1, 0b01, 3]).is_err(), "no first fragment");
        assert!(r.push(&[1, 0b110, 4]).is_err(), "reserved bit");
        assert!(r.push(&[1, 0b10, 1]).is_err(), "orig type 1");
        assert!(r.push(&[]).is_err(), "empty");
        let mut r = proto::Reassembler::new(3);
        r.push(&[1, 0b10, 4, 1, 2]).unwrap();
        assert!(r.push(&[1, 0, 3, 4]).is_err(), "over the limit");
    }

    #[test]
    fn test_advertised_addresses_and_paths() {
        assert!(!usable_ip("127.0.0.1".parse().unwrap()));
        assert!(!usable_ip("::".parse().unwrap()));
        assert!(!usable_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(usable_ip("192.168.1.5".parse().unwrap()));
        assert!(valid_path("/sendspin"));
        assert!(valid_path("/"));
        assert!(valid_path("/a%20b/c"));
        assert!(!valid_path("sendspin"));
        assert!(!valid_path("//evil"));
        assert!(!valid_path("/a b"));
        assert!(!valid_path("/a%2"));
    }

    #[test]
    fn test_identity_persists() {
        let dir = std::env::temp_dir().join(format!("an-sendspin-{}", rand::random::<u64>()));
        let path = dir.join("key");
        let a = Identity::load_or_create(&path).unwrap();
        let b = Identity::load_or_create(&path).unwrap();
        assert_eq!(a.id(), b.id());
        assert_eq!(a.id().len(), 43);
        assert_ne!(Identity::generate().id(), a.id());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
