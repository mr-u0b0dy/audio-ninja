// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja network speakers over RTP: one channel each, or the mix a
//! speaker asks for.
//!
//! Speakers (`audio-ninja-speaker`, see [`crate::speaker`]) say hello to the
//! [`RtpServer`] on its UDP port; each becomes a sink `rtp:<speaker id>`.
//! Audio leaves the same socket for the address the hellos come from, as
//! L16 or, when chosen and the speaker can decode it, Opus, with the
//! presentation time of every packet (see [`crate::speaker_proto`]). Speakers
//! keep their clocks in step with the daemon's time-sync service and play each
//! packet when it is due.
//!
//! A speaker whose hello asks for a mode (see [`crate::listener`]) is listed by
//! [`RtpServer::listeners`] while it is there, and is fed by the sink
//! [`RtpServer::open_listener`] opens. While it asks for a mix, a sink that
//! carries its wired channel sends nothing.

use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use tracing::{debug, info};

use super::codec::{CodecStatus, OpusStream, SinkCodec, OPUS_FRAME, OPUS_RATE};
use super::net::{frames_to_ns, PacedOutput};
use super::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::battery::Battery;
use crate::clock::Clock;
use crate::listener::{ListenerRequest, RenderMode};
use crate::speaker_proto::{self as proto, Control, MediaPacket, Payload};

/// Sink ids of network speakers start with this.
pub const PREFIX: &str = "rtp:";
/// The port speakers say hello to unless told otherwise.
pub const DEFAULT_PORT: u16 = 4850;
/// Audio is sent this long before it is due: enough for Wi-Fi and the
/// speaker's output buffer.
pub const LEAD_NS: i64 = 150_000_000;
/// The part of that for the network. A speaker whose output is slow, such as
/// Bluetooth headphones, gets its audio this long before the output needs it.
const NETWORK_NS: i64 = 100_000_000;
/// Speakers slower than this play late: the room's outputs hold 500 ms, which
/// has to cover the lead and the usual queue.
pub const MAX_LATENCY_MS: u16 = super::MAX_LATENCY_MS as u16;
/// A speaker that has not said hello for this long is gone.
pub const EXPIRY: Duration = Duration::from_secs(5);
/// The codecs this side can send.
pub const CODECS: [SinkCodec; 2] = [SinkCodec::Pcm, SinkCodec::Opus];
/// Most speakers remembered at once; hellos from more are ignored.
pub const MAX_SPEAKERS: usize = 64;
const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One speaker, known from its hellos.
struct Peer {
    id: String,
    name: Mutex<String>,
    addr: Mutex<Option<SocketAddr>>,
    last_seen: Mutex<Instant>,
    /// The codec chosen for this speaker.
    selected: Mutex<SinkCodec>,
    /// Whether its last hello listed Opus; unknown before the first.
    takes_opus: Mutex<Option<bool>>,
    /// What its last hello asked to hear.
    request: Mutex<Option<ListenerRequest>>,
    /// How slow its last hello said its output is.
    latency_ms: AtomicU16,
    /// What its last hello said of its battery.
    battery: Mutex<Option<Battery>>,
    /// Open sinks for this speaker; it is remembered while any is open.
    opens: AtomicUsize,
}

impl Peer {
    fn new(id: &str, codec: SinkCodec) -> Self {
        Self {
            selected: Mutex::new(codec),
            takes_opus: Mutex::new(None),
            request: Mutex::new(None),
            latency_ms: AtomicU16::new(0),
            battery: Mutex::new(None),
            id: id.to_string(),
            name: Mutex::new(String::new()),
            addr: Mutex::new(None),
            last_seen: Mutex::new(Instant::now()),
            opens: AtomicUsize::new(0),
        }
    }

    /// Where to send audio, if the speaker is there.
    fn target(&self) -> Option<SocketAddr> {
        if lock(&self.last_seen).elapsed() > EXPIRY {
            return None;
        }
        *lock(&self.addr)
    }

    /// What the speaker asks to hear, if it is there and asks.
    fn request(&self) -> Option<ListenerRequest> {
        self.target()?;
        lock(&self.request).clone()
    }

    /// How long before it is due the speaker needs its audio.
    fn lead_ns(&self) -> i64 {
        let latency = self.latency_ms.load(Ordering::Relaxed).min(MAX_LATENCY_MS);
        LEAD_NS.max(i64::from(latency) * 1_000_000 + NETWORK_NS)
    }

    /// The codec to send: PCM to a speaker that cannot decode the chosen one.
    fn active(&self) -> SinkCodec {
        match *lock(&self.selected) {
            SinkCodec::Opus if *lock(&self.takes_opus) != Some(false) => SinkCodec::Opus,
            _ => SinkCodec::Pcm,
        }
    }

    fn codec(&self) -> CodecStatus {
        let available = match *lock(&self.takes_opus) {
            Some(false) => vec![SinkCodec::Pcm],
            _ => CODECS.to_vec(),
        };
        // Its own statement: the guard would otherwise live on into
        // `active`, which takes the same lock.
        let selected = *lock(&self.selected);
        CodecStatus {
            selected,
            active: self.active(),
            available,
        }
    }

    /// The speaker as it is now: a mix if it asks for one.
    fn info(&self) -> SinkInfo {
        self.info_as(self.request().map(|r| r.mode).as_ref())
    }

    fn info_as(&self, mode: Option<&RenderMode>) -> SinkInfo {
        sink_info(
            &self.id,
            &lock(&self.name),
            self.target().is_some(),
            mode,
            self.codec(),
        )
    }
}

fn sink_info(
    id: &str,
    name: &str,
    connected: bool,
    mode: Option<&RenderMode>,
    codec: CodecStatus,
) -> SinkInfo {
    let who = if name.is_empty() { id } else { name };
    let mix = mode.is_some_and(RenderMode::is_mix);
    let what = match mode {
        Some(RenderMode::Binaural) => "headphones",
        Some(RenderMode::StereoZone) => "stereo zone",
        _ => "network speaker",
    };
    let channels = if mix { 2 } else { 1 };
    SinkInfo {
        id: format!("{PREFIX}{id}"),
        name: if connected {
            format!("{who} ({what})")
        } else {
            format!("{who} ({what}, not connected)")
        },
        kind: SinkKind::NetworkSpeaker,
        channels,
        capabilities: SinkCapabilities {
            discrete_channels: !mix,
            max_channels: channels,
            sample_rates: SAMPLE_RATES.to_vec(),
            stereo_zone: mode == Some(&RenderMode::StereoZone),
        },
        // Speakers follow the daemon clock through time sync.
        clock_domain: "audio-ninja".to_string(),
        is_default: false,
        codec: Some(codec),
        local: None,
    }
}

/// A speaker that is there and asks for a mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    /// The speaker's id; its sink id is this after [`PREFIX`].
    pub id: String,
    /// Its readable name, the id if it has none.
    pub name: String,
    pub request: ListenerRequest,
}

/// Accepts speakers and hands out their sinks.
pub struct RtpServer {
    clock: Arc<dyn Clock>,
    socket: Arc<UdpSocket>,
    timesync_port: u16,
    peers: Mutex<HashMap<String, Arc<Peer>>>,
    /// Speakers set to a codec other than PCM, there or not.
    codecs: Mutex<HashMap<String, SinkCodec>>,
    current_rate: Mutex<Option<u32>>,
}

impl RtpServer {
    /// Bind the speaker port. `timesync_port` is where speakers find the
    /// daemon's time-sync service, on the same host.
    pub fn bind(
        addr: SocketAddr,
        clock: Arc<dyn Clock>,
        timesync_port: u16,
    ) -> io::Result<Arc<Self>> {
        let socket = UdpSocket::bind(addr)?;
        socket.set_nonblocking(true)?;
        Ok(Arc::new(Self {
            clock,
            socket: Arc::new(socket),
            timesync_port,
            peers: Mutex::new(HashMap::new()),
            codecs: Mutex::new(HashMap::new()),
            current_rate: Mutex::new(None),
        }))
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    /// Answer speakers until the task is dropped.
    pub async fn serve(self: Arc<Self>) -> io::Result<()> {
        let socket = tokio::net::UdpSocket::from_std(self.socket.try_clone()?)?;
        let mut buf = [0u8; proto::MAX_CONTROL_LEN + 1];
        loop {
            let (n, from) = match socket.recv_from(&mut buf).await {
                Ok(r) => r,
                // ICMP port-unreachable from a speaker that went away.
                Err(e) if e.kind() == io::ErrorKind::ConnectionReset => continue,
                Err(e) => return Err(e),
            };
            match proto::decode_control(&buf[..n]) {
                Ok(msg) => self.handle(msg, from, &socket).await,
                Err(e) => debug!("ignoring datagram from {from}: {e}"),
            }
        }
    }

    async fn handle(&self, msg: Control, from: SocketAddr, socket: &tokio::net::UdpSocket) {
        match msg {
            Control::Hello {
                id,
                name,
                codecs,
                mode,
                facing,
                latency_ms,
                battery,
                ..
            } => {
                let request = ListenerRequest::from_hello(mode.as_deref(), facing);
                let Some(peer) = self.peer(&id) else {
                    debug!("ignoring speaker {id}: {MAX_SPEAKERS} speakers known");
                    return;
                };
                let moved = lock(&peer.addr).replace(from) != Some(from);
                *lock(&peer.name) = name;
                *lock(&peer.takes_opus) = Some(codecs.iter().any(|c| c == "opus"));
                let understood = request.as_ref().map(|r| r.mode.to_string());
                let changed = std::mem::replace(&mut *lock(&peer.request), request.clone());
                *lock(&peer.battery) = battery.map(Battery::now);
                *lock(&peer.last_seen) = Instant::now();
                if peer.latency_ms.swap(latency_ms, Ordering::Relaxed) != latency_ms {
                    info!("network speaker {id}: its output needs {latency_ms} ms");
                }
                if changed != request {
                    match &understood {
                        Some(m) => info!("network speaker {id} asks for {m}"),
                        None => info!("network speaker {id} plays what it is wired to"),
                    }
                }
                if moved {
                    info!("network speaker {id} at {from}");
                }
                let welcome = Control::Welcome {
                    timesync_port: self.timesync_port,
                    sample_rate: lock(&self.current_rate).map(|r| match peer.active() {
                        SinkCodec::Opus => OPUS_RATE,
                        _ => r,
                    }),
                    mode: understood,
                };
                let _ = socket.send_to(&proto::encode_control(&welcome), from).await;
            }
            Control::Bye { id } => {
                let mut peers = lock(&self.peers);
                if let Some(peer) = peers.get(&id) {
                    if *lock(&peer.addr) == Some(from) {
                        info!("network speaker {id} left");
                        *lock(&peer.addr) = None;
                        if peer.opens.load(Ordering::Acquire) == 0 {
                            peers.remove(&id);
                        }
                    }
                }
            }
            Control::Welcome { .. } => {}
        }
    }

    /// The speaker `id`, remembered if there is room.
    fn peer(&self, id: &str) -> Option<Arc<Peer>> {
        let mut peers = lock(&self.peers);
        if !peers.contains_key(id) {
            // Make room by forgetting speakers that left and have no sink.
            peers.retain(|_, p| p.target().is_some() || p.opens.load(Ordering::Acquire) > 0);
            if peers.len() >= MAX_SPEAKERS {
                return None;
            }
        }
        Some(
            peers
                .entry(id.to_string())
                .or_insert_with(|| Arc::new(Peer::new(id, self.codec_of(id))))
                .clone(),
        )
    }

    /// The codec chosen for speaker `id`.
    fn codec_of(&self, id: &str) -> SinkCodec {
        lock(&self.codecs).get(id).copied().unwrap_or_default()
    }

    /// Choose the codec for speaker `id`, there or not. An open sink
    /// changes over with the next audio, after a short gap.
    pub fn set_codec(&self, id: &str, codec: SinkCodec) -> CodecStatus {
        {
            let mut codecs = lock(&self.codecs);
            if codec == SinkCodec::default() {
                codecs.remove(id);
            } else {
                codecs.insert(id.to_string(), codec);
            }
        }
        // After the map, so a speaker added meanwhile has the new codec.
        if let Some(peer) = lock(&self.peers).get(id) {
            *lock(&peer.selected) = codec;
            return peer.codec();
        }
        CodecStatus {
            selected: codec,
            active: codec,
            available: CODECS.to_vec(),
        }
    }

    /// Speakers heard from recently.
    pub fn speakers(&self) -> Vec<SinkInfo> {
        let mut out: Vec<SinkInfo> = lock(&self.peers)
            .values()
            .filter(|p| p.target().is_some())
            .map(|p| p.info())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// The batteries of the speakers that are there and have said so, by sink id.
    pub fn batteries(&self) -> Vec<(String, Battery)> {
        let peers = lock(&self.peers);
        let there = peers.values().filter(|p| p.target().is_some());
        there
            .filter_map(|p| Some((format!("{PREFIX}{}", p.id), (*lock(&p.battery))?)))
            .collect()
    }

    /// Speakers that are there and ask for a mode, by id.
    pub fn listeners(&self) -> Vec<Listener> {
        let mut out: Vec<Listener> = lock(&self.peers)
            .values()
            .filter_map(|p| {
                let request = p.request()?;
                let name = lock(&p.name).clone();
                Some(Listener {
                    name: if name.is_empty() { p.id.clone() } else { name },
                    id: p.id.clone(),
                    request,
                })
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// What speaker `id` asks to hear, if it is there and asks.
    pub fn request(&self, id: &str) -> Option<ListenerRequest> {
        lock(&self.peers).get(id)?.request()
    }

    /// Describe the channel wired to speaker `id`, whatever it asks for.
    pub fn probe_wired(&self, id: &str) -> SinkInfo {
        let peer = lock(&self.peers).get(id).cloned();
        peer.map_or_else(|| self.probe(id), |p| p.info_as(None))
    }

    /// Describe the sink for speaker `id`, there or not.
    pub fn probe(&self, id: &str) -> SinkInfo {
        match lock(&self.peers).get(id) {
            Some(p) => p.info(),
            None => sink_info(
                id,
                "",
                false,
                None,
                CodecStatus {
                    selected: self.codec_of(id),
                    active: self.codec_of(id),
                    available: CODECS.to_vec(),
                },
            ),
        }
    }

    /// Open the sink for the channel wired to speaker `id`. It streams
    /// whenever the speaker is there and does not ask for a mix; otherwise
    /// audio is paced and dropped.
    pub fn open(&self, id: &str, sample_rate: u32) -> RtpSink {
        self.open_as(id, None, sample_rate)
    }

    /// Open the sink that carries what speaker `id` asked for. It streams for
    /// as long as the speaker asks for the same.
    pub fn open_listener(&self, id: &str, request: ListenerRequest, sample_rate: u32) -> RtpSink {
        self.open_as(id, Some(request), sample_rate)
    }

    fn open_as(&self, id: &str, serves: Option<ListenerRequest>, sample_rate: u32) -> RtpSink {
        let peer = {
            let mut peers = lock(&self.peers);
            peers
                .entry(id.to_string())
                .or_insert_with(|| Arc::new(Peer::new(id, self.codec_of(id))))
                .clone()
        };
        peer.opens.fetch_add(1, Ordering::AcqRel);
        *lock(&self.current_rate) = Some(sample_rate);

        let epoch = Arc::new(AtomicU16::new(0));
        let restart = Arc::new(AtomicBool::new(true));
        let on_flush = {
            let (epoch, restart) = (epoch.clone(), restart.clone());
            Box::new(move || {
                epoch.fetch_add(1, Ordering::AcqRel);
                restart.store(true, Ordering::Release);
            })
        };
        let paced = PacedOutput::start(
            "audio-ninja-rtp-sink",
            self.clock.clone(),
            sample_rate,
            on_flush,
        );
        let info = peer.info_as(serves.as_ref().map(|r| &r.mode));
        RtpSink {
            channels: info.channels,
            info,
            serves,
            rate: sample_rate,
            codec: peer.active(),
            opus: None,
            opus_epoch: 0,
            peer,
            paced,
            sender: Sender {
                socket: self.socket.clone(),
                ssrc: rand::random(),
                sequence: rand::random(),
                timestamp: rand::random(),
                epoch,
                restart,
                errors: 0,
                buf: Vec::with_capacity(64 + proto::FRAMES_PER_PACKET * 2),
            },
        }
    }
}

static SERVER: OnceLock<Arc<RtpServer>> = OnceLock::new();

/// Make `server` the one `rtp:` sink ids refer to. Only the first call takes
/// effect; later servers are handed back.
pub fn install(server: Arc<RtpServer>) -> Result<(), Arc<RtpServer>> {
    SERVER.set(server)
}

/// The installed server, if network speakers are on.
pub fn installed() -> Option<&'static Arc<RtpServer>> {
    SERVER.get()
}

/// The mDNS service type speakers look for.
pub const SERVICE_TYPE: &str = "_audio-ninja._udp.local.";

/// Announces the speaker port over mDNS, so speakers started without a
/// server address find the daemon. Stops when dropped.
pub struct Advertisement {
    daemon: mdns_sd::ServiceDaemon,
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

/// Advertise a speaker port under `instance` (a readable name).
pub fn advertise(port: u16, instance: &str) -> Result<Advertisement, mdns_sd::Error> {
    let host: String = instance
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let daemon = mdns_sd::ServiceDaemon::new()?;
    let props = HashMap::from([("proto".to_string(), proto::VERSION.to_string())]);
    let service = mdns_sd::ServiceInfo::new(
        SERVICE_TYPE,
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

/// Look for an announced daemon for up to `timeout`; the first one found
/// that speaks this protocol version, with its readable name.
pub fn discover(timeout: Duration) -> Result<Option<(SocketAddr, String)>, mdns_sd::Error> {
    let daemon = mdns_sd::ServiceDaemon::new()?;
    let events = daemon.browse(SERVICE_TYPE)?;
    let deadline = Instant::now() + timeout;
    let mut found = None;
    while found.is_none() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match events.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                let version = info.get_property_val_str("proto");
                if version.is_some_and(|v| v != proto::VERSION.to_string()) {
                    continue;
                }
                // Prefer IPv4: speakers bind to the server's family.
                let mut addrs: Vec<_> = info
                    .get_addresses()
                    .iter()
                    .map(mdns_sd::ScopedIp::to_ip_addr)
                    .collect();
                addrs.sort_by_key(|a| !a.is_ipv4());
                if let Some(ip) = addrs.first() {
                    let name = mdns_sd::instance_name_unescaped(info.get_fullname());
                    found = Some((SocketAddr::new(*ip, info.get_port()), name));
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    Ok(found)
}

/// Numbers media packets and sends them.
struct Sender {
    socket: Arc<UdpSocket>,
    ssrc: u32,
    sequence: u16,
    timestamp: u32,
    epoch: Arc<AtomicU16>,
    /// The next packet starts a new run (sets the marker bit).
    restart: Arc<AtomicBool>,
    /// Packets the socket refused since they were last counted.
    errors: u64,
    buf: Vec<u8>,
}

impl Sender {
    fn send(&mut self, to: SocketAddr, epoch: u16, pts_ns: i64, sample_rate: u32, audio: Payload) {
        let packet = MediaPacket {
            sequence: self.sequence,
            timestamp: self.timestamp,
            ssrc: self.ssrc,
            marker: self.restart.swap(false, Ordering::AcqRel),
            pts_ns,
            sample_rate,
            epoch,
            payload: audio,
        };
        packet.encode(&mut self.buf);
        if self.socket.send_to(&self.buf, to).is_err() {
            self.errors += 1;
        }
        self.skip(packet.frames());
    }

    /// Move on without sending.
    fn skip(&mut self, frames: usize) {
        self.sequence = self.sequence.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(frames as u32);
    }
}

/// A sink streaming one channel, or a stereo mix, to one network speaker.
pub struct RtpSink {
    info: SinkInfo,
    channels: usize,
    /// The request it carries; `None` for the channel wired to the speaker.
    serves: Option<ListenerRequest>,
    rate: u32,
    peer: Arc<Peer>,
    paced: PacedOutput,
    sender: Sender,
    /// What is being sent.
    codec: SinkCodec,
    opus: Option<OpusStream>,
    /// The epoch the Opus stream belongs to.
    opus_epoch: u16,
}

impl RtpSink {
    /// Whether the speaker is there now.
    pub fn connected(&self) -> bool {
        self.peer.target().is_some()
    }

    /// Where to send audio, if the speaker is there to hear this.
    fn target(&self) -> Option<SocketAddr> {
        let wanted = self.peer.request();
        let ours = match &self.serves {
            Some(_) => wanted == self.serves,
            None => !wanted.is_some_and(|r| r.mode.is_mix()),
        };
        self.peer.target().filter(|_| ours)
    }

    fn write_pcm(&mut self, epoch: u16, pts_ns: i64, samples: &[f32]) {
        let target = self.target();
        let mut offset = 0u64;
        let n = self.channels;
        for chunk in samples.chunks(proto::FRAMES_PER_PACKET / n * n) {
            let frames = chunk.len() / n;
            match target {
                Some(to) => {
                    let pts = pts_ns + frames_to_ns(offset, self.rate);
                    let pcm = chunk.iter().map(|&s| proto::to_l16(s)).collect();
                    self.sender
                        .send(to, epoch, pts, self.rate, Payload::pcm(pcm, n));
                }
                None => self.sender.skip(frames),
            }
            offset += frames as u64;
        }
    }

    /// Code `samples`, or at the end of a stream (`None`) what is held back.
    fn write_opus(&mut self, epoch: u16, pts_ns: i64, samples: Option<&[f32]>) {
        let target = self.target();
        let n = self.channels;
        let opus = self
            .opus
            .get_or_insert_with(|| OpusStream::with_channels(self.rate, n));
        if epoch != self.opus_epoch || target.is_none() {
            opus.reset();
            self.opus_epoch = epoch;
        }
        let Some(to) = target else {
            return; // nobody to code for
        };
        let sender = &mut self.sender;
        let mut emit = |pts: i64, packet: &[u8]| {
            debug_assert_eq!(
                opus_pure::packet::samples_48k(packet).ok(),
                Some(OPUS_FRAME)
            );
            sender.send(to, epoch, pts, OPUS_RATE, Payload::opus(packet.to_vec(), n));
        };
        match samples {
            Some(s) => opus.push(pts_ns, s, &mut emit),
            None => opus.finish(&mut emit),
        }
    }

    fn count_errors(&mut self) {
        let n = std::mem::take(&mut self.sender.errors);
        if n > 0 {
            self.paced
                .shared()
                .device_errors
                .fetch_add(n, Ordering::Relaxed);
        }
    }
}

impl SpeakerSink for RtpSink {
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
        let pts = self.paced.next_pts(self.peer.lead_ns());
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        let frames = samples.len() / self.channels;
        if frames == 0 {
            return 0;
        }
        let samples = &samples[..frames * self.channels];
        let codec = self.peer.active();
        if codec != self.codec {
            // A new epoch: the speaker drops what it has queued and starts
            // over with the new codec.
            info!("network speaker {}: {codec} from here on", self.peer.id);
            self.codec = codec;
            self.sender.epoch.fetch_add(1, Ordering::AcqRel);
            self.sender.restart.store(true, Ordering::Release);
        }
        let epoch = self.sender.epoch.load(Ordering::Acquire);
        match codec {
            SinkCodec::Opus => self.write_opus(epoch, pts_ns, Some(samples)),
            _ => self.write_pcm(epoch, pts_ns, samples),
        }
        self.count_errors();
        self.paced.wrote(pts_ns, frames as u64);
        frames
    }

    fn end_of_stream(&mut self) {
        if self.codec == SinkCodec::Opus {
            let epoch = self.sender.epoch.load(Ordering::Acquire);
            self.write_opus(epoch, 0, None);
            self.count_errors();
        }
    }

    fn lead_ns(&self) -> i64 {
        self.peer.lead_ns()
    }
}

impl Drop for RtpSink {
    fn drop(&mut self) {
        self.peer.opens.fetch_sub(1, Ordering::AcqRel);
    }
}
