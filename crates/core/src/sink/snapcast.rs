// SPDX-License-Identifier: Apache-2.0

//! A Snapcast server: every connected snapclient becomes a one-channel sink.
//!
//! Implemented from the Snapcast binary protocol document
//! (`doc/binary_protocol.md` in the Snapcast repository); no Snapcast code is
//! used. A client connects over TCP, sends `Hello`, and receives the server
//! settings and a codec header. It keeps its clock in step with the server's
//! by exchanging `Time` messages, and plays each wire chunk at
//! `timestamp + bufferMs` on the server clock.
//!
//! The server clock is the engine clock. A chunk whose first frame is due at
//! `pts` is stamped `pts − bufferMs`, so every client plays it at `pts`: the
//! moment the engine's timeline has it due, the same as the local sinks.
//!
//! Audio goes out as mono 16-bit PCM. Sinks are named `snapcast:<client id>`,
//! where the client id is the one the client sends (its MAC address unless
//! set with snapclient's `--hostID`), with `#<instance>` added for a second
//! instance on one host.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tracing::{debug, info};

use super::net::PacedOutput;
use super::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use proto::Hello;

/// Sink ids of Snapcast clients start with this.
pub const PREFIX: &str = "snapcast:";
/// The port snapclient connects to unless told otherwise.
pub const DEFAULT_PORT: u16 = 1704;
/// The server buffer announced to clients: a chunk stamped `t` is played at
/// `t + BUFFER_MS` on the server clock.
pub const BUFFER_MS: i64 = 1000;
/// Audio is sent this long before it is due, so it reaches each client and
/// passes its output buffer in time.
pub const LEAD_NS: i64 = 250_000_000;

const DEFAULT_RATE: u32 = 48_000;
const MAX_CONNECTIONS: usize = 64;
const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Clients keep syncing time while connected; one silent this long is gone
/// (or holding a slot).
const IDLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Messages waiting for one client's socket: ~10 s of 1024-frame chunks.
const QUEUE_LEN: usize = 512;
const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

/// Message layouts of the Snapcast binary protocol (all little-endian).
pub mod proto {
    use std::io;

    use serde::{Deserialize, Serialize};
    use tokio::io::{AsyncRead, AsyncReadExt};

    /// Size of the base header that starts every message.
    pub const BASE_LEN: usize = 26;
    /// Larger typed messages are refused, so a peer cannot make us allocate.
    pub const MAX_PAYLOAD: u32 = 1 << 20;

    pub const CODEC_HEADER: u16 = 1;
    pub const WIRE_CHUNK: u16 = 2;
    pub const SERVER_SETTINGS: u16 = 3;
    pub const TIME: u16 = 4;
    pub const HELLO: u16 = 5;
    pub const CLIENT_INFO: u16 = 7;
    pub const ERROR: u16 = 8;

    /// The base header. Timestamps are kept in ns and sent as seconds plus
    /// microseconds, so they round to whole microseconds on the wire.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Base {
        pub kind: u16,
        pub id: u16,
        pub refers_to: u16,
        pub sent_ns: i64,
        pub received_ns: i64,
        /// Bytes of the typed message that follows.
        pub size: u32,
    }

    impl Base {
        pub fn encode(&self) -> [u8; BASE_LEN] {
            let mut b = [0u8; BASE_LEN];
            b[0..2].copy_from_slice(&self.kind.to_le_bytes());
            b[2..4].copy_from_slice(&self.id.to_le_bytes());
            b[4..6].copy_from_slice(&self.refers_to.to_le_bytes());
            put_tv(&mut b[6..14], self.sent_ns);
            put_tv(&mut b[14..22], self.received_ns);
            b[22..26].copy_from_slice(&self.size.to_le_bytes());
            b
        }

        pub fn decode(b: &[u8; BASE_LEN]) -> Self {
            Self {
                kind: u16::from_le_bytes([b[0], b[1]]),
                id: u16::from_le_bytes([b[2], b[3]]),
                refers_to: u16::from_le_bytes([b[4], b[5]]),
                sent_ns: get_tv(&b[6..14]),
                received_ns: get_tv(&b[14..22]),
                size: u32::from_le_bytes([b[22], b[23], b[24], b[25]]),
            }
        }
    }

    /// Nanoseconds as (seconds, microseconds), microseconds in `0..1_000_000`.
    pub fn to_tv(ns: i64) -> (i32, i32) {
        (
            ns.div_euclid(1_000_000_000) as i32,
            (ns.rem_euclid(1_000_000_000) / 1000) as i32,
        )
    }

    pub fn from_tv(sec: i32, usec: i32) -> i64 {
        sec as i64 * 1_000_000_000 + usec as i64 * 1000
    }

    fn put_tv(dst: &mut [u8], ns: i64) {
        let (sec, usec) = to_tv(ns);
        dst[..4].copy_from_slice(&sec.to_le_bytes());
        dst[4..8].copy_from_slice(&usec.to_le_bytes());
    }

    fn get_tv(src: &[u8]) -> i64 {
        from_tv(i32_at(src, 0), i32_at(src, 4))
    }

    fn i32_at(b: &[u8], at: usize) -> i32 {
        i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
    }

    fn u32_at(b: &[u8], at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
    }

    /// A whole message: `base` (with its size set) followed by `payload`.
    pub fn message_with(mut base: Base, payload: &[u8]) -> Vec<u8> {
        base.size = payload.len() as u32;
        let mut m = Vec::with_capacity(BASE_LEN + payload.len());
        m.extend_from_slice(&base.encode());
        m.extend_from_slice(payload);
        m
    }

    /// A whole message with an empty `sent` stamp, filled in when written.
    pub fn message(kind: u16, refers_to: u16, payload: &[u8]) -> Vec<u8> {
        message_with(
            Base {
                kind,
                refers_to,
                ..Base::default()
            },
            payload,
        )
    }

    /// Set the `sent` timestamp of an encoded message.
    pub fn stamp_sent(msg: &mut [u8], ns: i64) {
        put_tv(&mut msg[6..14], ns);
    }

    /// A length-prefixed string: Hello, Server Settings and Client Info.
    pub fn string_payload(s: &str) -> Vec<u8> {
        let mut p = Vec::with_capacity(4 + s.len());
        p.extend_from_slice(&(s.len() as u32).to_le_bytes());
        p.extend_from_slice(s.as_bytes());
        p
    }

    pub fn read_string(payload: &[u8]) -> Option<&str> {
        let n = u32_at(payload, 0)? as usize;
        std::str::from_utf8(payload.get(4..4 + n)?).ok()
    }

    pub fn server_settings(buffer_ms: i64, latency_ms: i64, volume: u8, muted: bool) -> Vec<u8> {
        let json = serde_json::json!({
            "bufferMs": buffer_ms,
            "latency": latency_ms,
            "muted": muted,
            "volume": volume,
        });
        string_payload(&json.to_string())
    }

    /// The codec header for raw PCM: the codec name, then a RIFF WAVE
    /// header that carries the sample rate, bit depth and channel count.
    pub fn pcm_codec_header(rate: u32, bits: u16, channels: u16) -> Vec<u8> {
        let block = channels * bits / 8;
        let mut riff = Vec::with_capacity(44);
        riff.extend_from_slice(b"RIFF");
        riff.extend_from_slice(&36u32.to_le_bytes());
        riff.extend_from_slice(b"WAVEfmt ");
        riff.extend_from_slice(&16u32.to_le_bytes());
        riff.extend_from_slice(&1u16.to_le_bytes()); // integer PCM
        riff.extend_from_slice(&channels.to_le_bytes());
        riff.extend_from_slice(&rate.to_le_bytes());
        riff.extend_from_slice(&(rate * block as u32).to_le_bytes());
        riff.extend_from_slice(&block.to_le_bytes());
        riff.extend_from_slice(&bits.to_le_bytes());
        riff.extend_from_slice(b"data");
        riff.extend_from_slice(&0u32.to_le_bytes());

        let codec = b"pcm";
        let mut p = Vec::with_capacity(8 + codec.len() + riff.len());
        p.extend_from_slice(&(codec.len() as u32).to_le_bytes());
        p.extend_from_slice(codec);
        p.extend_from_slice(&(riff.len() as u32).to_le_bytes());
        p.extend_from_slice(&riff);
        p
    }

    /// The codec name and its header payload.
    pub fn parse_codec_header(p: &[u8]) -> Option<(&str, &[u8])> {
        let n = u32_at(p, 0)? as usize;
        let codec = std::str::from_utf8(p.get(4..4 + n)?).ok()?;
        let size = u32_at(p, 4 + n)? as usize;
        Some((codec, p.get(8 + n..8 + n + size)?))
    }

    /// A Wire Chunk message holding `data`, stamped `timestamp_ns`.
    pub fn wire_chunk_message(timestamp_ns: i64, data: &[u8]) -> Vec<u8> {
        let size = 12 + data.len();
        let mut m = Vec::with_capacity(BASE_LEN + size);
        m.extend_from_slice(
            &Base {
                kind: WIRE_CHUNK,
                size: size as u32,
                ..Base::default()
            }
            .encode(),
        );
        let (sec, usec) = to_tv(timestamp_ns);
        m.extend_from_slice(&sec.to_le_bytes());
        m.extend_from_slice(&usec.to_le_bytes());
        m.extend_from_slice(&(data.len() as u32).to_le_bytes());
        m.extend_from_slice(data);
        m
    }

    /// The timestamp and data of a Wire Chunk payload.
    pub fn parse_wire_chunk(p: &[u8]) -> Option<(i64, &[u8])> {
        if p.len() < 12 {
            return None;
        }
        let ts = from_tv(i32_at(p, 0), i32_at(p, 4));
        let size = u32_at(p, 8)? as usize;
        Some((ts, p.get(12..12 + size)?))
    }

    /// A Time payload: the latency field as (seconds, microseconds).
    pub fn time_payload(latency_ns: i64) -> [u8; 8] {
        let mut p = [0u8; 8];
        put_tv(&mut p, latency_ns);
        p
    }

    pub fn parse_time(p: &[u8]) -> Option<i64> {
        (p.len() >= 8).then(|| get_tv(p))
    }

    /// The reply to a client's Time request. `latency_ns` is the server's
    /// receive time minus the client's send time.
    pub fn time_reply(refers_to: u16, received_ns: i64, latency_ns: i64) -> Vec<u8> {
        message_with(
            Base {
                kind: TIME,
                refers_to,
                received_ns,
                ..Base::default()
            },
            &time_payload(latency_ns),
        )
    }

    /// Read one message. Fails on payloads over [`MAX_PAYLOAD`].
    pub async fn read_message<R: AsyncRead + Unpin>(rd: &mut R) -> io::Result<(Base, Vec<u8>)> {
        let mut hdr = [0u8; BASE_LEN];
        rd.read_exact(&mut hdr).await?;
        let base = Base::decode(&hdr);
        if base.size > MAX_PAYLOAD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("message of {} bytes is too large", base.size),
            ));
        }
        let mut payload = vec![0u8; base.size as usize];
        rd.read_exact(&mut payload).await?;
        Ok((base, payload))
    }

    /// What a client says about itself when it connects.
    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct Hello {
        #[serde(rename = "ID")]
        pub id: String,
        #[serde(rename = "MAC")]
        pub mac: String,
        #[serde(rename = "HostName")]
        pub host_name: String,
        #[serde(rename = "ClientName")]
        pub client_name: String,
        #[serde(rename = "Version")]
        pub version: String,
        #[serde(rename = "OS")]
        pub os: String,
        #[serde(rename = "Arch")]
        pub arch: String,
        #[serde(rename = "Instance")]
        pub instance: u32,
        #[serde(rename = "SnapStreamProtocolVersion")]
        pub protocol_version: u32,
    }
}

/// Lock, ignoring poisoning: the guarded data stays valid after a panic.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The client id a connection is known by.
fn client_id(hello: &Hello, addr: SocketAddr) -> String {
    let base = [&hello.id, &hello.mac]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| addr.ip().to_string());
    if hello.instance > 1 {
        format!("{base}#{}", hello.instance)
    } else {
        base
    }
}

fn sink_info(client_id: &str, label: &str, connected: bool) -> SinkInfo {
    let who = if label.is_empty() { client_id } else { label };
    SinkInfo {
        id: format!("{PREFIX}{client_id}"),
        name: if connected {
            format!("{who} (Snapcast)")
        } else {
            format!("{who} (Snapcast, not connected)")
        },
        kind: SinkKind::Snapcast,
        channels: 1,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: 1,
            sample_rates: SAMPLE_RATES.to_vec(),
            stereo_zone: false,
        },
        // Clients follow the server clock through the protocol's time sync.
        clock_domain: "snapcast".to_string(),
        is_default: false,
    }
}

enum SendError {
    NotConnected,
    Full,
}

/// One client id: its connection when there is one, and the sample rate of
/// the sink open for it.
struct Slot {
    client_id: String,
    host: Mutex<String>,
    /// The connection's number and its outgoing queue.
    tx: Mutex<Option<(u64, mpsc::Sender<Vec<u8>>)>>,
    /// Sample rate of the open sink; 0 when none has been opened.
    rate: AtomicU32,
    opens: AtomicUsize,
}

impl Slot {
    fn new(client_id: &str) -> Self {
        Self {
            client_id: client_id.to_string(),
            host: Mutex::new(String::new()),
            tx: Mutex::new(None),
            rate: AtomicU32::new(0),
            opens: AtomicUsize::new(0),
        }
    }

    fn connected(&self) -> bool {
        lock(&self.tx).is_some()
    }

    fn info(&self) -> SinkInfo {
        sink_info(&self.client_id, &lock(&self.host), self.connected())
    }

    fn send(&self, msg: Vec<u8>) -> Result<(), SendError> {
        match lock(&self.tx).as_ref() {
            None => Err(SendError::NotConnected),
            Some((_, tx)) => tx.try_send(msg).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => SendError::Full,
                mpsc::error::TrySendError::Closed(_) => SendError::NotConnected,
            }),
        }
    }

    /// (Re)start the client's stream: it drops buffered audio and expects
    /// the current format.
    fn send_codec_header(&self) {
        let rate = match self.rate.load(Ordering::Acquire) {
            0 => DEFAULT_RATE,
            r => r,
        };
        let msg = proto::message(
            proto::CODEC_HEADER,
            0,
            &proto::pcm_codec_header(rate, 16, 1),
        );
        let _ = self.send(msg);
    }
}

/// Counts a connection while it lives.
struct ConnectionCount<'a>(&'a AtomicUsize);

impl Drop for ConnectionCount<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Serves Snapcast clients and hands out a sink per client.
pub struct SnapcastServer {
    clock: Arc<dyn Clock>,
    slots: Mutex<HashMap<String, Arc<Slot>>>,
    connections: AtomicUsize,
    next_conn: AtomicU64,
    /// Close a client that sends nothing for this long, in ms.
    idle_timeout_ms: AtomicU64,
}

impl SnapcastServer {
    /// How long a connection may send nothing before it is closed
    /// (default 30 s).
    pub fn set_idle_timeout(&self, timeout: Duration) {
        self.idle_timeout_ms
            .store(timeout.as_millis().max(1) as u64, Ordering::Release);
    }

    fn idle_timeout(&self) -> Duration {
        Duration::from_millis(self.idle_timeout_ms.load(Ordering::Acquire))
    }
    /// A server whose time is `clock`: the clock the engine stamps
    /// presentation times with.
    pub fn new(clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self {
            clock,
            slots: Mutex::new(HashMap::new()),
            connections: AtomicUsize::new(0),
            idle_timeout_ms: AtomicU64::new(IDLE_TIMEOUT.as_millis() as u64),
            next_conn: AtomicU64::new(1),
        })
    }

    /// Accept clients until the task is dropped.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) -> io::Result<()> {
        loop {
            let (stream, addr) = match listener.accept().await {
                Ok(c) => c,
                Err(e) => {
                    debug!("snapcast accept failed: {e}");
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            if self.connections.fetch_add(1, Ordering::AcqRel) >= MAX_CONNECTIONS {
                self.connections.fetch_sub(1, Ordering::AcqRel);
                debug!("snapcast: refusing {addr}, {MAX_CONNECTIONS} clients connected");
                continue;
            }
            let server = self.clone();
            tokio::spawn(async move {
                let _count = ConnectionCount(&server.connections);
                if let Err(e) = server.handle(stream, addr).await {
                    debug!("snapcast client at {addr}: {e}");
                }
            });
        }
    }

    async fn handle(&self, stream: TcpStream, addr: SocketAddr) -> io::Result<()> {
        stream.set_nodelay(true)?;
        let (mut rd, mut wr) = stream.into_split();
        let (base, payload) = tokio::time::timeout(HELLO_TIMEOUT, proto::read_message(&mut rd))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no Hello"))??;
        let hello: Hello = (base.kind == proto::HELLO)
            .then(|| proto::read_string(&payload))
            .flatten()
            .and_then(|s| serde_json::from_str(s).ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "expected Hello"))?;
        let id = client_id(&hello, addr);

        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(QUEUE_LEN);
        let settings = proto::server_settings(BUFFER_MS, 0, 100, false);
        let _ = tx.try_send(proto::message(proto::SERVER_SETTINGS, base.id, &settings));
        let conn = self.next_conn.fetch_add(1, Ordering::Relaxed);
        let slot = self.slot(&id);
        *lock(&slot.host) = hello.host_name.clone();
        *lock(&slot.tx) = Some((conn, tx.clone()));
        slot.send_codec_header();
        info!(
            "Snapcast client {id} ({}) connected from {addr}, {} {}",
            hello.host_name, hello.client_name, hello.version
        );

        // One writer owns the socket; `sent` is stamped as each message
        // leaves, so time replies carry the true send time.
        let clock = self.clock.clone();
        let writer = tokio::spawn(async move {
            while let Some(mut msg) = rx.recv().await {
                proto::stamp_sent(&mut msg, clock.now_ns());
                if wr.write_all(&msg).await.is_err() {
                    break;
                }
            }
        });

        let result = self.read_loop(&mut rd, &tx).await;
        writer.abort();
        self.detach(&slot, conn);
        info!("Snapcast client {id} disconnected");
        result
    }

    async fn read_loop(
        &self,
        rd: &mut OwnedReadHalf,
        tx: &mpsc::Sender<Vec<u8>>,
    ) -> io::Result<()> {
        loop {
            let read = tokio::time::timeout(self.idle_timeout(), proto::read_message(rd));
            let (base, _payload) = match read.await {
                Err(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "client sent nothing for too long",
                    ))
                }
                Ok(Ok(m)) => m,
                Ok(Err(e)) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(()),
                Ok(Err(e)) => return Err(e),
            };
            let received = self.clock.now_ns();
            // Client Info (volume, mute) is ignored: trims set levels.
            if base.kind == proto::TIME {
                let reply = proto::time_reply(base.id, received, received - base.sent_ns);
                if tx.try_send(reply).is_err() {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "client is not reading",
                    ));
                }
            }
        }
    }

    fn slot(&self, client_id: &str) -> Arc<Slot> {
        lock(&self.slots)
            .entry(client_id.to_string())
            .or_insert_with(|| Arc::new(Slot::new(client_id)))
            .clone()
    }

    /// Forget a connection unless a newer one for the same id replaced it.
    fn detach(&self, slot: &Arc<Slot>, conn: u64) {
        let mut slots = lock(&self.slots);
        let mut tx = lock(&slot.tx);
        if tx.as_ref().is_some_and(|(c, _)| *c == conn) {
            *tx = None;
            if slot.opens.load(Ordering::Acquire) == 0 {
                slots.remove(&slot.client_id);
            }
        }
    }

    /// Connected clients, by id.
    pub fn clients(&self) -> Vec<SinkInfo> {
        let mut out: Vec<SinkInfo> = lock(&self.slots)
            .values()
            .filter(|s| s.connected())
            .map(|s| s.info())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    /// Describe the sink for `client_id`, connected or not.
    pub fn probe(&self, client_id: &str) -> SinkInfo {
        match lock(&self.slots).get(client_id) {
            Some(slot) => slot.info(),
            None => sink_info(client_id, "", false),
        }
    }

    /// Open the sink for `client_id`. It works before the client connects
    /// (audio is dropped until it does) and survives reconnects. It starts
    /// halted, like every sink.
    pub fn open(&self, client_id: &str, sample_rate: u32) -> SnapcastSink {
        let slot = self.slot(client_id);
        slot.opens.fetch_add(1, Ordering::AcqRel);
        if slot.rate.swap(sample_rate, Ordering::AcqRel) != sample_rate {
            slot.send_codec_header();
        }
        // A restarted stream makes the client drop what it has queued.
        let on_flush = {
            let slot = slot.clone();
            Box::new(move || slot.send_codec_header())
        };
        let paced = PacedOutput::start(
            "audio-ninja-snapcast-sink",
            self.clock.clone(),
            sample_rate,
            on_flush,
        );
        SnapcastSink {
            info: slot.info(),
            rate: sample_rate,
            slot,
            paced,
            pcm: Vec::new(),
        }
    }
}

static SERVER: OnceLock<Arc<SnapcastServer>> = OnceLock::new();

/// Make `server` the one `snapcast:` sink ids refer to. Only the first call
/// takes effect; later servers are handed back.
pub fn install(server: Arc<SnapcastServer>) -> Result<(), Arc<SnapcastServer>> {
    SERVER.set(server)
}

/// The installed server, if the Snapcast server is on.
pub fn installed() -> Option<&'static Arc<SnapcastServer>> {
    SERVER.get()
}

/// A one-channel sink that streams to one Snapcast client.
pub struct SnapcastSink {
    info: SinkInfo,
    rate: u32,
    slot: Arc<Slot>,
    paced: PacedOutput,
    pcm: Vec<u8>,
}

impl SnapcastSink {
    /// Whether the client is connected now.
    pub fn connected(&self) -> bool {
        self.slot.connected()
    }
}

impl SpeakerSink for SnapcastSink {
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

    /// Without a presentation time, audio follows what is queued, or starts
    /// one lead from now.
    fn write_interleaved(&mut self, samples: &[f32]) -> usize {
        let pts = self.paced.next_pts(LEAD_NS);
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        self.pcm.clear();
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            self.pcm.extend_from_slice(&v.to_le_bytes());
        }
        let msg = proto::wire_chunk_message(pts_ns - BUFFER_MS * 1_000_000, &self.pcm);
        if let Err(SendError::Full) = self.slot.send(msg) {
            self.shared().device_errors.fetch_add(1, Ordering::Relaxed);
        }
        self.paced.wrote(pts_ns, samples.len() as u64);
        samples.len()
    }

    fn lead_ns(&self) -> i64 {
        LEAD_NS
    }
}

impl Drop for SnapcastSink {
    fn drop(&mut self) {
        self.slot.opens.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Announces the server as `_snapcast._tcp` over mDNS, so snapclients
/// started without a host find it. Stops when dropped.
pub struct Advertisement {
    daemon: mdns_sd::ServiceDaemon,
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

/// Advertise a server listening on `port` under `instance` (a readable name).
pub fn advertise(port: u16, instance: &str) -> Result<Advertisement, mdns_sd::Error> {
    let host: String = instance
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let daemon = mdns_sd::ServiceDaemon::new()?;
    let service = mdns_sd::ServiceInfo::new(
        "_snapcast._tcp.local.",
        instance,
        &format!("{host}.local."),
        "",
        port,
        None::<HashMap<String, String>>,
    )?
    .enable_addr_auto();
    daemon.register(service)?;
    Ok(Advertisement { daemon })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_id() {
        let addr: SocketAddr = "192.168.1.9:5000".parse().unwrap();
        let mut hello = Hello::default();
        assert_eq!(client_id(&hello, addr), "192.168.1.9");
        hello.mac = "00:11:22:33:44:55".into();
        assert_eq!(client_id(&hello, addr), "00:11:22:33:44:55");
        hello.id = "kitchen".into();
        hello.instance = 2;
        assert_eq!(client_id(&hello, addr), "kitchen#2");
    }
}
