// SPDX-License-Identifier: Apache-2.0

//! A software PTPv2 (IEEE 1588-2008) ordinary clock, to time AES67 streams.
//!
//! Written from publicly documented message layouts: the 34-byte common
//! header, Sync, Delay_Req, Follow_Up, Delay_Resp and Announce over UDP/IPv4
//! (event port 319, general port 320, group 224.0.1.129), two-step, with
//! end-to-end delay measurement. Timestamps are taken in software, so the
//! clock is good to tens of microseconds, not the sub-microsecond of
//! hardware-timestamped PTP.
//!
//! [`PtpMode::Auto`] leads (acts as grandmaster) unless a better master
//! announces itself, in which case it follows that master, and leads again
//! when the master goes quiet. Followers feed each Delay_Req and the next
//! Sync into the same [`ClockEstimator`] the network speakers use.

use std::cmp::Ordering as CmpOrdering;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::net::UdpSocket;
use tracing::{debug, info, warn};

use crate::clock::{Clock, ClockEstimator, SyncSample};

pub const EVENT_PORT: u16 = 319;
pub const GENERAL_PORT: u16 = 320;
/// The IPv4 group of every PTP domain.
pub const MULTICAST_V4: Ipv4Addr = Ipv4Addr::new(224, 0, 1, 129);
/// TAI − UTC, in seconds, since 2017-01-01.
pub const TAI_UTC_OFFSET_S: i16 = 37;
pub const HEADER_LEN: usize = 34;

pub const SYNC: u8 = 0x0;
pub const DELAY_REQ: u8 = 0x1;
pub const FOLLOW_UP: u8 = 0x8;
pub const DELAY_RESP: u8 = 0x9;
pub const ANNOUNCE: u8 = 0xB;

/// flagField bits.
pub const FLAG_TWO_STEP: u16 = 0x0200;
pub const FLAG_UTC_OFFSET_VALID: u16 = 0x0004;
pub const FLAG_PTP_TIMESCALE: u16 = 0x0008;

/// clockClass of a clock that is not traceable to anything (the default).
const CLASS_DEFAULT: u8 = 248;
const ACCURACY_UNKNOWN: u8 = 0xFE;
const VARIANCE_UNKNOWN: u16 = 0xFFFF;
const TIME_SOURCE_INTERNAL_OSCILLATOR: u8 = 0xA0;
/// Announce intervals without an announce before a master counts as gone.
const ANNOUNCE_TIMEOUT: u32 = 3;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PtpError {
    #[error("message too short")]
    Short,
    #[error("not PTP version 2")]
    Version,
    #[error("message type {0} is not handled")]
    Type(u8),
    #[error("bad timestamp")]
    Timestamp,
}

/// An EUI-64 clock identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ClockIdentity(pub [u8; 8]);

impl ClockIdentity {
    /// A random identity in the EUI-48-derived form (`xx-xx-xx-FF-FE-xx-xx-xx`),
    /// locally administered.
    pub fn random() -> Self {
        let r: [u8; 6] = rand::random();
        Self([
            (r[0] & 0xFC) | 0x02,
            r[1],
            r[2],
            0xFF,
            0xFE,
            r[3],
            r[4],
            r[5],
        ])
    }
}

impl std::fmt::Display for ClockIdentity {
    /// The form SDP's `ts-refclk` uses: `00-1D-C1-FF-FE-12-34-56`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.0.iter().map(|b| format!("{b:02X}")).collect();
        f.write_str(&parts.join("-"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortIdentity {
    pub clock: ClockIdentity,
    pub port: u16,
}

/// A PTP timestamp: 48-bit seconds and nanoseconds, on the PTP (TAI) timescale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timestamp {
    pub secs: u64,
    pub nanos: u32,
}

impl Timestamp {
    pub fn from_ns(ns: i64) -> Self {
        let ns = ns.max(0);
        Self {
            secs: (ns / 1_000_000_000) as u64,
            nanos: (ns % 1_000_000_000) as u32,
        }
    }

    pub fn to_ns(self) -> i64 {
        (self.secs as i64)
            .saturating_mul(1_000_000_000)
            .saturating_add(self.nanos as i64)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub message_type: u8,
    pub domain: u8,
    pub flags: u16,
    /// Scaled nanoseconds (ns × 2¹⁶).
    pub correction: i64,
    pub source: PortIdentity,
    pub sequence: u16,
    pub log_interval: i8,
}

impl Header {
    pub fn correction_ns(&self) -> i64 {
        self.correction >> 16
    }
}

/// What a master says about its grandmaster, compared to choose the best.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnnounceData {
    pub utc_offset: i16,
    pub priority1: u8,
    pub clock_class: u8,
    pub clock_accuracy: u8,
    pub variance: u16,
    pub priority2: u8,
    pub grandmaster: ClockIdentity,
    pub steps_removed: u16,
    pub time_source: u8,
}

impl AnnounceData {
    fn key(&self) -> (u8, u8, u8, u16, u8, ClockIdentity) {
        (
            self.priority1,
            self.clock_class,
            self.clock_accuracy,
            self.variance,
            self.priority2,
            self.grandmaster,
        )
    }
}

/// The dataset comparison of the best master clock algorithm, without the
/// topology tie-breaks: `Less` means `a` is the better grandmaster.
pub fn compare_masters(a: &AnnounceData, b: &AnnounceData) -> CmpOrdering {
    a.key().cmp(&b.key())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Body {
    Sync {
        origin: Timestamp,
    },
    DelayReq {
        origin: Timestamp,
    },
    FollowUp {
        precise_origin: Timestamp,
    },
    DelayResp {
        receive: Timestamp,
        requesting: PortIdentity,
    },
    Announce {
        origin: Timestamp,
        data: AnnounceData,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    pub header: Header,
    pub body: Body,
}

fn put_ts(out: &mut Vec<u8>, ts: Timestamp) {
    out.extend_from_slice(&ts.secs.to_be_bytes()[2..]);
    out.extend_from_slice(&ts.nanos.to_be_bytes());
}

fn get_ts(b: &[u8]) -> Result<Timestamp, PtpError> {
    let mut secs = [0u8; 8];
    secs[2..].copy_from_slice(&b[..6]);
    let nanos = u32::from_be_bytes(b[6..10].try_into().expect("4 bytes"));
    if nanos >= 1_000_000_000 {
        return Err(PtpError::Timestamp);
    }
    Ok(Timestamp {
        secs: u64::from_be_bytes(secs),
        nanos,
    })
}

fn put_port(out: &mut Vec<u8>, p: PortIdentity) {
    out.extend_from_slice(&p.clock.0);
    out.extend_from_slice(&p.port.to_be_bytes());
}

fn get_port(b: &[u8]) -> PortIdentity {
    PortIdentity {
        clock: ClockIdentity(b[..8].try_into().expect("8 bytes")),
        port: u16::from_be_bytes([b[8], b[9]]),
    }
}

impl Message {
    pub fn encode(&self) -> Vec<u8> {
        let (ty, control, len) = match self.body {
            Body::Sync { .. } => (SYNC, 0, 44),
            Body::DelayReq { .. } => (DELAY_REQ, 1, 44),
            Body::FollowUp { .. } => (FOLLOW_UP, 2, 44),
            Body::DelayResp { .. } => (DELAY_RESP, 3, 54),
            Body::Announce { .. } => (ANNOUNCE, 5, 64),
        };
        let h = &self.header;
        let mut out = Vec::with_capacity(len);
        out.push(ty);
        out.push(2); // versionPTP
        out.extend_from_slice(&(len as u16).to_be_bytes());
        out.push(h.domain);
        out.push(0);
        out.extend_from_slice(&h.flags.to_be_bytes());
        out.extend_from_slice(&h.correction.to_be_bytes());
        out.extend_from_slice(&[0; 4]);
        put_port(&mut out, h.source);
        out.extend_from_slice(&h.sequence.to_be_bytes());
        out.push(control);
        out.push(h.log_interval as u8);
        match self.body {
            Body::Sync { origin } | Body::DelayReq { origin } => put_ts(&mut out, origin),
            Body::FollowUp { precise_origin } => put_ts(&mut out, precise_origin),
            Body::DelayResp {
                receive,
                requesting,
            } => {
                put_ts(&mut out, receive);
                put_port(&mut out, requesting);
            }
            Body::Announce { origin, data } => {
                put_ts(&mut out, origin);
                out.extend_from_slice(&data.utc_offset.to_be_bytes());
                out.push(0);
                out.push(data.priority1);
                out.push(data.clock_class);
                out.push(data.clock_accuracy);
                out.extend_from_slice(&data.variance.to_be_bytes());
                out.push(data.priority2);
                out.extend_from_slice(&data.grandmaster.0);
                out.extend_from_slice(&data.steps_removed.to_be_bytes());
                out.push(data.time_source);
            }
        }
        debug_assert_eq!(out.len(), len);
        out
    }

    pub fn decode(b: &[u8]) -> Result<Self, PtpError> {
        if b.len() < HEADER_LEN {
            return Err(PtpError::Short);
        }
        if b[1] & 0x0F != 2 {
            return Err(PtpError::Version);
        }
        let ty = b[0] & 0x0F;
        let need = match ty {
            SYNC | DELAY_REQ | FOLLOW_UP => 44,
            DELAY_RESP => 54,
            ANNOUNCE => 64,
            other => return Err(PtpError::Type(other)),
        };
        let len = u16::from_be_bytes([b[2], b[3]]) as usize;
        if len < need || b.len() < need {
            return Err(PtpError::Short);
        }
        let header = Header {
            message_type: ty,
            domain: b[4],
            flags: u16::from_be_bytes([b[6], b[7]]),
            correction: i64::from_be_bytes(b[8..16].try_into().expect("8 bytes")),
            source: get_port(&b[20..30]),
            sequence: u16::from_be_bytes([b[30], b[31]]),
            log_interval: b[33] as i8,
        };
        let p = &b[HEADER_LEN..];
        let body = match ty {
            SYNC => Body::Sync { origin: get_ts(p)? },
            DELAY_REQ => Body::DelayReq { origin: get_ts(p)? },
            FOLLOW_UP => Body::FollowUp {
                precise_origin: get_ts(p)?,
            },
            DELAY_RESP => Body::DelayResp {
                receive: get_ts(p)?,
                requesting: get_port(&p[10..20]),
            },
            _ => Body::Announce {
                origin: get_ts(p)?,
                data: AnnounceData {
                    utc_offset: i16::from_be_bytes([p[10], p[11]]),
                    priority1: p[13],
                    clock_class: p[14],
                    clock_accuracy: p[15],
                    variance: u16::from_be_bytes([p[16], p[17]]),
                    priority2: p[18],
                    grandmaster: ClockIdentity(p[19..27].try_into().expect("8 bytes")),
                    steps_removed: u16::from_be_bytes([p[27], p[28]]),
                    time_source: p[29],
                },
            },
        };
        Ok(Self { header, body })
    }
}

/// How the clock picks its role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtpMode {
    /// Lead unless a better master is present.
    Auto,
    /// Always lead (grandmaster), whatever else is on the network.
    Lead,
    /// Only follow a master; no time without one.
    Follow,
}

impl std::str::FromStr for PtpMode {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(Self::Auto),
            "lead" => Ok(Self::Lead),
            "follow" => Ok(Self::Follow),
            other => Err(format!("unknown PTP mode {other:?} (auto, lead or follow)")),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PtpConfig {
    pub mode: PtpMode,
    pub domain: u8,
    /// Lower wins. The default, 250, lets any dedicated grandmaster lead.
    pub priority1: u8,
    pub priority2: u8,
    pub event_bind: SocketAddr,
    pub general_bind: SocketAddr,
    pub event_dest: SocketAddr,
    pub general_dest: SocketAddr,
    /// Interface (by its IPv4 address) for multicast.
    pub interface: Ipv4Addr,
    pub sync_interval: Duration,
    pub announce_interval: Duration,
}

impl PtpConfig {
    /// Standard ports and group on the interface with address `interface`.
    pub fn multicast(mode: PtpMode, domain: u8, interface: Ipv4Addr) -> Self {
        let any = Ipv4Addr::UNSPECIFIED;
        Self {
            mode,
            domain,
            priority1: 250,
            priority2: 128,
            event_bind: (any, EVENT_PORT).into(),
            general_bind: (any, GENERAL_PORT).into(),
            event_dest: (MULTICAST_V4, EVENT_PORT).into(),
            general_dest: (MULTICAST_V4, GENERAL_PORT).into(),
            interface,
            sync_interval: Duration::from_millis(125),
            announce_interval: Duration::from_secs(1),
        }
    }
}

fn log2_interval(d: Duration) -> i8 {
    d.as_secs_f64().max(1e-3).log2().round() as i8
}

/// The role the clock plays now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PtpRole {
    /// No master yet (waiting to lead, or with no master to follow).
    Listening,
    Leading,
    Following,
}

#[derive(Clone, Debug, Serialize)]
pub struct PtpStatus {
    pub role: PtpRole,
    pub domain: u8,
    pub identity: String,
    pub grandmaster: Option<String>,
    pub master_address: Option<String>,
    pub synced: bool,
    /// Grandmaster time minus the daemon clock's, while following.
    pub offset_ms: Option<f64>,
    pub path_delay_us: Option<f64>,
}

struct Master {
    port: PortIdentity,
    data: AnnounceData,
    addr: SocketAddr,
    last_announce_ns: i64,
}

struct State {
    role: PtpRole,
    master: Option<Master>,
    estimator: ClockEstimator,
    /// PTP time − daemon time while leading.
    lead_offset: i64,
    since_ns: i64,
    /// Two-step Sync waiting for its Follow_Up: (sequence, local receive time).
    pending_sync: Option<(u16, i64)>,
    /// Delay_Req in flight: (sequence, local send time, master receive time).
    pending_delay: Option<(u16, i64, Option<i64>)>,
}

/// A software PTP ordinary clock.
pub struct PtpClock {
    clock: Arc<dyn Clock>,
    config: PtpConfig,
    identity: PortIdentity,
    state: Mutex<State>,
    /// Bumped whenever the timescale may jump (role or master change).
    epoch: AtomicU64,
    task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// TAI now, in ns since the PTP epoch.
fn tai_now_ns() -> i64 {
    let utc = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as i64;
    utc + TAI_UTC_OFFSET_S as i64 * 1_000_000_000
}

fn bind_udp(bind: SocketAddr, dest: SocketAddr, interface: Ipv4Addr) -> io::Result<UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    socket.bind(&bind.into()).map_err(|e| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            io::Error::new(
                e.kind(),
                format!(
                    "binding UDP port {} needs privileges (root, or CAP_NET_BIND_SERVICE): \
                     PTP uses ports 319 and 320",
                    bind.port()
                ),
            )
        } else {
            io::Error::new(e.kind(), format!("binding {bind}: {e}"))
        }
    })?;
    if let std::net::IpAddr::V4(group) = dest.ip() {
        if group.is_multicast() {
            socket.join_multicast_v4(&group, &interface)?;
            socket.set_multicast_if_v4(&interface)?;
        }
    }
    socket.set_nonblocking(true)?;
    UdpSocket::from_std(socket.into())
}

impl PtpClock {
    /// Bind the sockets and start the clock. Needs a tokio runtime.
    pub fn start(config: PtpConfig, clock: Arc<dyn Clock>) -> io::Result<Arc<Self>> {
        let event = bind_udp(config.event_bind, config.event_dest, config.interface)?;
        let general = bind_udp(config.general_bind, config.general_dest, config.interface)?;
        let now = clock.now_ns();
        let role = if config.mode == PtpMode::Lead {
            PtpRole::Leading
        } else {
            PtpRole::Listening
        };
        let me = Arc::new(Self {
            identity: PortIdentity {
                clock: ClockIdentity::random(),
                port: 1,
            },
            state: Mutex::new(State {
                role,
                master: None,
                estimator: ClockEstimator::new(64),
                lead_offset: tai_now_ns() - now,
                since_ns: now,
                pending_sync: None,
                pending_delay: None,
            }),
            epoch: AtomicU64::new(0),
            task: Mutex::new(None),
            clock,
            config,
        });
        info!(
            "PTP clock {} on domain {} ({:?})",
            me.identity.clock, me.config.domain, me.config.mode
        );
        let runner = me.clone();
        *lock(&me.task) = Some(tokio::spawn(async move {
            runner.run(event, general).await;
        }));
        Ok(me)
    }

    pub fn identity(&self) -> ClockIdentity {
        self.identity.clock
    }

    pub fn domain(&self) -> u8 {
        self.config.domain
    }

    /// Changes whenever PTP time may have jumped against the daemon clock.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// PTP time (ns since the PTP epoch, TAI) at daemon time `engine_ns`,
    /// if the clock has a timescale yet.
    pub fn ptp_ns(&self, engine_ns: i64) -> Option<i64> {
        let s = lock(&self.state);
        match s.role {
            PtpRole::Leading => Some(engine_ns + s.lead_offset),
            PtpRole::Following if s.estimator.is_synced() => s.estimator.to_remote(engine_ns),
            _ => None,
        }
    }

    /// The grandmaster the time comes from.
    pub fn grandmaster(&self) -> Option<ClockIdentity> {
        let s = lock(&self.state);
        match s.role {
            PtpRole::Leading => Some(self.identity.clock),
            PtpRole::Following => s.master.as_ref().map(|m| m.data.grandmaster),
            PtpRole::Listening => None,
        }
    }

    pub fn status(&self) -> PtpStatus {
        let s = lock(&self.state);
        let now = self.clock.now_ns();
        let following = s.role == PtpRole::Following;
        PtpStatus {
            role: s.role,
            domain: self.config.domain,
            identity: self.identity.clock.to_string(),
            grandmaster: match s.role {
                PtpRole::Leading => Some(self.identity.clock.to_string()),
                PtpRole::Following => s.master.as_ref().map(|m| m.data.grandmaster.to_string()),
                PtpRole::Listening => None,
            },
            master_address: s.master.as_ref().map(|m| m.addr.ip().to_string()),
            synced: s.role == PtpRole::Leading || (following && s.estimator.is_synced()),
            offset_ms: following
                .then(|| s.estimator.offset_ns(now))
                .flatten()
                .map(|o| o as f64 / 1e6),
            path_delay_us: following
                .then(|| s.estimator.min_delay_ns())
                .flatten()
                .map(|d| d as f64 / 2e3),
        }
    }

    fn own_announce(&self) -> AnnounceData {
        AnnounceData {
            utc_offset: TAI_UTC_OFFSET_S,
            priority1: self.config.priority1,
            clock_class: CLASS_DEFAULT,
            clock_accuracy: ACCURACY_UNKNOWN,
            variance: VARIANCE_UNKNOWN,
            priority2: self.config.priority2,
            grandmaster: self.identity.clock,
            steps_removed: 0,
            time_source: TIME_SOURCE_INTERNAL_OSCILLATOR,
        }
    }

    fn header(&self, message_type: u8, flags: u16, sequence: u16, log_interval: i8) -> Header {
        Header {
            message_type,
            domain: self.config.domain,
            flags,
            correction: 0,
            source: self.identity,
            sequence,
            log_interval,
        }
    }

    fn set_role(&self, s: &mut State, role: PtpRole, master: Option<Master>) {
        if role == PtpRole::Leading && s.role != PtpRole::Leading {
            // Continue from the time we were following, if we had it, so
            // the timescale does not jump needlessly.
            let now = self.clock.now_ns();
            if let Some(remote) = s
                .estimator
                .to_remote(now)
                .filter(|_| s.estimator.is_synced())
            {
                s.lead_offset = remote - now;
            }
        }
        match (&role, &master) {
            (PtpRole::Following, Some(m)) => info!(
                "PTP: following grandmaster {} via {}",
                m.data.grandmaster,
                m.addr.ip()
            ),
            (PtpRole::Leading, _) => info!("PTP: leading as grandmaster {}", self.identity.clock),
            _ => info!("PTP: no master"),
        }
        s.role = role;
        s.master = master;
        s.estimator.reset();
        s.pending_sync = None;
        s.pending_delay = None;
        s.since_ns = self.clock.now_ns();
        self.epoch.fetch_add(1, Ordering::AcqRel);
    }

    async fn run(self: Arc<Self>, event: UdpSocket, general: UdpSocket) {
        let mut sync_tick = tokio::time::interval(self.config.sync_interval);
        let mut announce_tick = tokio::time::interval(self.config.announce_interval);
        let sync_log = log2_interval(self.config.sync_interval);
        let announce_log = log2_interval(self.config.announce_interval);
        let (mut sync_seq, mut announce_seq, mut delay_seq) = (0u16, 0u16, 0u16);
        let (mut ebuf, mut gbuf) = ([0u8; 256], [0u8; 256]);
        loop {
            tokio::select! {
                r = event.recv_from(&mut ebuf) => {
                    let now = self.clock.now_ns();
                    let Ok((n, from)) = r else { continue };
                    let Ok(msg) = Message::decode(&ebuf[..n]) else { continue };
                    if let Some(reply) = self.on_event(msg, from, now, &mut delay_seq) {
                        let (dest, bytes, is_event) = reply;
                        let sock = if is_event { &event } else { &general };
                        if is_event {
                            // A Delay_Req: its send time is t3.
                            let t3 = self.clock.now_ns();
                            if let Some(p) = lock(&self.state).pending_delay.as_mut() {
                                p.1 = t3;
                            }
                        }
                        let _ = sock.send_to(&bytes, dest).await;
                    }
                }
                r = general.recv_from(&mut gbuf) => {
                    let now = self.clock.now_ns();
                    let Ok((n, from)) = r else { continue };
                    let Ok(msg) = Message::decode(&gbuf[..n]) else { continue };
                    if let Some(req) = self.on_general(msg, from, now, &mut delay_seq) {
                        let t3 = self.clock.now_ns();
                        if let Some(p) = lock(&self.state).pending_delay.as_mut() {
                            p.1 = t3;
                        }
                        let _ = event.send_to(&req, self.config.event_dest).await;
                    }
                }
                _ = sync_tick.tick() => {
                    if lock(&self.state).role != PtpRole::Leading {
                        continue;
                    }
                    sync_seq = sync_seq.wrapping_add(1);
                    let sync = Message {
                        header: self.header(SYNC, FLAG_TWO_STEP | FLAG_PTP_TIMESCALE, sync_seq, sync_log),
                        body: Body::Sync { origin: Timestamp::default() },
                    };
                    let bytes = sync.encode();
                    let Some(t1) = self.ptp_ns(self.clock.now_ns()) else { continue };
                    if let Err(e) = event.send_to(&bytes, self.config.event_dest).await {
                        debug!("PTP sync send failed: {e}");
                        continue;
                    }
                    let follow = Message {
                        header: self.header(FOLLOW_UP, FLAG_PTP_TIMESCALE, sync_seq, sync_log),
                        body: Body::FollowUp { precise_origin: Timestamp::from_ns(t1) },
                    };
                    let _ = general.send_to(&follow.encode(), self.config.general_dest).await;
                }
                _ = announce_tick.tick() => {
                    let now = self.clock.now_ns();
                    self.check_timeouts(now);
                    if lock(&self.state).role != PtpRole::Leading {
                        continue;
                    }
                    announce_seq = announce_seq.wrapping_add(1);
                    let announce = Message {
                        header: self.header(
                            ANNOUNCE,
                            FLAG_PTP_TIMESCALE | FLAG_UTC_OFFSET_VALID,
                            announce_seq,
                            announce_log,
                        ),
                        body: Body::Announce { origin: Timestamp::default(), data: self.own_announce() },
                    };
                    let _ = general.send_to(&announce.encode(), self.config.general_dest).await;
                }
            }
        }
    }

    fn timeout_ns(&self) -> i64 {
        self.config.announce_interval.as_nanos() as i64 * ANNOUNCE_TIMEOUT as i64
    }

    fn check_timeouts(&self, now: i64) {
        let mut s = lock(&self.state);
        match s.role {
            PtpRole::Following => {
                let quiet = s
                    .master
                    .as_ref()
                    .is_none_or(|m| now - m.last_announce_ns > self.timeout_ns());
                if quiet {
                    warn!("PTP: master went quiet");
                    let next = if self.config.mode == PtpMode::Auto {
                        PtpRole::Leading
                    } else {
                        PtpRole::Listening
                    };
                    self.set_role(&mut s, next, None);
                }
            }
            PtpRole::Listening
                if self.config.mode == PtpMode::Auto && now - s.since_ns > self.timeout_ns() =>
            {
                self.set_role(&mut s, PtpRole::Leading, None);
            }
            _ => {}
        }
    }

    fn mine(&self, msg: &Message) -> bool {
        msg.header.domain == self.config.domain && msg.header.source.clock != self.identity.clock
    }

    /// An event message (Sync, Delay_Req). Returns a reply to send: (dest,
    /// bytes, on the event socket?).
    fn on_event(
        &self,
        msg: Message,
        from: SocketAddr,
        now: i64,
        delay_seq: &mut u16,
    ) -> Option<(SocketAddr, Vec<u8>, bool)> {
        if !self.mine(&msg) {
            return None;
        }
        let mut s = lock(&self.state);
        match msg.body {
            Body::DelayReq { .. } if s.role == PtpRole::Leading => {
                let t4 = now + s.lead_offset;
                let resp = Message {
                    header: Header {
                        correction: 0,
                        ..self.header(
                            DELAY_RESP,
                            FLAG_PTP_TIMESCALE,
                            msg.header.sequence,
                            log2_interval(self.config.sync_interval),
                        )
                    },
                    body: Body::DelayResp {
                        receive: Timestamp::from_ns(t4),
                        requesting: msg.header.source,
                    },
                };
                debug!("PTP delay request from {from}");
                Some((self.config.general_dest, resp.encode(), false))
            }
            Body::Sync { origin } if self.is_from_master(&s, &msg) => {
                if msg.header.flags & FLAG_TWO_STEP != 0 {
                    s.pending_sync = Some((msg.header.sequence, now));
                    None
                } else {
                    let t1 = wire_time(origin, &msg.header)?;
                    self.on_sync_time(&mut s, t1, now, delay_seq)
                        .map(|req| (self.config.event_dest, req, true))
                }
            }
            _ => None,
        }
    }

    /// A general message (Follow_Up, Delay_Resp, Announce). Returns a
    /// Delay_Req to send, if one is due.
    fn on_general(
        &self,
        msg: Message,
        from: SocketAddr,
        now: i64,
        delay_seq: &mut u16,
    ) -> Option<Vec<u8>> {
        if !self.mine(&msg) {
            return None;
        }
        let mut s = lock(&self.state);
        match msg.body {
            Body::Announce { data, .. } => {
                self.on_announce(&mut s, msg.header.source, data, from, now);
                None
            }
            Body::FollowUp { precise_origin } if self.is_from_master(&s, &msg) => {
                let (seq, t2) = s.pending_sync?;
                if seq != msg.header.sequence {
                    return None;
                }
                s.pending_sync = None;
                let t1 = wire_time(precise_origin, &msg.header)?;
                self.on_sync_time(&mut s, t1, t2, delay_seq)
            }
            Body::DelayResp {
                receive,
                requesting,
            } if self.is_from_master(&s, &msg) && requesting == self.identity => {
                if let Some(p) = s.pending_delay.as_mut() {
                    if p.0 == msg.header.sequence {
                        p.2 = wire_time(receive, &msg.header);
                    }
                }
                None
            }
            _ => None,
        }
    }

    fn is_from_master(&self, s: &State, msg: &Message) -> bool {
        s.role == PtpRole::Following
            && s.master
                .as_ref()
                .is_some_and(|m| m.port == msg.header.source)
    }

    fn on_announce(
        &self,
        s: &mut State,
        port: PortIdentity,
        data: AnnounceData,
        addr: SocketAddr,
        now: i64,
    ) {
        if self.config.mode == PtpMode::Lead {
            return;
        }
        let candidate = Master {
            port,
            data,
            addr,
            last_announce_ns: now,
        };
        match s.role {
            PtpRole::Following => {
                let current = s.master.as_mut().expect("following has a master");
                if current.port == port {
                    current.data = data;
                    current.last_announce_ns = now;
                } else if compare_masters(&data, &current.data) == CmpOrdering::Less {
                    self.set_role(s, PtpRole::Following, Some(candidate));
                }
            }
            PtpRole::Leading => {
                if compare_masters(&data, &self.own_announce()) == CmpOrdering::Less {
                    self.set_role(s, PtpRole::Following, Some(candidate));
                }
            }
            PtpRole::Listening => {
                let worse_than_us = self.config.mode == PtpMode::Auto
                    && compare_masters(&data, &self.own_announce()) != CmpOrdering::Less;
                if !worse_than_us {
                    self.set_role(s, PtpRole::Following, Some(candidate));
                }
            }
        }
    }

    /// A Sync's times are known (t1 on the master, t2 here): complete the
    /// last delay measurement with it and start the next.
    fn on_sync_time(
        &self,
        s: &mut State,
        t1: i64,
        t2: i64,
        delay_seq: &mut u16,
    ) -> Option<Vec<u8>> {
        if let Some((_, t3, Some(t4))) = s.pending_delay.take() {
            // Delay_Req leg first (sent t3 here, received t4 there), then
            // this Sync's leg (sent t1 there, received t2 here).
            let sample = SyncSample {
                t1: t3,
                t2: t4,
                t3: t1,
                t4: t2,
            };
            if !s.estimator.add(sample) {
                debug!("PTP: rejected sample {sample:?}");
            }
        }
        *delay_seq = delay_seq.wrapping_add(1);
        let now = self.clock.now_ns();
        s.pending_delay = Some((*delay_seq, now, None));
        let req = Message {
            header: self.header(DELAY_REQ, 0, *delay_seq, 0x7F),
            body: Body::DelayReq {
                origin: Timestamp::default(),
            },
        };
        Some(req.encode())
    }
}

impl PtpClock {
    /// Stop taking part in PTP (the running task holds the clock, so
    /// dropping it alone does not stop it).
    pub fn stop(&self) {
        if let Some(t) = lock(&self.task).take() {
            t.abort();
        }
    }
}

/// A received timestamp plus the message's correction, in ns; `None` when
/// they do not fit (both come from the network).
fn wire_time(ts: Timestamp, header: &Header) -> Option<i64> {
    let ns = i64::try_from(ts.secs as i128 * 1_000_000_000 + ts.nanos as i128).ok()?;
    ns.checked_add(header.correction_ns())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(b: u8) -> PortIdentity {
        PortIdentity {
            clock: ClockIdentity([b; 8]),
            port: 1,
        }
    }

    fn data(p1: u8, class: u8, gm: u8) -> AnnounceData {
        AnnounceData {
            utc_offset: 37,
            priority1: p1,
            clock_class: class,
            clock_accuracy: 0x21,
            variance: 0x4E5D,
            priority2: 128,
            grandmaster: ClockIdentity([gm; 8]),
            steps_removed: 0,
            time_source: 0x20,
        }
    }

    #[test]
    fn test_messages_round_trip_with_their_sizes() {
        let header = |ty| Header {
            message_type: ty,
            domain: 0,
            flags: FLAG_TWO_STEP,
            correction: 5 << 16,
            source: port(3),
            sequence: 0xBEEF,
            log_interval: -3,
        };
        let ts = Timestamp {
            secs: 1_800_000_000,
            nanos: 123_456_789,
        };
        let cases = [
            (Body::Sync { origin: ts }, 44),
            (Body::DelayReq { origin: ts }, 44),
            (Body::FollowUp { precise_origin: ts }, 44),
            (
                Body::DelayResp {
                    receive: ts,
                    requesting: port(9),
                },
                54,
            ),
            (
                Body::Announce {
                    origin: ts,
                    data: data(128, 6, 7),
                },
                64,
            ),
        ];
        for (body, len) in cases {
            let ty = match body {
                Body::Sync { .. } => SYNC,
                Body::DelayReq { .. } => DELAY_REQ,
                Body::FollowUp { .. } => FOLLOW_UP,
                Body::DelayResp { .. } => DELAY_RESP,
                Body::Announce { .. } => ANNOUNCE,
            };
            let msg = Message {
                header: header(ty),
                body,
            };
            let bytes = msg.encode();
            assert_eq!(bytes.len(), len);
            assert_eq!(u16::from_be_bytes([bytes[2], bytes[3]]) as usize, len);
            assert_eq!(bytes[1], 2);
            assert_eq!(Message::decode(&bytes), Ok(msg));
        }
        let mut bad = Message {
            header: header(SYNC),
            body: Body::Sync { origin: ts },
        }
        .encode();
        assert_eq!(Message::decode(&bad[..40]), Err(PtpError::Short));
        bad[1] = 1;
        assert_eq!(Message::decode(&bad), Err(PtpError::Version));
        bad[1] = 2;
        bad[0] = 0xD;
        assert_eq!(Message::decode(&bad), Err(PtpError::Type(0xD)));
    }

    #[test]
    fn test_wire_time_refuses_what_does_not_fit() {
        let header = |correction_ns: i64| Header {
            message_type: 0,
            domain: 0,
            flags: 0,
            correction: correction_ns << 16,
            source: PortIdentity {
                clock: ClockIdentity([0; 8]),
                port: 1,
            },
            sequence: 0,
            log_interval: 0,
        };
        let ts = |secs: u64, nanos: u32| Timestamp { secs, nanos };
        assert_eq!(wire_time(ts(2, 5), &header(10)), Some(2_000_000_015));
        assert_eq!(wire_time(ts(2, 5), &header(-10)), Some(1_999_999_995));
        // 48-bit seconds past i64 nanoseconds, and corrections that overflow.
        assert_eq!(wire_time(ts((1 << 48) - 1, 0), &header(0)), None);
        assert_eq!(wire_time(ts(9_223_372_036, 854_775_807), &header(1)), None);
        assert_eq!(
            wire_time(ts(0, 0), &header(i64::MIN >> 16)),
            Some(i64::MIN >> 16)
        );
    }

    #[test]
    fn test_header_layout() {
        let msg = Message {
            header: Header {
                message_type: FOLLOW_UP,
                domain: 3,
                flags: FLAG_PTP_TIMESCALE,
                correction: -1,
                source: port(0xAB),
                sequence: 7,
                log_interval: -3,
            },
            body: Body::FollowUp {
                precise_origin: Timestamp { secs: 1, nanos: 2 },
            },
        };
        let b = msg.encode();
        assert_eq!(b[0], 0x08);
        assert_eq!(b[4], 3, "domain");
        assert_eq!(&b[6..8], &[0x00, 0x08], "flags");
        assert_eq!(&b[8..16], &[0xFF; 8], "correction");
        assert_eq!(&b[20..28], &[0xAB; 8], "clock identity");
        assert_eq!(&b[28..30], &[0, 1], "port");
        assert_eq!(&b[30..32], &[0, 7], "sequence");
        assert_eq!(b[32], 2, "controlField of Follow_Up");
        assert_eq!(b[33], 0xFD, "logMessageInterval -3");
        assert_eq!(&b[34..44], &[0, 0, 0, 0, 0, 1, 0, 0, 0, 2]);
    }

    #[test]
    fn test_master_comparison_order() {
        use CmpOrdering::*;
        assert_eq!(
            compare_masters(&data(1, 248, 9), &data(2, 6, 1)),
            Less,
            "priority1 first"
        );
        assert_eq!(
            compare_masters(&data(128, 6, 9), &data(128, 248, 1)),
            Less,
            "then class"
        );
        assert_eq!(
            compare_masters(&data(128, 6, 1), &data(128, 6, 2)),
            Less,
            "identity last"
        );
        let mut a = data(128, 6, 5);
        a.priority2 = 1;
        assert_eq!(
            compare_masters(&a, &data(128, 6, 5)),
            Less,
            "priority2 before identity"
        );
    }

    #[test]
    fn test_identity_and_timestamps() {
        let id = ClockIdentity::random();
        assert_eq!(id.0[3..5], [0xFF, 0xFE]);
        assert_eq!(id.0[0] & 0x03, 0x02, "locally administered, unicast");
        assert_eq!(
            ClockIdentity([0, 0x1D, 0xC1, 0xFF, 0xFE, 0x12, 0x34, 0x56]).to_string(),
            "00-1D-C1-FF-FE-12-34-56"
        );
        let ns = 1_800_000_000_123_456_789;
        assert_eq!(Timestamp::from_ns(ns).to_ns(), ns);
        assert_eq!(log2_interval(Duration::from_millis(125)), -3);
        assert_eq!(log2_interval(Duration::from_secs(2)), 1);
        assert_eq!("follow".parse::<PtpMode>(), Ok(PtpMode::Follow));
        assert!("boss".parse::<PtpMode>().is_err());
    }
}
