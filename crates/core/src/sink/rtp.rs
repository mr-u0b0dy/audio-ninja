// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja network speakers: one channel per speaker over RTP.
//!
//! Speakers (`audio-ninja-speaker`, see [`crate::speaker`]) say hello to the
//! [`RtpServer`] on its UDP port; each becomes a sink `rtp:<speaker id>`.
//! Audio leaves the same socket for the address the hellos come from, as
//! L16 with the presentation time of every packet (see
//! [`crate::speaker_proto`]). Speakers keep their clocks in step with the
//! daemon's time-sync service and play each packet when it is due.

use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use tracing::{debug, info};

use super::net::{frames_to_ns, PacedOutput};
use super::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use crate::speaker_proto::{self as proto, Control, MediaPacket};

/// Sink ids of network speakers start with this.
pub const PREFIX: &str = "rtp:";
/// The port speakers say hello to unless told otherwise.
pub const DEFAULT_PORT: u16 = 4850;
/// Audio is sent this long before it is due: enough for Wi-Fi and the
/// speaker's output buffer.
pub const LEAD_NS: i64 = 150_000_000;
/// A speaker that has not said hello for this long is gone.
pub const EXPIRY: Duration = Duration::from_secs(5);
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
    /// Open sinks for this speaker; it is remembered while any is open.
    opens: AtomicUsize,
}

impl Peer {
    fn new(id: &str) -> Self {
        Self {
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

    fn info(&self) -> SinkInfo {
        sink_info(&self.id, &lock(&self.name), self.target().is_some())
    }
}

fn sink_info(id: &str, name: &str, connected: bool) -> SinkInfo {
    let who = if name.is_empty() { id } else { name };
    SinkInfo {
        id: format!("{PREFIX}{id}"),
        name: if connected {
            format!("{who} (network speaker)")
        } else {
            format!("{who} (network speaker, not connected)")
        },
        kind: SinkKind::NetworkSpeaker,
        channels: 1,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: 1,
            sample_rates: SAMPLE_RATES.to_vec(),
            stereo_zone: false,
        },
        // Speakers follow the daemon clock through time sync.
        clock_domain: "audio-ninja".to_string(),
        is_default: false,
    }
}

/// Accepts speakers and hands out their sinks.
pub struct RtpServer {
    clock: Arc<dyn Clock>,
    socket: Arc<UdpSocket>,
    timesync_port: u16,
    peers: Mutex<HashMap<String, Arc<Peer>>>,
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
            Control::Hello { id, name, .. } => {
                let Some(peer) = self.peer(&id) else {
                    debug!("ignoring speaker {id}: {MAX_SPEAKERS} speakers known");
                    return;
                };
                let moved = lock(&peer.addr).replace(from) != Some(from);
                *lock(&peer.name) = name;
                *lock(&peer.last_seen) = Instant::now();
                if moved {
                    info!("network speaker {id} at {from}");
                }
                let welcome = Control::Welcome {
                    timesync_port: self.timesync_port,
                    sample_rate: *lock(&self.current_rate),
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
                .or_insert_with(|| Arc::new(Peer::new(id)))
                .clone(),
        )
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

    /// Describe the sink for speaker `id`, there or not.
    pub fn probe(&self, id: &str) -> SinkInfo {
        match lock(&self.peers).get(id) {
            Some(p) => p.info(),
            None => sink_info(id, "", false),
        }
    }

    /// Open the sink for speaker `id`. It streams whenever the speaker is
    /// there; audio for a missing speaker is paced and dropped.
    pub fn open(&self, id: &str, sample_rate: u32) -> RtpSink {
        let peer = {
            let mut peers = lock(&self.peers);
            peers
                .entry(id.to_string())
                .or_insert_with(|| Arc::new(Peer::new(id)))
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
        RtpSink {
            info: peer.info(),
            rate: sample_rate,
            peer,
            socket: self.socket.clone(),
            paced,
            ssrc: rand::random(),
            sequence: rand::random(),
            timestamp: rand::random(),
            epoch,
            restart,
            packet: MediaPacket {
                sequence: 0,
                timestamp: 0,
                ssrc: 0,
                marker: false,
                pts_ns: 0,
                sample_rate,
                epoch: 0,
                samples: Vec::with_capacity(proto::FRAMES_PER_PACKET),
            },
            buf: Vec::with_capacity(64 + proto::FRAMES_PER_PACKET * 2),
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
                let mut addrs: Vec<_> = info.get_addresses().iter().copied().collect();
                addrs.sort_by_key(|a| !a.is_ipv4());
                if let Some(ip) = addrs.first() {
                    let name = info
                        .get_fullname()
                        .trim_end_matches(SERVICE_TYPE)
                        .trim_end_matches('.')
                        .to_string();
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

/// A one-channel sink streaming to one network speaker.
pub struct RtpSink {
    info: SinkInfo,
    rate: u32,
    peer: Arc<Peer>,
    socket: Arc<UdpSocket>,
    paced: PacedOutput,
    ssrc: u32,
    sequence: u16,
    timestamp: u32,
    epoch: Arc<AtomicU16>,
    /// The next packet starts a new run (sets the marker bit).
    restart: Arc<AtomicBool>,
    packet: MediaPacket,
    buf: Vec<u8>,
}

impl RtpSink {
    /// Whether the speaker is there now.
    pub fn connected(&self) -> bool {
        self.peer.target().is_some()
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
        let pts = self.paced.next_pts(LEAD_NS);
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let target = self.peer.target();
        let epoch = self.epoch.load(Ordering::Acquire);
        let mut offset = 0u64;
        for chunk in samples.chunks(proto::FRAMES_PER_PACKET) {
            if let Some(to) = target {
                let p = &mut self.packet;
                p.sequence = self.sequence;
                p.timestamp = self.timestamp;
                p.ssrc = self.ssrc;
                p.marker = self.restart.swap(false, Ordering::AcqRel);
                p.pts_ns = pts_ns + frames_to_ns(offset, self.rate);
                p.epoch = epoch;
                p.samples.clear();
                p.samples.extend(chunk.iter().map(|&s| proto::to_l16(s)));
                p.encode(&mut self.buf);
                if self.socket.send_to(&self.buf, to).is_err() {
                    self.paced
                        .shared()
                        .device_errors
                        .fetch_add(1, Ordering::Relaxed);
                }
            }
            self.sequence = self.sequence.wrapping_add(1);
            self.timestamp = self.timestamp.wrapping_add(chunk.len() as u32);
            offset += chunk.len() as u64;
        }
        self.paced.wrote(pts_ns, samples.len() as u64);
        samples.len()
    }

    fn lead_ns(&self) -> i64 {
        LEAD_NS
    }
}

impl Drop for RtpSink {
    fn drop(&mut self) {
        self.peer.opens.fetch_sub(1, Ordering::AcqRel);
    }
}
