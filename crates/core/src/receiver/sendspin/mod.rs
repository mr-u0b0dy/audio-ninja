// SPDX-License-Identifier: Apache-2.0

//! A Sendspin player: servers such as Music Assistant find it, connect to
//! it and play to it, in step with their other players.
//!
//! The other side of [`crate::sink::sendspin`], and written like it from
//! the Sendspin specification text (Community Specification License 1.0),
//! core version 1. Its core messages, encryption and time filter are here
//! with the `player@v1`, `metadata@v1` and `artwork@v1` ([`covers`]) roles:
//!
//! - **Server-initiated connections**: the player listens at [`PATH`], is
//!   announced as [`crate::sink::sendspin::CLIENT_SERVICE`], and admits one
//!   server at a time ([`admission`]).
//! - **Pairing** ([`pairing`]) with a token or a code that the player shows.
//!   Whether servers that are not paired may play too is a setting
//!   ([`Player::set_unpaired_access`]); like the senders of the other
//!   receivers, they may unless it is turned off.
//! - 48 kHz stereo as FLAC, PCM or Opus. The player asks for one rate, as
//!   the specification suggests when a change of rate would leave a gap.
//! - Volume and mute, and what is playing, with its cover.

pub mod admission;
pub mod covers;
pub mod filter;
pub mod pairing;
mod veil;

use std::collections::{BTreeSet, HashMap};
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::SinkExt;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::WebSocketStream;
use tracing::{debug, info};

use super::announce::{Announcement, Service};
use super::synced::chunks::{self, Codec, PcmLayout, StreamFormat, OPUS_RATE};
use super::synced::schedule::{Schedule, LEAD_NS};
use super::synced::{Command, Event, Volume};
use super::TrackInfo;
use crate::clock::Clock;
use crate::sink::sendspin::pairing::{is_fresh_psk, Category, METHOD_DYNAMIC, METHOD_TOKEN};
use crate::sink::sendspin::proto::{self, Format};
use crate::sink::sendspin::trust::{Record, TrustStore};
use crate::sink::sendspin::{
    accept_ws, next_text, protocol, timeout, Channel, Identity, SessionError, CLIENT_SERVICE, PATH,
};
use admission::{Admission, Decision, Purpose, Ticket};
use covers::Covers;
use filter::{Exchange, Measurement, TimeFilter};
use pairing::{Outcome, Pairing, Status, Window};
use veil::Veil;

/// The port the specification recommends for a player.
pub const DEFAULT_PORT: u16 = 8928;

const PLAYER: &str = "player@v1";
const METADATA: &str = "metadata@v1";
const ARTWORK: &str = "artwork@v1";
const RATE: u32 = 48_000;
/// The cipher suite the player picks.
const SUITE: &str = proto::SUITES[0];
/// Encoded audio a server may have outstanding, bytes: about ten seconds
/// of 24-bit FLAC.
const BUFFER_CAPACITY: usize = 2_000_000;
/// The queue also counts what each entry takes.
const MAX_QUEUED: usize = 5 * BUFFER_CAPACITY;
/// What the player asks servers to stay ahead by: what the engine takes,
/// and a little for the network.
const BUFFER_MS: i64 = LEAD_NS / 1_000_000 + 50;
/// Time messages in a burst, how long an answer may take, and how often
/// bursts start: soon at first, then well within the 10 s allowed.
const BURST: u32 = 8;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(2);
const FIRST_BURSTS: u32 = 5;
const FAST_BURSTS: Duration = Duration::from_millis(500);
const SLOW_BURSTS: Duration = Duration::from_secs(5);
/// A connection silent this long is closed; it is pinged before that.
const IDLE: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_millis(10);
/// How long the connection that is displaced has to end.
const END_WAIT: Duration = Duration::from_secs(2);
/// Longest text kept from a server, in bytes: what the specification
/// allows for a title.
const MAX_TEXT: usize = 255;
/// Longest DNS label.
const MAX_LABEL: usize = 63;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// The formats the player takes, the best first.
pub fn formats() -> Vec<Format> {
    let f = |codec: &str, bit_depth| Format {
        codec: codec.into(),
        channels: 2,
        sample_rate: RATE,
        bit_depth,
    };
    vec![
        f("flac", 24),
        f("flac", 16),
        f("pcm", 24),
        f("pcm", 16),
        f("opus", 16),
    ]
}

/// What tells this player from another of the same name: the start of its
/// id.
fn short_id(client_id: &str) -> &str {
    client_id.get(..8).unwrap_or(client_id)
}

/// The players this process announced, by [`short_id`].
static OWN_PLAYERS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Whether the mDNS service `full` is a player of this process, which must
/// not become an output of the same engine.
pub fn is_own_player(full: &str) -> bool {
    let name = mdns_sd::instance_name_unescaped(full);
    lock(&OWN_PLAYERS)
        .iter()
        .any(|id| name.contains(&format!("({id})")))
}

/// Announce the player over mDNS until the result is dropped.
pub fn announce(
    client_id: &str,
    name: &str,
    bind: Ipv4Addr,
    port: u16,
) -> Result<Announcement, mdns_sd::Error> {
    let id = short_id(client_id);
    lock(&OWN_PLAYERS).insert(id.to_string());
    let mut instance = String::new();
    for c in name.chars() {
        // A dot would split the name in two.
        let c = if c == '.' { ' ' } else { c };
        if instance.len() + c.len_utf8() + id.len() + 3 > MAX_LABEL {
            break;
        }
        instance.push(c);
    }
    let host: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { 'x' })
        .collect();
    let service = Service {
        kind: CLIENT_SERVICE,
        instance: format!("{instance} ({id})"),
        host: format!("audio-ninja-player-{host}.local."),
        properties: HashMap::from([
            ("path".to_string(), PATH.to_string()),
            ("name".to_string(), name.to_string()),
        ]),
    };
    Announcement::start(service, bind, port)
}

/// The player: who it is, and which server may use it.
pub struct Player {
    clock: Arc<dyn Clock>,
    identity: Identity,
    name: String,
    admission: Mutex<Admission>,
    next_conn: AtomicU64,
    trust: Arc<TrustStore>,
    unpaired_access: AtomicBool,
    window: Window,
    /// The paired servers that are connected, by connection.
    connected: Mutex<HashMap<u64, String>>,
}

impl Player {
    /// `last_server` is what [`Player::last_server`] was before a restart.
    pub fn new(
        clock: Arc<dyn Clock>,
        identity: Identity,
        name: &str,
        last_server: Option<String>,
    ) -> Self {
        Self {
            clock,
            identity,
            name: clean(name, 64),
            admission: Mutex::new(Admission::new(last_server)),
            next_conn: AtomicU64::new(1),
            trust: Arc::default(),
            unpaired_access: AtomicBool::new(true),
            window: Window::default(),
            connected: Mutex::default(),
        }
    }

    /// Keep pairings in `trust`, not only while this player exists.
    pub fn with_trust(mut self, trust: Arc<TrustStore>) -> Self {
        self.trust = trust;
        self
    }

    /// Whether servers that are not paired may play. Turning it off ends
    /// their connections.
    pub fn set_unpaired_access(&self, allowed: bool) {
        self.unpaired_access.store(allowed, Ordering::Release);
    }

    fn unpaired_access(&self) -> bool {
        self.unpaired_access.load(Ordering::Acquire)
    }

    /// Let servers pair for a while: the user is at the player, and will
    /// see its code. What servers play and show is held back meanwhile.
    pub fn open_pairing(&self) {
        self.window.open();
    }

    /// Stop that, and any attempt under way.
    pub fn cancel_pairing(&self) {
        self.window.cancel();
    }

    pub fn pairing(&self) -> Status {
        self.window.status()
    }

    /// Whether the paired server `id` is connected.
    pub fn is_connected(&self, id: &str) -> bool {
        lock(&self.connected).values().any(|c| c == id)
    }

    pub fn client_id(&self) -> String {
        self.identity.id()
    }

    /// The server that last played, which goes first among idle ones. To be
    /// kept over restarts.
    pub fn last_server(&self) -> Option<String> {
        lock(&self.admission).last_playback().map(str::to_string)
    }

    /// Serve an accepted connection until it ends, or `commands` closes.
    /// `volume` is what the player is set to now.
    pub async fn serve(
        &self,
        stream: TcpStream,
        volume: Volume,
        events: &mpsc::Sender<Event>,
        commands: &mut mpsc::Receiver<Command>,
    ) -> Result<(), String> {
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let result = async {
            let mut ws = accept_ws(stream).await?;
            let result = self.session(conn, &mut ws, volume, events, commands).await;
            let _ = tokio::time::timeout(END_WAIT, ws.close(None)).await;
            result
        }
        .await;
        lock(&self.admission).release(conn);
        self.window.gone(conn);
        lock(&self.connected).remove(&conn);
        result.map_err(|e| e.to_string())
    }

    async fn session(
        &self,
        conn: u64,
        ws: &mut WebSocketStream<TcpStream>,
        volume: Volume,
        events: &mpsc::Sender<Event>,
        commands: &mut mpsc::Receiver<Command>,
    ) -> Result<(), SessionError> {
        let link = self.handshake(ws).await?;
        let pairing_psk = self
            .trust
            .pairing_psk()
            .map_err(|e| protocol(format!("no pairing key: {e}")))?;
        let (displaced, told) = watch::channel(false);
        // Closed when this function returns.
        let (_ending, ended) = watch::channel(());
        let now = Instant::now();
        let ticket = Ticket {
            conn,
            server_id: link.server_id.clone(),
            displaced,
            ended,
        };
        let mut s = Session {
            player: self,
            ws,
            link,
            server: String::new(),
            pairing: Pairing::default(),
            pairing_psk,
            said_unpaired_access: true,
            veil: Veil::default(),
            ticket,
            volume,
            out: Vec::new(),
            activated: false,
            playback: false,
            roles: Roles::default(),
            pairing_index: 0,
            filter: TimeFilter::default(),
            burst: None,
            bursts: 0,
            next_burst: now,
            state_due: false,
            schedule: Schedule::new(MAX_QUEUED),
            stream: None,
            track: None,
            next_track: None,
            covers: Covers::default(),
            pinged: now,
        };
        s.hello().await?;
        s.run(events, commands, told).await
    }

    /// From `client/init` to an encrypted channel.
    async fn handshake(&self, ws: &mut WebSocketStream<TcpStream>) -> Result<Link, SessionError> {
        let init = proto::envelope(
            "client/init",
            json!({ "client_id": self.identity.id(), "version": 1, "suite": SUITE }),
        );
        ws.send(Message::text(init.clone())).await?;
        let answer = timeout(next_text(ws)).await?;
        let v: Value = serde_json::from_slice(&answer).map_err(|_| protocol("bad server/init"))?;
        if v["type"] == "server/error" {
            let reason = clean(v["payload"]["reason"].as_str().unwrap_or("?"), 64);
            return Err(protocol(format!("the server says {reason:?}")));
        }
        let p = &v["payload"];
        if v["type"] != "server/init" || proto::integer(&p["version"]) != Some(1) {
            return Err(protocol("expected server/init, version 1"));
        }
        let server_id = p["server_id"].as_str().unwrap_or_default().to_string();
        let server_key =
            proto::key_from_b64url(&server_id).ok_or_else(|| protocol("bad server_id"))?;
        // This computer's own server would play what it is played.
        let own = crate::sink::sendspin::installed();
        if own.is_some_and(|s| s.server_id() == server_id) {
            return Err(protocol("this is the same Audio Ninja"));
        }

        let mut prologue = init.into_bytes();
        prologue.extend_from_slice(&answer);
        let first = timeout(next_text(ws)).await?;
        let v: Value =
            serde_json::from_slice(&first).map_err(|_| protocol("bad noise message 1"))?;
        // For a key that this player does not have, it answers with the
        // published one: that says so, and the session is unpaired.
        let answer = self.respond(&v, &server_id, &server_key, &prologue, false)?;
        ws.send(Message::text(answer.reply)).await?;
        Ok(Link {
            chan: Channel::new(self.clock.clone(), answer.noise),
            server_key,
            server_id,
            hash: answer.hash,
            key: answer.key,
        })
    }

    /// The key a server names, if this player has it.
    fn find_key(
        &self,
        category: Category,
        id: &str,
        server_id: &str,
    ) -> Result<Option<[u8; 32]>, SessionError> {
        Ok(match category {
            Category::Sentinel => (id == proto::SENTINEL_PSK_ID).then_some(proto::SENTINEL_PSK),
            Category::Pairing => {
                let psk = self.trust.pairing_psk().ok();
                psk.filter(|k| proto::psk_id(k) == id)
            }
            Category::LongTerm => match self.trust.find(id) {
                Some(r) if r.id != server_id => {
                    return Err(protocol("the key of another server"));
                }
                r => r.map(|r| r.psk),
            },
        })
    }

    /// Answer the server's Noise message.
    fn respond(
        &self,
        message: &Value,
        server_id: &str,
        server_key: &[u8; 32],
        prologue: &[u8],
        known_key_only: bool,
    ) -> Result<Answer, SessionError> {
        let data = message["payload"]["data"]
            .as_str()
            .and_then(proto::from_b64url)
            .filter(|_| message["type"] == "noise/handshake")
            .ok_or_else(|| protocol("expected noise/handshake"))?;
        // The first message is read without the key, and says which it is.
        let mut hs = snow::Builder::new(proto::noise_name(SUITE).parse()?)
            .local_private_key(&self.identity.secret)?
            .remote_public_key(server_key)?
            .prologue(prologue)?
            .psk(2, &proto::SENTINEL_PSK)?
            .build_responder()?;
        let mut buf = vec![0u8; proto::MAX_NOISE];
        let n = hs.read_message(&data, &mut buf)?;
        let p: Value =
            serde_json::from_slice(&buf[..n]).map_err(|_| protocol("bad noise payload"))?;
        let category = p["psk_category"].as_str().and_then(Category::from_code);
        let id = p["psk_id"].as_str().unwrap_or_default();
        let Some(category) = category.filter(|_| proto::key_from_b64url(id).is_some()) else {
            return Err(protocol("bad noise payload"));
        };
        let key = match self.find_key(category, id, server_id)? {
            Some(psk) => {
                hs.set_psk(2, &psk)?;
                category
            }
            None if known_key_only => {
                return Err(protocol("the server uses a key this player does not have"));
            }
            None => Category::Sentinel,
        };
        let n = hs.write_message(b"{}", &mut buf)?;
        let reply = proto::envelope(
            "noise/handshake",
            json!({ "data": proto::b64url(&buf[..n]) }),
        );
        let hash = hs.get_handshake_hash().to_vec();
        Ok(Answer {
            reply,
            noise: hs.into_transport_mode()?,
            hash,
            key,
        })
    }
}

/// The player's half of a handshake.
struct Answer {
    /// The `noise/handshake` message to send.
    reply: String,
    noise: snow::TransportState,
    hash: Vec<u8>,
    key: Category,
}

/// The encrypted channel and who is at its other end.
struct Link {
    chan: Channel,
    server_key: [u8; 32],
    server_id: String,
    /// Binds the next handshake, and pairing codes, to this one.
    hash: Vec<u8>,
    /// Which key the session has.
    key: Category,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Roles {
    player: bool,
    metadata: bool,
    artwork: bool,
}

struct Burst {
    started: Instant,
    sent: u32,
    /// Our time in the message under way, µs.
    t1: i64,
    deadline: Instant,
    best: Option<Measurement>,
}

/// One connection, once it is encrypted.
struct Session<'a> {
    player: &'a Player,
    ws: &'a mut WebSocketStream<TcpStream>,
    link: Link,
    /// What the server calls itself.
    server: String,
    pairing: Pairing,
    pairing_psk: [u8; 32],
    /// Whether the player's hello allowed unpaired access.
    said_unpaired_access: bool,
    /// Between the server and whoever plays and shows what it sends.
    veil: Veil,
    ticket: Ticket,
    volume: Volume,
    /// To be handed on.
    out: Vec<Event>,
    /// The server has activated the connection (since the last handshake).
    activated: bool,
    playback: bool,
    roles: Roles,
    /// Pairing activations since the last handshake.
    pairing_index: u32,
    filter: TimeFilter,
    burst: Option<Burst>,
    bursts: u32,
    next_burst: Instant,
    /// `client/state` is to be sent, once the server's clock is known.
    state_due: bool,
    schedule: Schedule,
    /// The player stream, while there is one.
    stream: Option<Arc<StreamFormat>>,
    /// What is playing, as last told.
    track: Option<TrackInfo>,
    /// What plays from this server time on, µs.
    next_track: Option<(i64, TrackInfo)>,
    covers: Covers,
    pinged: Instant,
}

/// Run `$body` with the session's pairing and what its steps need.
macro_rules! with_pairing {
    ($s:expr, |$pairing:ident, $link:ident| $body:expr) => {{
        let $link = &pairing::Link {
            conn: $s.ticket.conn,
            window: &$s.player.window,
            suite: SUITE,
            hash: &$s.link.hash,
            index: $s.pairing_index,
            server: &$s.server,
            pairing_psk: $s.pairing_psk,
        };
        let $pairing = &mut $s.pairing;
        $body
    }};
}

/// How a server wants to pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Token,
    Code,
    /// One the player does not offer.
    Other,
}

impl Method {
    /// Whether it goes with the session's key: only the token's own key
    /// shows that the server has the token.
    fn fits(self, key: Category) -> bool {
        match self {
            Method::Token => key == Category::Pairing,
            Method::Code => key == Category::Sentinel,
            Method::Other => false,
        }
    }
}

fn pairing_method(p: &Value) -> Result<Method, SessionError> {
    let method = p["method"]
        .as_str()
        .ok_or_else(|| protocol("pairing without a method"))?;
    Ok(match method {
        METHOD_TOKEN => Method::Token,
        METHOD_DYNAMIC => match p["format"].as_str() {
            Some("digits") => Method::Code,
            Some(_) => Method::Other,
            None => return Err(protocol("a code without its format")),
        },
        _ => Method::Other,
    })
}

/// Whether the session goes on after a message.
enum Next {
    Go,
    /// Say goodbye with this reason.
    Goodbye(&'static str),
    /// Refuse to pair because another server does something, and close.
    Refuse,
}

/// A string from the server as plain text: no control characters, and at
/// most `max` bytes.
fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

fn integer(p: &Value, field: &str) -> Result<i64, SessionError> {
    proto::integer(&p[field]).ok_or_else(|| protocol(format!("{field} is not an integer")))
}

/// Whether `role` is among a message's `roles`, or it has none and so means
/// all.
fn concerns(p: &Value, role: &str) -> bool {
    match p["roles"].as_array() {
        Some(roles) => roles.iter().any(|r| r == role),
        None => true,
    }
}

/// The format of a `stream/start`, which must be one the player listed.
fn stream_format(p: &Value) -> Result<StreamFormat, SessionError> {
    let f = Format {
        codec: p["codec"].as_str().unwrap_or_default().to_string(),
        channels: u32::try_from(integer(p, "channels")?).unwrap_or(0),
        sample_rate: u32::try_from(integer(p, "sample_rate")?).unwrap_or(0),
        bit_depth: u32::try_from(integer(p, "bit_depth")?).unwrap_or(0),
    };
    let listed = formats().into_iter().any(|l| {
        (&l.codec, l.channels, l.sample_rate) == (&f.codec, f.channels, f.sample_rate)
            && (l.codec == "opus" || l.bit_depth == f.bit_depth)
    });
    if !listed {
        return Err(protocol("a stream in a format that was not offered"));
    }
    let codec = match f.codec.as_str() {
        "opus" => Codec::Opus,
        "pcm" if f.bit_depth == 24 => Codec::Pcm(PcmLayout::I24),
        "pcm" => Codec::Pcm(PcmLayout::I16),
        _ => {
            let header = p["codec_header"]
                .as_str()
                .and_then(proto::from_b64std)
                .filter(|h| h.len() == chunks::FLAC_HEADER_LEN)
                .and_then(|h| chunks::flac_header(&h))
                .filter(|i| {
                    (i.rate, i.channels, i.bits)
                        == (f.sample_rate, f.channels as usize, f.bit_depth)
                })
                .ok_or_else(|| protocol("a bad FLAC header"))?;
            Codec::Flac(header.header)
        }
    };
    debug_assert!(codec != Codec::Opus || f.sample_rate == OPUS_RATE);
    Ok(StreamFormat {
        codec,
        rate: f.sample_rate,
        channels: f.channels as usize,
    })
}

/// A `metadata` object: from when (server time, µs), and what.
fn track_info(p: &Value) -> Result<(i64, TrackInfo), SessionError> {
    let text = |field: &str| match &p[field] {
        Value::Null => Ok(None),
        Value::String(s) if s.len() <= MAX_TEXT => {
            Ok(Some(clean(s, MAX_TEXT)).filter(|s| !s.is_empty()))
        }
        _ => Err(protocol(format!("a bad {field}"))),
    };
    let duration_ms = match &p["progress"] {
        Value::Null => None,
        progress => u64::try_from(integer(progress, "track_duration")?)
            .ok()
            .filter(|d| *d > 0),
    };
    let track = TrackInfo {
        title: text("title")?,
        artist: text("artist")?,
        album: text("album")?,
        duration_ms,
    };
    Ok((integer(p, "timestamp")?, track))
}

impl Session<'_> {
    fn now_us(&self) -> i64 {
        self.player.clock.now_ns() / 1000
    }

    async fn send(&mut self, kind: &str, payload: Value) -> Result<(), SessionError> {
        self.link.chan.send_json(self.ws, kind, payload).await
    }

    async fn recv(&mut self) -> Result<(u8, Vec<u8>), SessionError> {
        self.link.chan.recv(self.ws).await
    }

    /// `server/hello` and `client/hello`.
    async fn hello(&mut self) -> Result<(), SessionError> {
        let (kind, body) = timeout(self.recv()).await?;
        let v: Value = serde_json::from_slice(&body).map_err(|_| protocol("bad JSON"))?;
        if kind != proto::MSG_JSON || v["type"] != "server/hello" {
            return Err(protocol("expected server/hello"));
        }
        let name = v["payload"]["name"]
            .as_str()
            .ok_or_else(|| protocol("server/hello without name"))?;
        self.server = clean(name, 64);
        self.out.push(Event::Server(self.server.clone()));
        self.said_unpaired_access = self.player.unpaired_access();
        self.note_key();
        let hello = json!({
            "name": self.player.name,
            "device_info": {
                "product_name": "Audio Ninja",
                "software_version": env!("CARGO_PKG_VERSION"),
            },
            "supported_roles": [PLAYER, METADATA, ARTWORK],
            "player@v1_support": {
                "supported_formats": formats(),
                "buffer_capacity": BUFFER_CAPACITY,
            },
            "supported_pair_methods": pairing::methods(),
            "unpaired_access": { "enabled": self.said_unpaired_access },
        });
        self.send("client/hello", hello).await
    }

    async fn run(
        &mut self,
        events: &mpsc::Sender<Event>,
        commands: &mut mpsc::Receiver<Command>,
        mut displaced: watch::Receiver<bool>,
    ) -> Result<(), SessionError> {
        let started = Instant::now();
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let held = self.player.window.holds();
            for e in self.veil.pass(held, std::mem::take(&mut self.out)) {
                if events.send(e).await.is_err() {
                    return self.goodbye("shutdown").await;
                }
            }
            let next = tokio::select! {
                m = self.link.chan.recv(self.ws) => {
                    let now = self.now_us();
                    let (kind, body) = m?;
                    self.on_message(kind, &body, now).await?
                }
                _ = tick.tick() => {
                    if self.bursts == 0 && !self.activated && started.elapsed() > IDLE {
                        return Err(SessionError::Timeout);
                    }
                    self.on_tick().await?;
                    self.see_to_pairing().await?
                }
                c = commands.recv() => match c {
                    None => Next::Goodbye("shutdown"),
                    Some(Command::Volume(v)) => {
                        self.volume = v;
                        self.state_due |= self.roles.player;
                        Next::Go
                    }
                    Some(Command::Leave) => {
                        if self.activated && self.playback {
                            self.send("client/leave", json!({})).await?;
                        }
                        Next::Go
                    }
                },
                () = async { let _ = displaced.wait_for(|d| *d).await; } => {
                    Next::Goodbye("another_server")
                }
            };
            match next {
                Next::Go => {}
                Next::Goodbye(reason) => return self.goodbye(reason).await,
                Next::Refuse => return self.send_abort("concurrent_attempt").await,
            }
        }
    }

    async fn goodbye(&mut self, reason: &str) -> Result<(), SessionError> {
        debug!("Sendspin player: goodbye, {reason}");
        self.send("client/goodbye", json!({ "reason": reason }))
            .await
    }

    async fn on_tick(&mut self) -> Result<(), SessionError> {
        let now = Instant::now();
        let quiet = self.link.chan.last_heard.elapsed();
        if quiet > IDLE {
            return Err(SessionError::Timeout);
        }
        if quiet > IDLE / 3 && self.pinged.elapsed() > IDLE / 3 {
            self.pinged = now;
            self.ws.send(Message::Ping(Default::default())).await?;
        }
        // Nothing is sent between a new handshake and its activation.
        if self.activated {
            match &self.burst {
                Some(b) if now > b.deadline => {
                    self.burst = None;
                    self.next_burst = now + FAST_BURSTS;
                }
                None if now >= self.next_burst => {
                    self.burst = Some(Burst {
                        started: now,
                        sent: 0,
                        t1: 0,
                        deadline: now,
                        best: None,
                    });
                    self.ask_time().await?;
                }
                _ => {}
            }
            if self.state_due && self.filter.count() > 0 {
                self.send_state().await?;
            }
        }
        let filter = &self.filter;
        self.schedule.play_due(
            self.player.clock.now_ns(),
            |at| filter.to_client(at / 1000).map(|t| t.saturating_mul(1000)),
            &mut self.out,
        );
        let now = self.now_us();
        let due = |at: i64| self.filter.to_client(at).is_some_and(|t| t <= now);
        if let Some((_, track)) = self.next_track.take_if(|(at, _)| due(*at)) {
            self.tell_track(track);
        }
        let later = |at: i64| self.filter.to_client(at).is_some_and(|t| t > now);
        if let Some(cover) = self.covers.due(later) {
            self.out.push(Event::Artwork(cover));
        }
        Ok(())
    }

    async fn ask_time(&mut self) -> Result<(), SessionError> {
        let t1 = self.now_us();
        if let Some(b) = &mut self.burst {
            b.t1 = t1;
            b.sent += 1;
            b.deadline = Instant::now() + ANSWER_TIMEOUT;
        }
        self.send("client/time", json!({ "client_transmitted": t1 }))
            .await
    }

    async fn on_time(&mut self, p: &Value, now: i64) -> Result<(), SessionError> {
        let e = Exchange {
            t1: integer(p, "client_transmitted")?,
            t2: integer(p, "server_received")?,
            t3: integer(p, "server_transmitted")?,
            t4: now,
        };
        let Some(b) = self.burst.as_mut().filter(|b| b.t1 == e.t1) else {
            return Ok(());
        };
        let m = e.measure().filter(|m| m.max_error > 0);
        b.best = [b.best, m]
            .into_iter()
            .flatten()
            .min_by_key(|m| m.max_error);
        if b.sent < BURST {
            return self.ask_time().await;
        }
        if let Some(m) = b.best {
            self.filter.update(m);
        }
        self.bursts += 1;
        let pause = if self.bursts < FIRST_BURSTS {
            FAST_BURSTS
        } else {
            SLOW_BURSTS
        };
        self.next_burst = b.started + pause;
        self.burst = None;
        Ok(())
    }

    async fn send_state(&mut self) -> Result<(), SessionError> {
        let mut state = json!({ "available": true });
        if self.roles.player {
            state["player"] = json!({
                "volume": self.volume.percent,
                "muted": self.volume.muted,
                "output_delay_ms": 0,
                "required_lead_time_ms": BUFFER_MS,
                "min_buffer_ms": BUFFER_MS,
                "supported_commands": ["volume", "mute"],
            });
        }
        if self.roles.artwork {
            state["artwork"] = covers::state();
        }
        self.state_due = false;
        self.send("client/state", state).await
    }

    async fn on_message(&mut self, kind: u8, body: &[u8], now: i64) -> Result<Next, SessionError> {
        if kind == proto::MSG_AUDIO {
            self.on_audio(body)?;
            return Ok(Next::Go);
        }
        if covers::TYPES.contains(&kind) {
            self.covers.on_message(kind, body).map_err(protocol)?;
            return Ok(Next::Go);
        }
        if kind != proto::MSG_JSON {
            return Ok(Next::Go);
        }
        let v: Value = serde_json::from_slice(body).map_err(|_| protocol("bad JSON"))?;
        let (Some(kind), true) = (v["type"].as_str(), v["payload"].is_object()) else {
            return Err(protocol("a message without type or payload"));
        };
        let p = &v["payload"];
        match kind {
            "server/activate" => return self.on_activate(p).await,
            "server/unpair" if self.link.key == Category::LongTerm => {
                self.forget_server()?;
                return Ok(Next::Goodbye("unpaired"));
            }
            "server/pair-init"
            | "server/pair-auth"
            | "server/pair-confirm"
            | "server/pair-finalize"
            | "pair/abort" => {
                let outcome =
                    with_pairing!(self, |pairing, link| pairing.on_message(link, kind, p));
                self.apply(outcome).await?;
            }
            "noise/handshake" => self.on_new_keys(&v).await?,
            "server/time" => self.on_time(p, now).await?,
            "stream/start" => {
                self.on_stream_start(&p["player"])?;
                if self.roles.artwork && p["artwork"].is_object() {
                    self.covers.start(&p["artwork"]);
                }
            }
            "stream/clear" if concerns(p, "player") && self.stream.is_some() => {
                match proto::integer(&p["from_timestamp"]) {
                    Some(t) => self.schedule.clear_from(t.saturating_mul(1000)),
                    None => self.schedule.clear(&mut self.out),
                }
            }
            "stream/end" => {
                if concerns(p, "player") {
                    self.end_stream();
                }
                if concerns(p, "artwork") {
                    self.covers.end();
                }
            }
            "server/command" if self.roles.player && p["player"].is_object() => {
                self.on_command(&p["player"])?;
            }
            "server/state" if self.roles.metadata && p["metadata"].is_object() => {
                self.on_metadata(&p["metadata"])?;
            }
            "group/update" => {
                let id = p["group_id"].as_str().unwrap_or_default();
                if proto::key_from_b64url(id).is_none() {
                    return Err(protocol("a bad group_id"));
                }
            }
            _ => {}
        }
        Ok(Next::Go)
    }

    async fn on_activate(&mut self, p: &Value) -> Result<Next, SessionError> {
        let strings = |v: &Value| -> Option<Vec<String>> {
            v.as_array()?
                .iter()
                .map(|s| s.as_str().map(str::to_string))
                .collect()
        };
        let activities = strings(&p["activities"]).ok_or_else(|| protocol("bad activities"))?;
        if activities.iter().any(|a| a != "playback" && a != "pairing") {
            return Err(protocol("an unknown activity"));
        }
        let playback = activities.iter().any(|a| a == "playback");
        let pairs = activities.iter().any(|a| a == "pairing");
        let named = match &p["active_roles"] {
            Value::Null => None,
            roles => Some(strings(roles).ok_or_else(|| protocol("bad active_roles"))?),
        };
        let method = pairs.then(|| pairing_method(&p["pairing"])).transpose()?;

        // Whether a server with this key may do that, if unpaired ones may
        // play or not; and whether it may have roles then.
        let paired = self.link.key == Category::LongTerm;
        let may_play = |open: bool| if paired { !pairs } else { open };
        let may = |open: bool| {
            (may_play(open) || !(playback || paired && pairs))
                && named.as_ref().is_none_or(|n| {
                    n.is_empty()
                        || may_play(open)
                            && n.iter()
                                .all(|r| [PLAYER, METADATA, ARTWORK].contains(&r.as_str()))
                })
        };
        let method_ok = method.is_none_or(|m| m.fits(self.link.key));
        let open = self.said_unpaired_access;
        if !may(open) {
            let unpaired_only = !paired && !open && method_ok && may(true);
            return Ok(Next::Goodbye(if unpaired_only {
                "pairing_required"
            } else {
                "unauthorized"
            }));
        }
        self.pairing_index += u32::from(pairs);
        if !method_ok {
            // Everything else stays as it was.
            self.activated = true;
            self.send_abort("method_not_supported").await?;
            with_pairing!(self, |pairing, link| pairing.abort(link));
            self.note_attempt();
            return Ok(Next::Go);
        }
        let roles = match named {
            _ if !may_play(open) => Roles::default(),
            None => self.roles,
            Some(named) => Roles {
                player: named.iter().any(|r| r == PLAYER),
                metadata: named.iter().any(|r| r == METADATA),
                artwork: named.iter().any(|r| r == ARTWORK),
            },
        };

        let purpose = match (playback, pairs) {
            (true, _) => Purpose::Playback,
            (false, true) => Purpose::Pairing,
            (false, false) => Purpose::Idle,
        };
        let decision = lock(&self.player.admission).activate(&self.ticket, purpose);
        match decision {
            Decision::Rejected if pairs => return Ok(Next::Refuse),
            Decision::Rejected => return Ok(Next::Goodbye("concurrent_attempt")),
            // Its audio stops before ours starts.
            Decision::Admitted(Some(mut last)) => {
                let _ =
                    tokio::time::timeout(END_WAIT, async { while last.changed().await.is_ok() {} })
                        .await;
            }
            Decision::Admitted(None) => {}
        }
        if !(roles.player && playback) {
            self.end_stream();
        }
        if self.roles.metadata && !roles.metadata {
            self.next_track = None;
            self.track = None;
        }
        if !roles.artwork {
            self.covers.end();
        }
        self.state_due |= (roles.player && !self.roles.player)
            || (roles.metadata && !self.roles.metadata)
            || (roles.artwork && !self.roles.artwork);
        self.roles = roles;
        self.playback = playback;
        self.activated = true;
        // Whatever it was pairing for is off, unless this asks anew.
        let send = with_pairing!(self, |pairing, link| {
            pairing.reset(link);
            match method {
                Some(Method::Token) => pairing.start_with_token(link),
                Some(Method::Code) => pairing.start_with_code(link),
                _ => Vec::new(),
            }
        });
        self.apply(Outcome::Send(send)).await?;
        Ok(Next::Go)
    }

    async fn send_abort(&mut self, reason: &str) -> Result<(), SessionError> {
        let abort = json!({ "pairing_index": self.pairing_index, "reason": reason });
        self.send("pair/abort", abort).await
    }

    /// Do what a step of the pairing came to.
    async fn apply(&mut self, outcome: Outcome) -> Result<(), SessionError> {
        match outcome {
            Outcome::Send(messages) => {
                for (kind, p) in messages {
                    self.send(kind, p).await?;
                }
            }
            Outcome::Abort(reason) => {
                self.send_abort(reason).await?;
                with_pairing!(self, |pairing, link| pairing.abort(link));
            }
            Outcome::Broken(why) => return Err(protocol(why)),
            Outcome::Paired(psk) => {
                let record = Record {
                    id: self.link.server_id.clone(),
                    name: self.server.clone(),
                    psk,
                };
                debug_assert!(is_fresh_psk(&psk, Some(&self.pairing_psk)));
                let connected: Vec<_> = lock(&self.player.connected).values().cloned().collect();
                self.player
                    .trust
                    .put(record, &connected)
                    .map_err(|e| protocol(format!("the pairing could not be kept: {e}")))?;
                info!("Sendspin player: paired with {:?}", self.server);
                self.player.window.done(self.ticket.conn, &self.server);
            }
        }
        self.note_attempt();
        Ok(())
    }

    fn note_attempt(&self) {
        lock(&self.player.admission).set_attempt(self.ticket.conn, self.pairing.in_progress());
    }

    /// What changes in the player's window and settings.
    async fn see_to_pairing(&mut self) -> Result<Next, SessionError> {
        if !self.activated {
            return Ok(Next::Go);
        }
        if let Some(outcome) = with_pairing!(self, |pairing, link| pairing.tick(link)) {
            self.apply(outcome).await?;
        }
        let open = self.player.unpaired_access();
        if self.link.key == Category::LongTerm {
            // Forgotten here. When it comes back, it finds that out.
            if self.player.trust.get(&self.link.server_id).is_none() {
                return Ok(Next::Goodbye("restart"));
            }
        } else if open != self.said_unpaired_access && !self.pairing.in_progress() {
            let plays = self.playback || self.roles != Roles::default();
            return Ok(Next::Goodbye(if plays && !open {
                "pairing_required"
            } else {
                // So that the next hello says what holds now.
                "restart"
            }));
        }
        Ok(Next::Go)
    }

    /// Keep whether this is a paired server's connection.
    fn note_key(&self) {
        let mut connected = lock(&self.player.connected);
        if self.link.key == Category::LongTerm {
            connected.insert(self.ticket.conn, self.link.server_id.clone());
        } else {
            connected.remove(&self.ticket.conn);
        }
    }

    fn forget_server(&self) -> Result<(), SessionError> {
        self.player
            .trust
            .remove(&self.link.server_id)
            .map(|_| ())
            .map_err(|e| protocol(format!("the pairing could not be removed: {e}")))
    }

    /// The server changes the session's keys. Everything else stays.
    async fn on_new_keys(&mut self, message: &Value) -> Result<(), SessionError> {
        let answer = self.player.respond(
            message,
            &self.link.server_id,
            &self.link.server_key,
            &self.link.hash,
            true,
        )?;
        let v: Value = serde_json::from_str(&answer.reply).map_err(|_| protocol("bad JSON"))?;
        // The answer still goes out under the old keys.
        self.send("noise/handshake", v["payload"].clone()).await?;
        with_pairing!(self, |pairing, link| pairing.reset(link));
        self.note_attempt();
        self.link.chan.noise = answer.noise;
        self.link.hash = answer.hash;
        self.link.key = answer.key;
        self.note_key();
        self.pairing_index = 0;
        self.burst = None;
        self.activated = false;
        Ok(())
    }

    fn on_stream_start(&mut self, p: &Value) -> Result<(), SessionError> {
        if !(self.roles.player && self.playback && p.is_object()) {
            return Ok(());
        }
        let format = Arc::new(stream_format(p)?);
        if self.stream.is_none() {
            self.schedule.clear(&mut self.out);
        }
        self.stream = Some(format);
        Ok(())
    }

    fn end_stream(&mut self) {
        self.stream = None;
        self.schedule.clear(&mut self.out);
    }

    fn on_audio(&mut self, body: &[u8]) -> Result<(), SessionError> {
        // The time, how far ahead it was sent, and the audio. The type
        // before them is already gone.
        let (Some(at), Some(audio)) = (
            body.first_chunk::<8>().map(|b| i64::from_be_bytes(*b)),
            body.get(proto::AUDIO_HEADER - 1..),
        ) else {
            return Err(protocol("an audio chunk without its header"));
        };
        if let Some(format) = &self.stream {
            let at = at.saturating_mul(1000);
            if !self.schedule.push(at, audio.to_vec(), format) {
                debug!("Sendspin player: no room for a chunk");
            }
        }
        Ok(())
    }

    fn on_command(&mut self, p: &Value) -> Result<(), SessionError> {
        match p["command"].as_str() {
            Some("volume") => {
                let v = integer(p, "volume")?;
                self.volume.percent = u8::try_from(v)
                    .ok()
                    .filter(|v| *v <= 100)
                    .ok_or_else(|| protocol("a volume out of range"))?;
            }
            Some("mute") => {
                self.volume.muted = p["mute"].as_bool().ok_or_else(|| protocol("a bad mute"))?;
            }
            Some(_) => return Ok(()),
            None => return Err(protocol("a command without its name")),
        }
        self.state_due = true;
        self.out.push(Event::Volume(self.volume));
        Ok(())
    }

    fn on_metadata(&mut self, p: &Value) -> Result<(), SessionError> {
        let (at, track) = track_info(p)?;
        let later = self.filter.to_client(at).is_some_and(|t| t > self.now_us());
        if later && self.track.is_some() {
            self.next_track = Some((at, track));
        } else {
            self.next_track = None;
            self.tell_track(track);
        }
        Ok(())
    }

    fn tell_track(&mut self, track: TrackInfo) {
        if self.track.as_ref() != Some(&track) {
            self.track = Some(track.clone());
            self.out.push(Event::Track(track));
        }
    }
}

/// What a server can put in the messages the player reads, for the fuzz
/// tests.
#[doc(hidden)]
pub fn fuzz(message: &[u8]) {
    if let Ok(v) = serde_json::from_slice::<Value>(message) {
        let _ = (stream_format(&v), track_info(&v), concerns(&v, "player"));
    }
    let mut covers = Covers::default();
    covers.start(&covers::state());
    for part in message.split_inclusive(|b| *b == 0) {
        let _ = covers.on_message(*covers::TYPES.start(), part);
        let _ = covers.due(|_| false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_what_was_offered_is_played() {
        let mut p = json!({
            "codec": "pcm", "sample_rate": 48000, "channels": 2, "bit_depth": 24,
        });
        assert_eq!(stream_format(&p).unwrap().codec, Codec::Pcm(PcmLayout::I24));
        p["sample_rate"] = json!(44_100);
        assert!(stream_format(&p).is_err());
        let header = crate::flac::stream_header(RATE, 2, 16, 16, 4096);
        let mut p = json!({
            "codec": "flac", "sample_rate": 48000.0, "channels": 2, "bit_depth": 16,
            "codec_header": proto::b64std(&header),
        });
        assert!(stream_format(&p).is_ok());
        p["bit_depth"] = json!(24);
        assert!(stream_format(&p).is_err(), "the header says 16 bits");
        // Opus has no depth.
        let p = json!({ "codec": "opus", "sample_rate": 48000, "channels": 2, "bit_depth": 0 });
        assert_eq!(stream_format(&p).unwrap().codec, Codec::Opus);
    }

    #[test]
    fn test_track_info() {
        let p = json!({
            "timestamp": 5, "title": "One\u{7}", "artist": "", "year": 1999,
            "progress": { "track_progress": 0, "track_duration": 61_000, "playback_speed": 1000 },
        });
        let (at, t) = track_info(&p).unwrap();
        assert_eq!(at, 5);
        assert_eq!(t.title.as_deref(), Some("One"));
        assert_eq!((t.artist, t.duration_ms), (None, Some(61_000)));
        assert!(track_info(&json!({ "title": "x" })).is_err());
        assert!(track_info(&json!({ "timestamp": 1, "title": 7 })).is_err());
        assert!(track_info(&json!({ "timestamp": 1, "title": "x".repeat(256) })).is_err());
    }

    #[test]
    fn test_own_player_is_known_by_its_id() {
        lock(&OWN_PLAYERS).insert("AbCd_123".into());
        assert!(is_own_player("Den (AbCd_123)._sendspin._tcp.local."));
        assert!(!is_own_player("Den (ZbCd_123)._sendspin._tcp.local."));
    }

    #[test]
    fn test_clean_text() {
        assert_eq!(clean("a\u{1b}[1mb\n", 64), "a[1mb");
        assert_eq!(clean("ééé", 5), "éé");
    }
}
