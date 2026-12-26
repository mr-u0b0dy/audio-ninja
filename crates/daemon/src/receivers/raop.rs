// SPDX-License-Identifier: Apache-2.0

//! The AirPlay 1 receiver: Audio Ninja as a speaker that AirPlay senders
//! find over mDNS and play to.
//!
//! A sender connects with RTSP over TCP (default port 49220), says what it
//! will send (`ANNOUNCE`), gets our UDP ports (`SETUP`; the two after the
//! TCP port, and the port itself) and starts (`RECORD`). Its packets come
//! about two seconds early. They are put back in order, missing ones are
//! asked for again, and each is decoded and handed to the engine as a live
//! input when its time comes by the sender's clock. The protocol itself is
//! `audio_ninja::receiver::raop`.
//!
//! One sender plays at a time: a new one takes over from the last, or is
//! refused as busy, as the takeover policy says. What plays keeps the
//! phone's connection even when something else is played on Audio Ninja;
//! the phone's audio is then dropped until it starts again (a pause and
//! play on the phone).
//!
//! AirPlay 1 has no password here, so it is guarded by what it does not do:
//! connections from outside the local network are closed, only RTSP is
//! understood (a web page can only send HTTP), packets count only from the
//! address that opened the session, and everything kept is bounded.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tracing::{debug, info, warn};

use audio_ninja::artwork::Artwork;
use audio_ninja::clock::{Clock, MonotonicClock};
use audio_ninja::live::{self, LiveWriter};
use audio_ninja::receiver::announce::Announcement;
use audio_ninja::receiver::raop::audio::{Format, PacketDecoder};
use audio_ninja::receiver::raop::buffer::{Item, PacketBuffer};
use audio_ninja::receiver::raop::packets::{self, Control};
use audio_ninja::receiver::raop::rtsp::{self, Request, Response, Transport};
use audio_ninja::receiver::raop::sdp::{self, SdpError};
use audio_ninja::receiver::raop::timeline::Timeline;
use audio_ninja::receiver::raop::{dmap, DEFAULT_PORT, MIN_VOLUME_DB, MUTED_DB};
use audio_ninja::receiver::{is_local_network, raop, SenderInfo, TrackInfo};

use super::{lock, Audio, LoadError, Loaded, Receiver, ReceiverConfig, Running};
use crate::audio_engine::{AudioEngineHandle, EngineSnapshot, PlayState};
use crate::processing::VOLUME_RANGE_DB;
use crate::AppState;

pub const ID: &str = "airplay";

/// Audio kept queued in the engine, its outputs included, ms. Some outputs
/// (HTTP streams) take 200 ms at once when they start.
const QUEUE_MS: u32 = 300;
/// How long before it is heard a frame goes to the engine: the queue and
/// about what a sound card adds.
const LEAD_NS: i64 = 350_000_000;
const TICK: Duration = Duration::from_millis(10);
/// How often the engine is looked at.
const LOOK: Duration = Duration::from_millis(100);
/// When there has been nothing to play for this long, though the sender did
/// not say so (it dropped off the network, or just stopped), it counts as
/// paused. The outputs then start again together when audio is back.
const SILENT: Duration = Duration::from_millis(300);
/// The sender is asked for its time four times at once, then this often.
const TIMING_EVERY: Duration = Duration::from_secs(3);
/// A volume is saved once it has not moved for this long.
const VOLUME_SETTLE: Duration = Duration::from_secs(1);
/// How long a connection may do nothing before it plays.
const IDLE: Duration = Duration::from_secs(90);
/// How long ending a session may take.
const END_WAIT: Duration = Duration::from_secs(2);
const MAX_CONNECTIONS: usize = 8;
/// How often this computer's addresses are checked for changes.
const ADDRESS_CHECK: Duration = Duration::from_secs(30);

/// The receiver: stopped, or listening.
pub struct RaopReceiver {
    running: Mutex<Option<Server>>,
    mdns: bool,
}

struct Server {
    shared: Arc<Shared>,
    address: SocketAddr,
    warning: Option<String>,
    closing: watch::Sender<bool>,
    accept: JoinHandle<()>,
    announcer: Option<JoinHandle<()>>,
}

/// What all connections share.
struct Shared {
    state: AppState,
    audio: AudioEngineHandle,
    bind: Ipv4Addr,
    port: u16,
    /// The connection whose sender plays, or played last.
    current: Mutex<Option<Current>>,
    /// Why the last sender could not play.
    note: Mutex<Option<String>>,
    next_id: AtomicU64,
}

struct Current {
    id: u64,
    replace: watch::Sender<bool>,
    /// Closed when it has ended.
    ended: watch::Receiver<()>,
}

impl RaopReceiver {
    /// Announced over mDNS if `mdns`.
    pub fn new(mdns: bool) -> Self {
        Self {
            running: Mutex::default(),
            mdns,
        }
    }

    async fn run(&self, state: AppState, config: ReceiverConfig) -> Result<(), String> {
        let bind = SocketAddrV4::new(
            config.bind.unwrap_or(Ipv4Addr::UNSPECIFIED),
            config.port.unwrap_or(DEFAULT_PORT),
        );
        let listener = TcpListener::bind(bind)
            .await
            .map_err(|e| format!("cannot listen on {bind}: {e}"))?;
        let address = listener.local_addr().map_err(|e| e.to_string())?;
        let identity = config
            .identity
            .clone()
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let name = config.display_name().to_string();
        let (closing, closed) = watch::channel(false);

        let mut warning = None;
        let mut announcer = None;
        if self.mdns {
            let (n, ip, port) = (name.clone(), *bind.ip(), address.port());
            let started = tokio::task::spawn_blocking(move || {
                raop::announce(&identity, &n, ip, port).map_err(|e| e.to_string())
            })
            .await
            .unwrap_or_else(|e| Err(e.to_string()));
            match started {
                Ok(ad) => announcer = Some(tokio::spawn(keep_announced(ad, closed.clone()))),
                Err(e) => warning = Some(format!("it is not announced (mDNS: {e})")),
            }
        } else {
            warning = Some("mDNS is turned off (--no-mdns)".to_string());
        }
        let warning = warning.map(|w| {
            let w = format!("senders cannot find it: {w}");
            warn!("AirPlay receiver: {w}");
            w
        });

        let audio = state.engine.read().await.audio();
        let shared = Arc::new(Shared {
            state,
            audio,
            bind: *bind.ip(),
            port: address.port(),
            current: Mutex::default(),
            note: Mutex::default(),
            next_id: AtomicU64::new(1),
        });
        let accept = tokio::spawn(accept(shared.clone(), listener, closed));
        info!(
            "AirPlay receiver \"{name}\" on {address}: AirPlay 1 senders on the local network \
             can play to it, unencrypted"
        );
        *lock(&self.running) = Some(Server {
            shared,
            address,
            warning,
            closing,
            accept,
            announcer,
        });
        Ok(())
    }

    async fn halt(&self) {
        let Some(mut s) = lock(&self.running).take() else {
            return;
        };
        let _ = s.closing.send(true);
        // The sessions end, and stop what they play.
        if tokio::time::timeout(END_WAIT, &mut s.accept).await.is_err() {
            s.accept.abort();
        }
        if let Some(a) = s.announcer {
            let _ = tokio::time::timeout(END_WAIT, a).await;
        }
        info!("AirPlay receiver stopped");
    }
}

impl Receiver for RaopReceiver {
    fn id(&self) -> &'static str {
        ID
    }

    fn label(&self) -> &'static str {
        "AirPlay 1"
    }

    fn default_port(&self) -> u16 {
        DEFAULT_PORT
    }

    fn start(&self, state: AppState, config: ReceiverConfig) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(self.run(state, config))
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.halt())
    }

    fn running(&self) -> Option<Running> {
        lock(&self.running).as_ref().map(|s| {
            let notes = [s.warning.clone(), lock(&s.shared.note).clone()];
            let notes: Vec<String> = notes.into_iter().flatten().collect();
            Running {
                address: Some(s.address),
                warning: (!notes.is_empty()).then(|| notes.join("; ")),
                ..Running::default()
            }
        })
    }
}

/// Until `flag` is true, or its sender is gone.
pub(super) async fn raised(flag: &mut watch::Receiver<bool>) {
    let _ = flag.wait_for(|f| *f).await;
}

/// Keep the announcement right until the receiver stops.
pub(super) async fn keep_announced(mut ad: Announcement, mut closed: watch::Receiver<bool>) {
    while tokio::time::timeout(ADDRESS_CHECK, raised(&mut closed))
        .await
        .is_err()
    {
        let checked = tokio::task::spawn_blocking(move || {
            if let Err(e) = ad.refresh() {
                warn!("could not announce a receiver again: {e}");
            }
            ad
        });
        match checked.await {
            Ok(a) => ad = a,
            Err(_) => return,
        }
    }
    // Says goodbye on the network.
    let _ = tokio::task::spawn_blocking(move || drop(ad)).await;
}

async fn accept(shared: Arc<Shared>, listener: TcpListener, mut closed: watch::Receiver<bool>) {
    let mut connections = JoinSet::new();
    let for_each = closed.clone();
    loop {
        tokio::select! {
            () = raised(&mut closed) => break,
            Some(_) = connections.join_next() => {}
            r = listener.accept() => match r {
                Ok((stream, peer)) => {
                    if !is_local_network(peer.ip()) {
                        debug!("AirPlay receiver: refused {peer}: not on the local network");
                        continue;
                    }
                    if connections.len() >= MAX_CONNECTIONS {
                        debug!("AirPlay receiver: refused {peer}: too many connections");
                        continue;
                    }
                    let _ = stream.set_nodelay(true);
                    connections.spawn(Connection::serve(
                        shared.clone(),
                        stream,
                        peer,
                        for_each.clone(),
                    ));
                }
                Err(e) => {
                    debug!("AirPlay receiver: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
    while connections.join_next().await.is_some() {}
}

impl Shared {
    fn note(&self, note: Option<String>) {
        let changed = {
            let mut n = lock(&self.note);
            let changed = *n != note;
            *n = note;
            changed
        };
        if changed {
            self.state.events.nudge();
        }
    }

    /// Make connection `id` the one that plays, once the last has ended.
    async fn claim(&self, current: Current) {
        let last = lock(&self.current).replace(current);
        if let Some(mut last) = last {
            let _ = last.replace.send(true);
            let _ = tokio::time::timeout(END_WAIT, async {
                while last.ended.changed().await.is_ok() {}
            })
            .await;
        }
    }

    fn release(&self, id: u64) {
        let mut c = lock(&self.current);
        if c.as_ref().is_some_and(|c| c.id == id) {
            *c = None;
        }
    }

    /// Bind the session's sockets: the receiver's own port numbers, so a
    /// firewall can allow them, or any free ones.
    async fn sockets(&self) -> std::io::Result<Sockets> {
        let bind = |offset: u16| async move {
            let wanted = self.port.checked_add(offset).unwrap_or(0);
            match UdpSocket::bind((self.bind, wanted)).await {
                Ok(s) => Ok(s),
                Err(_) => UdpSocket::bind((self.bind, 0)).await,
            }
        };
        Ok(Sockets {
            audio: bind(0).await?,
            control: bind(1).await?,
            timing: bind(2).await?,
        })
    }
}

// ===== RTSP =====

/// One sender's connection.
struct Connection {
    shared: Arc<Shared>,
    id: u64,
    peer: SocketAddr,
    /// Its session, from `ANNOUNCE` on.
    session: Option<Session>,
    replace: watch::Sender<bool>,
    ended: watch::Sender<()>,
    /// It asked for a signature we cannot give.
    challenged: bool,
    recorded: bool,
    volume_db: Option<f32>,
    track: TrackInfo,
    /// The cover, and the RTP time it came with.
    cover: (Option<Artwork>, Option<u32>),
}

struct Session {
    format: Format,
    sender: SenderInfo,
    /// The player, from `SETUP` on.
    player: Option<(mpsc::Sender<Command>, JoinHandle<()>)>,
}

impl Connection {
    async fn serve(
        shared: Arc<Shared>,
        mut stream: TcpStream,
        peer: SocketAddr,
        mut closed: watch::Receiver<bool>,
    ) {
        let (replace, mut replaced) = watch::channel(false);
        let mut me = Self {
            id: shared.next_id.fetch_add(1, Ordering::Relaxed),
            shared,
            peer,
            session: None,
            replace,
            ended: watch::channel(()).0,
            challenged: false,
            recorded: false,
            volume_db: None,
            track: TrackInfo::default(),
            cover: (None, None),
        };
        debug!("AirPlay receiver: {peer} connected");
        let mut buf = Vec::new();
        let mut chunk = vec![0; 16 * 1024];
        'connection: loop {
            loop {
                let (req, used) = match rtsp::parse(&buf) {
                    Ok(Some(r)) => r,
                    Ok(None) => break,
                    Err(e) => {
                        debug!("AirPlay receiver: {peer}: {e}");
                        break 'connection;
                    }
                };
                buf.drain(..used);
                let teardown = req.method == "TEARDOWN";
                let answer = me.answer(&req).await;
                debug!("AirPlay receiver: {peer}: {} → {}", req.method, answer.code);
                let out = answer.encode(req.header("CSeq"));
                if stream.write_all(&out).await.is_err() || teardown {
                    break 'connection;
                }
            }
            let playing = me.session.as_ref().is_some_and(|s| s.player.is_some());
            tokio::select! {
                () = raised(&mut closed) => break,
                () = raised(&mut replaced) => {
                    debug!("AirPlay receiver: another sender took over from {peer}");
                    break;
                }
                () = tokio::time::sleep(IDLE), if !playing => break,
                r = stream.read(&mut chunk) => match r {
                    Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
                    _ => break,
                },
            }
        }
        me.end().await;
        me.shared.release(me.id);
        if me.challenged && !me.recorded {
            me.shared.note(Some(format!(
                "{} left without playing. It had asked for proof that only a licensed AirPlay \
                 speaker can give",
                peer.ip()
            )));
        }
        debug!("AirPlay receiver: {peer} disconnected");
    }

    /// End the session, and stop what it plays.
    async fn end(&mut self) {
        let Some((tx, task)) = self.session.take().and_then(|s| s.player) else {
            return;
        };
        drop(tx);
        // It ends by itself; not waiting for ever is for a stuck engine.
        let _ = tokio::time::timeout(END_WAIT, task).await;
    }

    async fn set_cover(&mut self, cover: Option<Artwork>, at: Option<u32>) {
        self.cover = (cover.clone(), at);
        self.tell(Command::Cover(cover)).await;
    }

    async fn tell(&self, command: Command) {
        if let Some((tx, _)) = self.session.as_ref().and_then(|s| s.player.as_ref()) {
            let _ = tx.send(command).await;
        }
    }

    async fn answer(&mut self, req: &Request) -> Response {
        // Only a licensed speaker can sign this. Unencrypted senders that
        // do not insist go on without.
        self.challenged |= req.header("Apple-Challenge").is_some();
        match req.method.as_str() {
            "OPTIONS" => Response::ok().with(
                "Public",
                "ANNOUNCE, SETUP, RECORD, PAUSE, FLUSH, TEARDOWN, OPTIONS, GET_PARAMETER, \
                 SET_PARAMETER",
            ),
            "ANNOUNCE" => self.on_announce(req).await,
            "GET_PARAMETER" => self.on_get_parameter(req),
            "SET_PARAMETER" => self.on_set_parameter(req).await,
            "TEARDOWN" => {
                self.end().await;
                Response::ok().with("Connection", "close")
            }
            "SETUP" => self.on_setup(req).await,
            "RECORD" | "FLUSH" | "PAUSE" => {
                if self.session.as_ref().is_none_or(|s| s.player.is_none()) {
                    return Response::new(455);
                }
                let (seq, rtp_time) = req.rtp_info();
                self.tell(Command::Flush(seq)).await;
                if req.method == "RECORD" {
                    self.recorded = true;
                    self.shared.note(None);
                    return Response::ok().with("Audio-Latency", "2205");
                }
                match rtp_time {
                    Some(t) => Response::ok().with("RTP-Info", format!("rtptime={t}")),
                    None => Response::ok(),
                }
            }
            // How some senders check that the speaker is still there.
            "POST" if req.uri.ends_with("/feedback") => Response::ok(),
            _ => Response::new(501),
        }
    }

    async fn on_announce(&mut self, req: &Request) -> Response {
        let announced = match sdp::parse(&req.body) {
            Ok(a) => a,
            Err(e) => {
                info!(
                    "AirPlay receiver: cannot play what {} sends: {e}",
                    self.peer
                );
                let code = match e {
                    SdpError::Encrypted => 406,
                    SdpError::Codec(_) => 415,
                    SdpError::Malformed => 400,
                };
                self.shared.note(Some(match e {
                    SdpError::Encrypted => format!(
                        "{} could not play: it encrypts its audio for licensed AirPlay speakers",
                        self.peer.ip()
                    ),
                    e => format!("{} could not play: {e}", self.peer.ip()),
                }));
                return Response::new(code);
            }
        };
        let snap = self.shared.audio.snapshot();
        let hub = &self.shared.state.receivers;
        if !hub.may_start(&snap, ID, self.peer.ip()) {
            info!(
                "AirPlay receiver: {} is refused: something else is playing",
                self.peer
            );
            return Response::new(453);
        }
        self.end().await;
        let mine = lock(&self.shared.current)
            .as_ref()
            .is_some_and(|c| c.id == self.id);
        if !mine {
            self.shared
                .claim(Current {
                    id: self.id,
                    replace: self.replace.clone(),
                    ended: self.ended.subscribe(),
                })
                .await;
        }
        let name = announced.name.or_else(|| {
            ["X-Apple-Client-Name", "User-Agent"]
                .iter()
                .find_map(|h| req.header(h))
                .map(|n| n.chars().filter(|c| !c.is_control()).take(64).collect())
        });
        self.track = TrackInfo::default();
        self.session = Some(Session {
            format: announced.format,
            sender: SenderInfo {
                address: self.peer.ip().to_canonical(),
                name,
            },
            player: None,
        });
        Response::ok()
    }

    async fn on_setup(&mut self, req: &Request) -> Response {
        let Some(session) = self.session.as_mut().filter(|s| s.player.is_none()) else {
            return Response::new(455);
        };
        let Some(theirs) = req.header("Transport").and_then(rtsp::parse_transport) else {
            return Response::new(461);
        };
        let made = match self.shared.sockets().await {
            Ok(sockets) => PacketDecoder::new(session.format).and_then(|decoder| {
                let ports = sockets.ports().map_err(|e| e.to_string())?;
                Ok((sockets, decoder, ports))
            }),
            Err(e) => Err(e.to_string()),
        };
        let (sockets, decoder, [server, control, timing]) = match made {
            Ok(m) => m,
            Err(e) => {
                warn!("AirPlay receiver: {e}");
                return Response::new(500);
            }
        };
        let (tx, rx) = mpsc::channel(64);
        let player = Player::new(
            self.shared.clone(),
            session,
            decoder,
            theirs,
            self.volume_db,
            self.track.clone(),
            self.cover.0.clone(),
        );
        session.player = Some((tx, tokio::spawn(player.run(sockets, rx))));
        Response::ok()
            .with(
                "Transport",
                format!(
                    "RTP/AVP/UDP;unicast;mode=record;server_port={server};\
                     control_port={control};timing_port={timing}"
                ),
            )
            .with("Session", self.id.to_string())
            .with("Audio-Jack-Status", "connected; type=analog")
    }

    fn on_get_parameter(&self, req: &Request) -> Response {
        let wants_volume = String::from_utf8_lossy(&req.body)
            .lines()
            .any(|l| l.trim() == "volume");
        let mut r = Response::ok();
        if wants_volume {
            let snap = self.shared.audio.snapshot();
            let db = self
                .volume_db
                .unwrap_or_else(|| snap.processing.volume_db.max(MIN_VOLUME_DB));
            r = r.with("Content-Type", "text/parameters");
            r.body = format!("volume: {db:.6}\r\n").into_bytes();
        }
        r
    }

    async fn on_set_parameter(&mut self, req: &Request) -> Response {
        match req.content_type().as_str() {
            "text/parameters" => {
                let rate = self.session.as_ref().map_or(44_100, |s| s.format.rate());
                for (k, v) in rtsp::parameters(&req.body) {
                    match k.as_str() {
                        "volume" => {
                            let Some(db) = v.parse::<f32>().ok().filter(|v| v.is_finite()) else {
                                return Response::new(400);
                            };
                            let db = if db < MIN_VOLUME_DB {
                                MUTED_DB
                            } else {
                                db.min(0.0)
                            };
                            self.volume_db = Some(db);
                            self.tell(Command::Volume(db)).await;
                        }
                        "progress" => {
                            let length = rtsp::progress_duration_ms(&v, rate);
                            if length.is_some() && self.track.duration_ms != length {
                                self.track.duration_ms = length;
                                self.tell(Command::Track(self.track.clone())).await;
                            }
                        }
                        _ => {}
                    }
                }
            }
            "application/x-dmap-tagged" => {
                let last = std::mem::replace(&mut self.track, dmap::read_track(&req.body));
                self.tell(Command::Track(self.track.clone())).await;
                // The cover may come before the titles, at the same RTP
                // time. One from earlier belongs to the last track.
                let same = (&last.title, &last.album) == (&self.track.title, &self.track.album);
                let at = req.rtp_info().1;
                if !same && (at.is_none() || at != self.cover.1) {
                    self.set_cover(None, None).await;
                }
            }
            // `image/none` takes the cover away, and so does one that
            // cannot be shown.
            kind if kind.starts_with("image/") => {
                self.set_cover(Artwork::new(&req.body), req.rtp_info().1)
                    .await;
            }
            _ => {}
        }
        Response::ok()
    }
}

// ===== Audio =====

enum Command {
    Cover(Option<Artwork>),
    /// Start, start again or pause: drop what is queued. Audio carries on
    /// from the packet with this number.
    Flush(Option<u16>),
    /// In dB, or [`MUTED_DB`].
    Volume(f32),
    Track(TrackInfo),
}

struct Sockets {
    audio: UdpSocket,
    control: UdpSocket,
    timing: UdpSocket,
}

impl Sockets {
    fn ports(&self) -> std::io::Result<[u16; 3]> {
        Ok([
            self.audio.local_addr()?.port(),
            self.control.local_addr()?.port(),
            self.timing.local_addr()?.port(),
        ])
    }
}

async fn save_volume(state: AppState, db: f32) {
    state.remember(move |c| c.processing.volume_db = db).await;
}

/// The packet in `buf`, if it came from `peer`.
async fn from_peer(
    peer: IpAddr,
    received: std::io::Result<(usize, SocketAddr)>,
    buf: &[u8],
) -> Option<&[u8]> {
    match received {
        Ok((n, from)) => (from.ip().to_canonical() == peer).then(|| &buf[..n]),
        Err(_) => {
            // Windows reports a port that did not listen this way.
            tokio::time::sleep(Duration::from_millis(5)).await;
            None
        }
    }
}

/// Where the session's audio goes.
enum Output {
    /// Nowhere yet, or no longer: it was refused, or something else was
    /// played instead.
    None,
    Loading(JoinHandle<Result<Loaded, LoadError>>),
    Loaded(Loaded),
}

/// Takes in one session's packets and plays them.
struct Player {
    shared: Arc<Shared>,
    sender: SenderInfo,
    format: Format,
    peer: IpAddr,
    ports: Transport,
    clock: Arc<MonotonicClock>,
    buffer: PacketBuffer,
    timeline: Timeline,
    decoder: PacketDecoder,
    output: Output,
    writer: Option<LiveWriter>,
    /// The frame after the last one handed to the engine.
    next_frame: Option<u32>,
    /// Nothing has been due since the last start or flush, or for a while.
    halted: bool,
    last_audio: Instant,
    last_look: Instant,
    /// Cleared when the session ends, so a load under way is dropped.
    alive: Arc<AtomicBool>,
    volume_db: Option<f32>,
    /// The volume before the sender muted it, and when it did.
    muted_from: Option<(f32, Instant)>,
    unsaved_volume: Option<(f32, Instant)>,
    track: TrackInfo,
    cover: Option<Artwork>,
    lost: u64,
}

impl Player {
    fn new(
        shared: Arc<Shared>,
        session: &Session,
        decoder: PacketDecoder,
        ports: Transport,
        volume_db: Option<f32>,
        track: TrackInfo,
        cover: Option<Artwork>,
    ) -> Self {
        let clock = shared.audio.clock();
        let now = Instant::now();
        Self {
            sender: session.sender.clone(),
            format: session.format,
            peer: session.sender.address,
            ports,
            clock,
            buffer: PacketBuffer::new(session.format.frames()),
            timeline: Timeline::new(session.format.rate()),
            decoder,
            output: Output::None,
            writer: None,
            next_frame: None,
            halted: true,
            last_audio: now,
            last_look: now,
            alive: Arc::new(AtomicBool::new(true)),
            volume_db,
            muted_from: None,
            unsaved_volume: None,
            track,
            cover,
            lost: 0,
            shared,
        }
    }

    /// Until the connection drops its end of `commands`.
    async fn run(mut self, sockets: Sockets, mut commands: mpsc::Receiver<Command>) {
        let (mut a, mut c, mut t) = (vec![0; 65_536], vec![0; 65_536], vec![0; 2048]);
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut ask_time = tokio::time::interval(Duration::from_millis(50));
        ask_time.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut asked = 0;
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None => break,
                    Some(Command::Flush(seq)) => self.flush(seq),
                    Some(Command::Volume(db)) => {
                        self.volume_db = Some(db);
                        if self.is_ours(&self.shared.audio.snapshot()) {
                            self.apply_volume();
                        }
                    }
                    Some(Command::Track(track)) => {
                        self.track = track.clone();
                        if let Output::Loaded(l) = &self.output {
                            self.shared.state.receivers.update_track(&self.shared.state, l, track);
                        }
                    }
                    Some(Command::Cover(cover)) => {
                        self.cover = cover.clone();
                        if let Output::Loaded(l) = &self.output {
                            self.shared.state.receivers.update_artwork(&self.shared.state, l, cover);
                        }
                    }
                },
                r = sockets.audio.recv_from(&mut a) => {
                    if let Some(b) = from_peer(self.peer, r, &a).await {
                        if let Some(p) = packets::parse_audio(b) {
                            self.take_in(&p);
                        }
                    }
                }
                r = sockets.control.recv_from(&mut c) => {
                    if let Some(b) = from_peer(self.peer, r, &c).await {
                        match packets::parse_control(b) {
                            Some(Control::Sync(s)) => {
                                self.timeline.on_sync(&s, self.clock.now_ns());
                            }
                            Some(Control::Resent(p)) => self.take_in(&p),
                            None => {}
                        }
                    }
                }
                r = sockets.timing.recv_from(&mut t) => {
                    if let Some(b) = from_peer(self.peer, r, &t).await {
                        if let Some(reply) = packets::parse_timing(b) {
                            self.timeline.on_reply(&reply, self.clock.now_ns());
                        }
                    }
                }
                _ = ask_time.tick() => {
                    if let Some(port) = self.ports.timing_port {
                        let ntp = self.timeline.request(self.clock.now_ns());
                        let b = packets::timing_request(ntp);
                        let _ = sockets.timing.send_to(&b, (self.peer, port)).await;
                    }
                    asked += 1;
                    if asked == 4 {
                        ask_time = tokio::time::interval_at(
                            tokio::time::Instant::now() + TIMING_EVERY,
                            TIMING_EVERY,
                        );
                    }
                }
                _ = tick.tick() => {
                    let now_ms = self.clock.now_ns() / 1_000_000;
                    while let Some((first, count)) = self.buffer.ask(now_ms) {
                        if let Some(port) = self.ports.control_port {
                            let b = packets::resend_request(first, count);
                            let _ = sockets.control.send_to(&b, (self.peer, port)).await;
                        }
                    }
                    self.play_due();
                    self.look().await;
                }
            }
        }
        self.finish().await;
    }

    fn take_in(&mut self, p: &packets::Audio<'_>) {
        let now = self.clock.now_ns();
        if self
            .buffer
            .insert(p.seq, p.rtp_time, p.payload, now / 1_000_000)
        {
            self.timeline.on_audio(p.rtp_time, now);
        }
    }

    /// Decode what is due and hand it to the engine.
    fn play_due(&mut self) {
        let now = self.clock.now_ns();
        loop {
            let timeline = &self.timeline;
            let due = |t: u32| timeline.heard_at(t).is_some_and(|at| at - LEAD_NS <= now);
            let Some(item) = self.buffer.pop(due) else {
                return;
            };
            if self.halted {
                self.halted = false;
                self.next_frame = None;
                self.begin();
            }
            self.last_audio = Instant::now();
            let channels = self.format.channels();
            let silence = |frames: u32| vec![0.0; frames as usize * channels];
            let (Item::Packet { rtp_time, .. } | Item::Lost { rtp_time }) = item;
            // The sender left a short gap: keep it, or everything after it
            // would play early.
            let gap = self.next_frame.map_or(0, |n| rtp_time.wrapping_sub(n));
            if (1..=self.format.rate() * SILENT.as_millis() as u32 / 1000).contains(&gap) {
                if let Some(w) = &mut self.writer {
                    w.push(&silence(gap), channels, |x| x);
                }
            }
            let hole;
            let samples = match &item {
                Item::Packet { payload, .. } => match self.decoder.decode(payload) {
                    Ok(s) => {
                        if let (Format::Pcm { .. }, n @ 1..) = (self.format, s.len() / channels) {
                            self.buffer.set_frames(n as u32);
                        }
                        s
                    }
                    Err(e) => {
                        debug!("AirPlay receiver: a packet did not decode: {e}");
                        hole = silence(self.format.frames());
                        &hole
                    }
                },
                Item::Lost { .. } => {
                    self.lost += 1;
                    hole = silence(self.buffer.frames());
                    &hole
                }
            };
            self.next_frame = Some(rtp_time.wrapping_add((samples.len() / channels) as u32));
            if let Some(w) = &mut self.writer {
                w.push(samples, channels, |x| x);
            }
        }
    }

    /// Whether what this session loaded is still what is loaded.
    fn is_ours(&self, snap: &EngineSnapshot) -> bool {
        matches!(&self.output, Output::Loaded(l) if l.load_seq == snap.load_seq)
    }

    /// Audio starts: load it, or carry on with what is loaded.
    fn begin(&mut self) {
        let snap = self.shared.audio.snapshot();
        if matches!(self.output, Output::Loading(_)) {
            return;
        }
        if self.is_ours(&snap) {
            if snap.state != PlayState::Playing
                && self
                    .shared
                    .state
                    .receivers
                    .may_start(&snap, ID, self.sender.address)
            {
                // Not waited for: it waits for the audio pushed meanwhile.
                let audio = self.shared.audio.clone();
                let state = self.shared.state.clone();
                tokio::task::spawn_blocking(move || {
                    if let Err(e) = audio.play() {
                        warn!("AirPlay receiver: {e}");
                    }
                    state.events.nudge();
                });
            }
            return;
        }
        let (writer, input) = live::channel(
            self.sender.name.as_deref().unwrap_or("AirPlay"),
            self.format.rate(),
            self.format.channels(),
            QUEUE_MS,
        );
        self.writer = Some(writer);
        let state = self.shared.state.clone();
        let sender = self.sender.clone();
        let track = self.track.clone();
        let alive = self.alive.clone();
        self.output = Output::Loading(tokio::spawn(async move {
            let hub = state.receivers.clone();
            let wanted = move || alive.load(Ordering::Acquire);
            hub.load(&state, ID, sender, track, Audio::Live(input), wanted)
                .await
        }));
    }

    /// Forget what is queued, here and in the engine.
    fn flush(&mut self, first: Option<u16>) {
        self.buffer.flush(first);
        self.timeline.flush();
        if let Some(w) = &mut self.writer {
            w.flush();
        }
        self.halted = true;
        self.hold(&self.shared.audio.snapshot());
    }

    /// Pause the engine while the sender sends nothing.
    fn hold(&self, snap: &EngineSnapshot) {
        if self.halted && self.is_ours(snap) && snap.state == PlayState::Playing {
            self.shared.audio.pause();
            // Drops what the outputs still hold.
            self.shared.audio.seek(0);
            self.shared.state.events.nudge();
        }
    }

    /// See to what changes slowly: loading, other sources, the volume.
    async fn look(&mut self) {
        if let Output::Loading(task) = &mut self.output {
            if !task.is_finished() {
                return;
            }
            let result = task
                .await
                .unwrap_or_else(|e| Err(LoadError::Failed(e.to_string())));
            match result {
                Ok(l) => {
                    self.output = Output::Loaded(l);
                    self.apply_volume();
                    let state = &self.shared.state;
                    state.receivers.update_track(state, &l, self.track.clone());
                    let cover = self.cover.clone();
                    state.receivers.update_artwork(state, &l, cover);
                }
                Err(e) => {
                    info!("AirPlay receiver: {} is not played: {e}", self.peer);
                    self.output = Output::None;
                    self.writer = None;
                }
            }
        }
        if self.last_look.elapsed() < LOOK {
            return;
        }
        self.last_look = Instant::now();
        if self.last_audio.elapsed() > SILENT {
            self.halted = true;
        }
        let snap = self.shared.audio.snapshot();
        if matches!(self.output, Output::Loaded(_)) && !self.is_ours(&snap) {
            debug!("AirPlay receiver: something else is played now");
            self.output = Output::None;
            self.writer = None;
        }
        self.hold(&snap);
        if let Some((db, _)) = self
            .unsaved_volume
            .take_if(|(_, at)| at.elapsed() >= VOLUME_SETTLE)
        {
            save_volume(self.shared.state.clone(), db).await;
        }
    }

    fn set_engine_volume(&self, db: f32) {
        let mut processing = self.shared.audio.snapshot().processing;
        processing.volume_db = db;
        self.shared.audio.set_processing(processing);
        self.shared.state.events.nudge();
    }

    /// Set the engine's volume to what the sender asked for.
    fn apply_volume(&mut self) {
        let Some(db) = self.volume_db else { return };
        if db <= MUTED_DB {
            if self.muted_from.is_none() {
                // One just set may not show on the engine yet.
                let before = match self.unsaved_volume {
                    Some((db, _)) => db,
                    None => self.shared.audio.snapshot().processing.volume_db,
                };
                self.muted_from = Some((before, Instant::now()));
            }
            self.set_engine_volume(*VOLUME_RANGE_DB.start());
        } else {
            self.muted_from = None;
            self.unsaved_volume = Some((db, Instant::now()));
            self.set_engine_volume(db);
        }
    }

    /// The sender is gone: stop what it played and unmute.
    async fn finish(mut self) {
        self.alive.store(false, Ordering::Release);
        self.writer = None;
        let loaded = match std::mem::replace(&mut self.output, Output::None) {
            Output::None => None,
            Output::Loaded(l) => Some(l),
            Output::Loading(task) => task.await.ok().and_then(Result::ok),
        };
        let snap = self.shared.audio.snapshot();
        if loaded.is_some_and(|l| l.load_seq == snap.load_seq) {
            self.shared.audio.stop();
        }
        if let Some((db, at)) = self.muted_from {
            // Unless it was turned up here meanwhile. (Right after muting,
            // the engine may not show it yet.)
            let still_muted = snap.processing.volume_db <= *VOLUME_RANGE_DB.start();
            if still_muted || at.elapsed() < VOLUME_SETTLE {
                self.set_engine_volume(db);
            }
        }
        if let Some((db, _)) = self.unsaved_volume {
            save_volume(self.shared.state.clone(), db).await;
        }
        self.shared.state.events.nudge();
        info!(
            "AirPlay receiver: {} stopped sending ({} packets lost)",
            self.peer, self.lost
        );
    }
}
