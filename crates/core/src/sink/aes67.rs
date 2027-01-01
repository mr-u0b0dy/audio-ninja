// SPDX-License-Identifier: Apache-2.0

//! One AES67 stream: a multichannel sink, `aes67`, sent as RTP (L24, 1 ms
//! packets) to a multicast group, announced with SAP and to RAVENNA
//! equipment ([`ravenna`]), and timed by PTP.
//!
//! Written from public RFCs (RTP 3550, L24 3190, SDP 4566, clock signalling
//! 7273, SAP 2974); the AES67 standard text itself was not used.
//!
//! Timing: a receiver plays the sample stamped `T` (RTP timestamp, on the
//! PTP media clock) at `T` plus its own latency setting. This sink stamps
//! audio due at daemon time `pts` with `T = ptp(pts) − latency`, and sends
//! each packet at about `pts − latency`. Set the receivers' latency (link
//! offset) to the same value, and they play in step with the other sinks.
//!
//! The daemon clock and PTP time can drift apart (when following another
//! grandmaster). The stream stays contiguous: when the stamps would drift by
//! a sample, one sample is repeated or skipped.

pub mod ravenna;

use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tracing::{debug, info, warn};

use super::net::{frames_to_ns, PacedOutput};
use super::{SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use crate::ptp::PtpClock;

/// The sink id of the stream.
pub const ID: &str = "aes67";
/// The usual RTP port of AES67 streams.
pub const DEFAULT_PORT: u16 = 5004;
pub const SAP_PORT: u16 = 9875;
/// SAP's group for administratively scoped IPv4 sessions.
pub const SAP_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 255);
const SAP_INTERVAL: Duration = Duration::from_secs(30);
pub const MAX_CHANNELS: usize = 8;
pub const SAMPLE_RATES: [u32; 2] = [48_000, 96_000];
/// The default receiver latency (link offset) the stamps assume.
pub const DEFAULT_LATENCY_NS: i64 = 10_000_000;
/// Packets go out this long before the receiver's latency starts counting.
const SEND_EARLY_NS: i64 = 500_000;
/// Re-anchor instead of slipping when stamps are this far off (in ms).
const MAX_SLIP_MS: i64 = 10;
const RTP_HEADER: usize = 12;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Debug)]
pub struct Aes67Config {
    /// Where the RTP goes: a multicast group (239.x.y.z:5004) or a unicast address.
    pub dest: SocketAddr,
    /// This machine's address on the audio network; found from the route
    /// to `dest` when not given.
    pub source: Option<Ipv4Addr>,
    pub channels: usize,
    pub name: String,
    pub ttl: u32,
    /// The receiver latency (link offset) the stamps assume.
    pub latency_ns: i64,
    pub payload_type: u8,
    pub sap_dest: SocketAddr,
}

impl Aes67Config {
    pub fn new(dest: SocketAddr, channels: usize, name: &str) -> Self {
        Self {
            dest,
            source: None,
            channels,
            name: name.to_string(),
            ttl: 32,
            latency_ns: DEFAULT_LATENCY_NS,
            payload_type: 96,
            sap_dest: (SAP_GROUP, SAP_PORT).into(),
        }
    }
}

/// The address this machine sends to `dest` from.
pub fn route_source(dest: SocketAddr) -> io::Result<Ipv4Addr> {
    let probe = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    probe.connect(dest)?;
    match probe.local_addr()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Ok(ip),
        _ => Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no IPv4 route to the AES67 destination",
        )),
    }
}

fn udp_from(source: Ipv4Addr, ttl: u32, multicast: bool) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.bind(&SocketAddr::from((source, 0)).into())?;
    if multicast {
        s.set_multicast_ttl_v4(ttl)?;
        s.set_multicast_if_v4(&source)?;
    }
    Ok(s.into())
}

/// The SAP message (RFC 2974) carrying `sdp`; `delete` withdraws it.
pub fn sap_packet(origin: Ipv4Addr, msg_id_hash: u16, sdp: &str, delete: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + sdp.len());
    // V=1, IPv4, not reserved, announce/delete, not encrypted or compressed.
    out.push(0x20 | if delete { 0x04 } else { 0 });
    out.push(0); // no authentication
    out.extend_from_slice(&msg_id_hash.to_be_bytes());
    out.extend_from_slice(&origin.octets());
    out.extend_from_slice(b"application/sdp\0");
    out.extend_from_slice(sdp.as_bytes());
    out
}

/// The stream's SDP (RFC 4566, with RFC 7273 clock attributes).
#[allow(clippy::too_many_arguments)]
pub fn sdp(
    config: &Aes67Config,
    origin: Ipv4Addr,
    session_id: u64,
    version: u64,
    rate: u32,
    grandmaster: Option<String>,
    domain: u8,
) -> String {
    let dest_ip = config.dest.ip();
    let multicast = dest_ip.is_multicast();
    let conn = if multicast {
        format!("{dest_ip}/{}", config.ttl)
    } else {
        dest_ip.to_string()
    };
    let name: String = config.name.chars().filter(|c| !c.is_control()).collect();
    let pt = config.payload_type;
    let mut s = String::new();
    let mut line = |l: String| {
        s.push_str(&l);
        s.push_str("\r\n");
    };
    line("v=0".into());
    line(format!("o=- {session_id} {version} IN IP4 {origin}"));
    line(format!("s={name}"));
    line(format!("c=IN IP4 {conn}"));
    line("t=0 0".into());
    line(format!("a=clock-domain:PTPv2 {domain}"));
    line(format!("m=audio {} RTP/AVP {pt}", config.dest.port()));
    line(format!("a=rtpmap:{pt} L24/{rate}/{}", config.channels));
    line("a=ptime:1".into());
    if let Some(gm) = grandmaster {
        line(format!("a=ts-refclk:ptp=IEEE1588-2008:{gm}:{domain}"));
    }
    line("a=mediaclk:direct=0".into());
    // The same as RAVENNA says it: RTP time 0 is PTP's epoch.
    line("a=sync-time:0".into());
    s
}

/// The AES67 stream: hands out its sink and announces it.
pub struct Aes67Stream {
    clock: Arc<dyn Clock>,
    ptp: Arc<PtpClock>,
    config: Aes67Config,
    source: Ipv4Addr,
    socket: Arc<UdpSocket>,
    sap: UdpSocket,
    session_id: u64,
    /// The SDP's version and the SDP itself, as last asked for.
    description: Mutex<(u64, String)>,
    /// The version last announced with SAP; 0 before the first.
    announced: AtomicU64,
    /// Where RTSP serves the SDP, once it does.
    rtsp: OnceLock<SocketAddr>,
    rate: AtomicU32,
    opens: AtomicUsize,
    problem: Mutex<Option<String>>,
}

impl Aes67Stream {
    pub fn new(
        config: Aes67Config,
        clock: Arc<dyn Clock>,
        ptp: Arc<PtpClock>,
    ) -> io::Result<Arc<Self>> {
        if !(1..=MAX_CHANNELS).contains(&config.channels) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("an AES67 stream has 1 to {MAX_CHANNELS} channels"),
            ));
        }
        let source = match config.source {
            Some(ip) => ip,
            None => route_source(config.dest)?,
        };
        let socket = udp_from(source, config.ttl, config.dest.ip().is_multicast())?;
        let sap = udp_from(source, config.ttl, config.sap_dest.ip().is_multicast())?;
        // NTP-format seconds make a session id that grows across restarts.
        let session_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_secs() + 2_208_988_800);
        Ok(Arc::new(Self {
            clock,
            ptp,
            source,
            socket: Arc::new(socket),
            sap,
            session_id,
            description: Mutex::new((0, String::new())),
            announced: AtomicU64::new(0),
            rtsp: OnceLock::new(),
            rate: AtomicU32::new(SAMPLE_RATES[0]),
            opens: AtomicUsize::new(0),
            problem: Mutex::new(None),
            config,
        }))
    }

    pub fn config(&self) -> &Aes67Config {
        &self.config
    }

    pub fn source(&self) -> Ipv4Addr {
        self.source
    }

    /// The PTP clock that times the stream.
    pub fn ptp(&self) -> &Arc<PtpClock> {
        &self.ptp
    }

    /// Whether a sink is open (speakers are routed to the stream).
    pub fn in_use(&self) -> bool {
        self.opens.load(Ordering::Acquire) > 0
    }

    /// The SDP describing the stream now.
    pub fn current_sdp(&self) -> String {
        self.described().1
    }

    /// The SDP's version, which goes up with every change, and the SDP.
    fn described(&self) -> (u64, String) {
        let mut d = lock(&self.description);
        if d.0 == 0 || self.sdp_with_version(d.0) != d.1 {
            d.0 += 1;
            d.1 = self.sdp_with_version(d.0);
        }
        d.clone()
    }

    /// The session's id in the SDP.
    fn session_id(&self) -> u64 {
        self.session_id
    }

    /// Serve the SDP over RTSP on `listener`, for receivers that find the
    /// stream through [`ravenna::announce`]. Until the task is dropped.
    pub async fn serve_rtsp(self: Arc<Self>, listener: tokio::net::TcpListener) {
        if let Ok(addr) = listener.local_addr() {
            let _ = self.rtsp.set(addr);
        }
        ravenna::serve(listener, self).await;
    }

    /// The address of the SDP over RTSP, while it is served.
    pub fn rtsp_url(&self) -> Option<String> {
        let addr = self.rtsp.get()?;
        Some(ravenna::url(*addr, &self.config.name))
    }

    fn sdp_with_version(&self, version: u64) -> String {
        sdp(
            &self.config,
            self.source,
            self.session_id,
            version,
            self.rate.load(Ordering::Acquire),
            self.ptp.grandmaster().map(|g| g.to_string()),
            self.ptp.domain(),
        )
    }

    fn msg_id_hash(version: u64, session_id: u64) -> u16 {
        let h = (session_id ^ version.wrapping_mul(0x9E37_79B9)) as u16;
        h.max(1)
    }

    /// Announce now if the SDP changed or an interval passed (`force`).
    fn announce(&self, force: bool) {
        let (version, sdp) = self.described();
        if self.announced.swap(version, Ordering::AcqRel) == version && !force {
            return;
        }
        self.send_sap(version, &sdp, false);
    }

    /// Withdraw the announcement (SAP deletion).
    pub fn withdraw(&self) {
        let version = self.announced.load(Ordering::Acquire);
        if version > 0 {
            self.send_sap(version, &self.sdp_with_version(version), true);
        }
    }

    fn send_sap(&self, version: u64, sdp: &str, delete: bool) {
        let hash = Self::msg_id_hash(version, self.session_id);
        let pkt = sap_packet(self.source, hash, sdp, delete);
        if let Err(e) = self.sap.send_to(&pkt, self.config.sap_dest) {
            debug!("SAP announcement failed: {e}");
        }
    }

    /// Announce the stream until the task is dropped: at once, on every
    /// change, and every 30 s.
    pub async fn announce_forever(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut since = Duration::ZERO;
        loop {
            tick.tick().await;
            let force = since.is_zero() || since >= SAP_INTERVAL;
            self.announce(force);
            since = if force {
                Duration::from_secs(1)
            } else {
                since + Duration::from_secs(1)
            };
        }
    }

    fn info(&self) -> SinkInfo {
        let ch = self.config.channels;
        let state = match lock(&self.problem).as_deref() {
            Some(p) => format!(", {p}"),
            None if self.ptp.ptp_ns(self.clock.now_ns()).is_none() => {
                ", waiting for PTP time".to_string()
            }
            None => String::new(),
        };
        SinkInfo {
            id: ID.to_string(),
            name: format!("AES67 stream \"{}\" ({ch} ch{state})", self.config.name),
            kind: SinkKind::Aes67,
            channels: ch,
            capabilities: SinkCapabilities {
                discrete_channels: true,
                max_channels: ch,
                sample_rates: SAMPLE_RATES.to_vec(),
                stereo_zone: false,
            },
            clock_domain: "ptp".to_string(),
            is_default: false,
            codec: None,
            local: None,
        }
    }

    pub fn probe(&self) -> SinkInfo {
        self.info()
    }

    pub fn open(self: &Arc<Self>, sample_rate: u32) -> Result<Aes67Sink, SinkError> {
        if !SAMPLE_RATES.contains(&sample_rate) {
            return Err(SinkError::Open {
                id: ID.to_string(),
                reason: format!("AES67 streams run at 48 or 96 kHz, not {sample_rate} Hz"),
            });
        }
        self.rate.store(sample_rate, Ordering::Release);
        self.opens.fetch_add(1, Ordering::AcqRel);
        let sender = Arc::new(Sender {
            queue: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            alive: AtomicBool::new(true),
        });
        let thread = {
            let (sender, socket, clock, dest) = (
                sender.clone(),
                self.socket.clone(),
                self.clock.clone(),
                self.config.dest,
            );
            std::thread::Builder::new()
                .name("audio-ninja-aes67-send".into())
                .spawn(move || sender.run(&socket, dest, clock.as_ref()))
                .map_err(|e| SinkError::Open {
                    id: ID.to_string(),
                    reason: e.to_string(),
                })?
        };
        let epoch = Arc::new(AtomicU64::new(0));
        let on_flush = {
            let (epoch, sender) = (epoch.clone(), sender.clone());
            Box::new(move || {
                epoch.fetch_add(1, Ordering::AcqRel);
                lock(&sender.queue).clear();
            })
        };
        let paced = PacedOutput::start(
            "audio-ninja-aes67-sink",
            self.clock.clone(),
            sample_rate,
            on_flush,
        );
        Ok(Aes67Sink {
            info: self.info(),
            stream: self.clone(),
            rate: sample_rate,
            channels: self.config.channels,
            frames_per_packet: (sample_rate / 1000) as usize,
            paced,
            sender,
            thread: Some(thread),
            epoch,
            seen_epoch: 0,
            seen_ptp_epoch: self.ptp.epoch(),
            pending: Vec::new(),
            run_pts: 0,
            run_frames: 0,
            counter: None,
            sequence: rand::random(),
            ssrc: rand::random(),
            packet: Vec::new(),
        })
    }
}

static STREAM: OnceLock<Arc<Aes67Stream>> = OnceLock::new();

/// Make `stream` the one the `aes67` sink id refers to. Only the first
/// call takes effect.
pub fn install(stream: Arc<Aes67Stream>) -> Result<(), Arc<Aes67Stream>> {
    STREAM.set(stream)
}

pub fn installed() -> Option<&'static Arc<Aes67Stream>> {
    STREAM.get()
}

/// Sends packets at their time.
struct Sender {
    queue: Mutex<VecDeque<(i64, Vec<u8>)>>,
    wake: Condvar,
    alive: AtomicBool,
}

impl Sender {
    fn push(&self, send_at: i64, packet: Vec<u8>) {
        lock(&self.queue).push_back((send_at, packet));
        self.wake.notify_one();
    }

    fn run(&self, socket: &UdpSocket, dest: SocketAddr, clock: &dyn Clock) {
        let mut q = lock(&self.queue);
        while self.alive.load(Ordering::Acquire) {
            let Some(&(send_at, _)) = q.front() else {
                q = self
                    .wake
                    .wait_timeout(q, Duration::from_millis(50))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            };
            let wait = send_at - clock.now_ns();
            if wait > 100_000 {
                let nap = Duration::from_nanos(wait.min(5_000_000) as u64);
                q = self
                    .wake
                    .wait_timeout(q, nap)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
                continue;
            }
            let (_, pkt) = q.pop_front().expect("front");
            drop(q);
            if let Err(e) = socket.send_to(&pkt, dest) {
                debug!("AES67 send failed: {e}");
            }
            q = lock(&self.queue);
        }
    }
}

/// The AES67 stream as a sink.
pub struct Aes67Sink {
    info: SinkInfo,
    stream: Arc<Aes67Stream>,
    rate: u32,
    channels: usize,
    frames_per_packet: usize,
    paced: PacedOutput,
    sender: Arc<Sender>,
    thread: Option<std::thread::JoinHandle<()>>,
    epoch: Arc<AtomicU64>,
    seen_epoch: u64,
    seen_ptp_epoch: u64,
    /// Interleaved audio not yet packetised; it starts at frame
    /// `run_frames` of the run that began at `run_pts`.
    pending: Vec<f32>,
    run_pts: i64,
    run_frames: u64,
    /// RTP timestamp of the next packet (full width), once anchored.
    counter: Option<u64>,
    sequence: u16,
    ssrc: u32,
    packet: Vec<u8>,
}

impl Aes67Sink {
    fn pending_frames(&self) -> usize {
        self.pending.len() / self.channels
    }

    fn set_problem(&self, problem: Option<&str>) {
        let mut p = lock(&self.stream.problem);
        if p.as_deref() != problem {
            if let Some(text) = problem {
                warn!("AES67 stream: {text}");
            }
            *p = problem.map(str::to_string);
        }
    }

    /// Start over: what is pending is dropped and the next packet re-anchors.
    fn restart(&mut self) {
        self.pending.clear();
        self.counter = None;
    }

    /// Packetise what is pending, as far as whole packets go.
    fn packetise(&mut self) {
        let fpp = self.frames_per_packet;
        let latency = self.stream.config.latency_ns;
        while self.pending_frames() > fpp {
            let pts = self.run_pts + frames_to_ns(self.run_frames, self.rate);
            let Some(ptp) = self.stream.ptp.ptp_ns(pts) else {
                self.set_problem(Some("waiting for PTP time"));
                self.consume(fpp);
                self.counter = None;
                continue;
            };
            self.set_problem(None);
            let ideal = ((ptp - latency).max(0) as i128 * self.rate as i128 / 1_000_000_000) as u64;
            let mut marker = false;
            let counter = match self.counter {
                Some(c)
                    if (ideal as i64 - c as i64).abs() <= MAX_SLIP_MS * self.rate as i64 / 1000 =>
                {
                    c
                }
                _ => {
                    marker = true;
                    ideal
                }
            };
            let diff = ideal as i64 - counter as i64;
            // Late stamps (diff > 0) would play early: repeat a sample.
            // Early stamps (diff < 0) would play late: skip one.
            let (skip, take, repeat) = match diff {
                d if d >= 1 => (0, fpp - 1, true),
                d if d <= -1 => (1, fpp, false),
                _ => (0, fpp, false),
            };
            self.build_packet(counter as u32, marker, skip, take, repeat);
            self.consume(skip + take);
            self.counter = Some(counter + fpp as u64);
            let send_at = pts - latency - SEND_EARLY_NS;
            self.sender.push(send_at, std::mem::take(&mut self.packet));
        }
    }

    fn consume(&mut self, frames: usize) {
        self.pending.drain(..frames * self.channels);
        self.run_frames += frames as u64;
    }

    fn build_packet(
        &mut self,
        timestamp: u32,
        marker: bool,
        skip: usize,
        take: usize,
        repeat: bool,
    ) {
        let ch = self.channels;
        let mut p = Vec::with_capacity(RTP_HEADER + self.frames_per_packet * ch * 3);
        p.push(0x80);
        p.push(self.stream.config.payload_type & 0x7F | if marker { 0x80 } else { 0 });
        p.extend_from_slice(&self.sequence.to_be_bytes());
        p.extend_from_slice(&timestamp.to_be_bytes());
        p.extend_from_slice(&self.ssrc.to_be_bytes());
        self.sequence = self.sequence.wrapping_add(1);
        let mut put = |frame: &[f32]| {
            for &s in frame {
                let v = (s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
                p.extend_from_slice(&v.to_be_bytes()[1..]);
            }
        };
        let start = skip * ch;
        if repeat {
            put(&self.pending[start..start + ch]);
        }
        for f in 0..take {
            let i = start + f * ch;
            put(&self.pending[i..i + ch]);
        }
        self.packet = p;
    }
}

impl SpeakerSink for Aes67Sink {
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
        let pts = self.paced.next_pts(self.lead_ns());
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        let frames = samples.len() / self.channels;
        if frames == 0 {
            return 0;
        }
        let epoch = self.epoch.load(Ordering::Acquire);
        let ptp_epoch = self.stream.ptp.epoch();
        if epoch != self.seen_epoch || ptp_epoch != self.seen_ptp_epoch {
            self.seen_epoch = epoch;
            self.seen_ptp_epoch = ptp_epoch;
            self.restart();
        }
        let expected =
            self.run_pts + frames_to_ns(self.run_frames + self.pending_frames() as u64, self.rate);
        if self.pending.is_empty() || (pts_ns - expected).abs() > 1_000_000 {
            if !self.pending.is_empty() {
                debug!("AES67: audio does not follow on; starting a new run");
            }
            self.restart();
            self.run_pts = pts_ns;
            self.run_frames = 0;
        }
        self.pending
            .extend_from_slice(&samples[..frames * self.channels]);
        self.packetise();
        self.paced.wrote(pts_ns, frames as u64);
        frames
    }

    fn lead_ns(&self) -> i64 {
        self.stream.config.latency_ns + 5_000_000
    }
}

impl Drop for Aes67Sink {
    fn drop(&mut self) {
        self.sender.alive.store(false, Ordering::Release);
        self.sender.wake.notify_all();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.stream.opens.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Log where the stream goes, for the daemon's start-up.
pub fn describe(stream: &Aes67Stream) {
    info!(
        "AES67 stream \"{}\": {} ch L24 to {} from {}, receivers' latency {} ms",
        stream.config.name,
        stream.config.channels,
        stream.config.dest,
        stream.source,
        stream.config.latency_ns / 1_000_000
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sap_header() {
        let p = sap_packet(Ipv4Addr::new(10, 0, 0, 2), 0xABCD, "v=0\r\n", false);
        assert_eq!(&p[..8], &[0x20, 0, 0xAB, 0xCD, 10, 0, 0, 2]);
        assert_eq!(&p[8..24], b"application/sdp\0");
        assert_eq!(&p[24..], b"v=0\r\n");
        assert_eq!(sap_packet(Ipv4Addr::LOCALHOST, 1, "", true)[0], 0x24);
    }

    #[test]
    fn test_sdp_lines() {
        let mut c = Aes67Config::new("239.69.1.2:5004".parse().unwrap(), 8, "Audio Ninja");
        c.payload_type = 97;
        let s = sdp(
            &c,
            Ipv4Addr::new(192, 168, 1, 5),
            3_900_000_000,
            2,
            48_000,
            Some("02-AA-BB-FF-FE-01-02-03".into()),
            0,
        );
        let lines: Vec<&str> = s.split("\r\n").collect();
        assert_eq!(lines[0], "v=0");
        assert!(lines.contains(&"o=- 3900000000 2 IN IP4 192.168.1.5"));
        assert!(lines.contains(&"s=Audio Ninja"));
        assert!(lines.contains(&"c=IN IP4 239.69.1.2/32"));
        assert!(lines.contains(&"m=audio 5004 RTP/AVP 97"));
        assert!(lines.contains(&"a=rtpmap:97 L24/48000/8"));
        assert!(lines.contains(&"a=ptime:1"));
        assert!(lines.contains(&"a=ts-refclk:ptp=IEEE1588-2008:02-AA-BB-FF-FE-01-02-03:0"));
        assert!(lines.contains(&"a=mediaclk:direct=0"));
        assert!(lines.contains(&"a=clock-domain:PTPv2 0"));
        let uni = Aes67Config::new("10.0.0.9:5004".parse().unwrap(), 2, "x");
        assert!(
            sdp(&uni, Ipv4Addr::LOCALHOST, 1, 1, 48_000, None, 0).contains("c=IN IP4 10.0.0.9\r\n")
        );
    }
}
