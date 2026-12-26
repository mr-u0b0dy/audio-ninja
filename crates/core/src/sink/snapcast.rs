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
//! Audio goes out as mono 16-bit PCM, or as FLAC or Opus when chosen for the
//! client. Sinks are named `snapcast:<client id>`,
//! where the client id is the one the client sends (its MAC address unless
//! set with snapclient's `--hostID`), with `#<instance>` added for a second
//! instance on one host.

use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::tcp::OwnedReadHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tracing::{debug, info};

use super::codec::{flac_header, CodecStatus, FlacStream, OpusStream, SinkCodec, OPUS_RATE};
use super::net::PacedOutput;
use super::{SinkCapabilities, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use proto::Hello;

/// Sink ids of Snapcast clients start with this.
pub const PREFIX: &str = "snapcast:";
/// The codecs a client can be sent. Every stock client decodes them all.
pub const CODECS: [SinkCodec; 3] = SinkCodec::ALL;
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

    /// Starts the header of an Opus stream ("OPUS").
    pub const OPUS_ID: u32 = 0x4F50_5553;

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

        codec_header("pcm", &riff)
    }

    /// The codec header for Opus, which has none of its own: a fixed id,
    /// then the sample rate, bit depth and channel count to play at.
    pub fn opus_codec_header(rate: u32, bits: u16, channels: u16) -> Vec<u8> {
        let mut h = Vec::with_capacity(12);
        h.extend_from_slice(&OPUS_ID.to_le_bytes());
        h.extend_from_slice(&rate.to_le_bytes());
        h.extend_from_slice(&bits.to_le_bytes());
        h.extend_from_slice(&channels.to_le_bytes());
        codec_header("opus", &h)
    }

    /// A Codec Header payload: the codec name, then its own header.
    pub fn codec_header(codec: &str, header: &[u8]) -> Vec<u8> {
        let mut p = string_payload(codec);
        p.extend_from_slice(&(header.len() as u32).to_le_bytes());
        p.extend_from_slice(header);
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

fn sink_info(client_id: &str, label: &str, connected: bool, codec: SinkCodec) -> SinkInfo {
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
        codec: Some(codec_status(codec)),
        local: None,
    }
}

fn codec_status(codec: SinkCodec) -> CodecStatus {
    CodecStatus {
        selected: codec,
        active: codec,
        available: CODECS.to_vec(),
    }
}

/// What a client's stream carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Format {
    /// The sample rate of the sink.
    rate: u32,
    codec: SinkCodec,
}

impl Format {
    fn header(&self) -> Vec<u8> {
        match self.codec {
            SinkCodec::Pcm => proto::pcm_codec_header(self.rate, 16, 1),
            SinkCodec::Flac => proto::codec_header("flac", &flac_header(self.rate)),
            SinkCodec::Opus => proto::opus_codec_header(OPUS_RATE, 16, 1),
        }
    }
}

enum SendError {
    NotConnected,
    Full,
}

/// One client id: its connection when there is one, and the format of the
/// stream sent to it.
struct Slot {
    client_id: String,
    host: Mutex<String>,
    /// The connection's number and its outgoing queue.
    tx: Mutex<Option<(u64, mpsc::Sender<Vec<u8>>)>>,
    /// The codec chosen for this client. An open sink changes `format` to
    /// it before the next audio.
    selected: Mutex<SinkCodec>,
    /// Held while a codec header goes out, so the last header a client got
    /// always describes the audio that follows.
    format: Mutex<Format>,
    opens: AtomicUsize,
}

impl Slot {
    fn new(client_id: &str, codec: SinkCodec) -> Self {
        Self {
            client_id: client_id.to_string(),
            host: Mutex::new(String::new()),
            tx: Mutex::new(None),
            selected: Mutex::new(codec),
            format: Mutex::new(Format {
                rate: DEFAULT_RATE,
                codec,
            }),
            opens: AtomicUsize::new(0),
        }
    }

    fn connected(&self) -> bool {
        lock(&self.tx).is_some()
    }

    fn info(&self) -> SinkInfo {
        sink_info(
            &self.client_id,
            &lock(&self.host),
            self.connected(),
            *lock(&self.selected),
        )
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
        let format = lock(&self.format);
        let _ = self.send(proto::message(proto::CODEC_HEADER, 0, &format.header()));
    }

    /// Change the format of what follows; tells the client if it is new.
    fn set_format(&self, new: Format) {
        let mut format = lock(&self.format);
        if *format != new {
            *format = new;
            let _ = self.send(proto::message(proto::CODEC_HEADER, 0, &new.header()));
        }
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
    /// Clients set to a codec other than PCM, connected or not.
    codecs: Mutex<HashMap<String, SinkCodec>>,
    connections: AtomicUsize,
    next_conn: AtomicU64,
    /// Close a client that sends nothing for this long, in ms.
    idle_timeout_ms: AtomicU64,
    /// The port it listens on; 0 until it does.
    port: AtomicU16,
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
            codecs: Mutex::new(HashMap::new()),
            connections: AtomicUsize::new(0),
            idle_timeout_ms: AtomicU64::new(IDLE_TIMEOUT.as_millis() as u64),
            next_conn: AtomicU64::new(1),
            port: AtomicU16::new(0),
        })
    }

    /// Whether `addr` is this very server: this computer, and its port.
    pub fn is_at(&self, addr: SocketAddr) -> bool {
        addr.port() == self.port.load(Ordering::Acquire)
            && crate::receiver::is_this_computer(addr.ip())
    }

    /// Accept clients until the task is dropped.
    pub async fn serve(self: Arc<Self>, listener: TcpListener) -> io::Result<()> {
        self.port
            .store(listener.local_addr()?.port(), Ordering::Release);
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
            .or_insert_with(|| Arc::new(Slot::new(client_id, self.codec_of(client_id))))
            .clone()
    }

    /// The codec chosen for `client_id`.
    fn codec_of(&self, client_id: &str) -> SinkCodec {
        lock(&self.codecs)
            .get(client_id)
            .copied()
            .unwrap_or_default()
    }

    /// Choose the codec for `client_id`, connected or not. An open sink
    /// changes over with the next audio, after a short gap.
    pub fn set_codec(&self, client_id: &str, codec: SinkCodec) -> CodecStatus {
        {
            let mut codecs = lock(&self.codecs);
            if codec == SinkCodec::default() {
                codecs.remove(client_id);
            } else {
                codecs.insert(client_id.to_string(), codec);
            }
        }
        // After the map, so a client added meanwhile has the new codec.
        if let Some(slot) = lock(&self.slots).get(client_id) {
            *lock(&slot.selected) = codec;
        }
        codec_status(codec)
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
            None => sink_info(client_id, "", false, self.codec_of(client_id)),
        }
    }

    /// Open the sink for `client_id`. It works before the client connects
    /// (audio is dropped until it does) and survives reconnects. It starts
    /// halted, like every sink.
    pub fn open(&self, client_id: &str, sample_rate: u32) -> SnapcastSink {
        let slot = self.slot(client_id);
        slot.opens.fetch_add(1, Ordering::AcqRel);
        let codec = *lock(&slot.selected);
        slot.set_format(Format {
            rate: sample_rate,
            codec,
        });
        // A restarted stream makes the client drop what it has queued.
        let restart = Arc::new(AtomicBool::new(false));
        let on_flush = {
            let (slot, restart) = (slot.clone(), restart.clone());
            Box::new(move || {
                restart.store(true, Ordering::Release);
                slot.send_codec_header();
            })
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
            codec,
            coder: Coder::new(codec, sample_rate),
            restart,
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

/// Turns samples into the data of wire chunks.
enum Coder {
    Pcm(Vec<u8>),
    Flac(FlacStream),
    Opus(Box<OpusStream>),
}

impl Coder {
    fn new(codec: SinkCodec, rate: u32) -> Self {
        match codec {
            SinkCodec::Pcm => Coder::Pcm(Vec::new()),
            SinkCodec::Flac => Coder::Flac(FlacStream::new(rate)),
            SinkCodec::Opus => Coder::Opus(Box::new(OpusStream::new(rate))),
        }
    }

    fn reset(&mut self) {
        match self {
            Coder::Pcm(_) => {}
            Coder::Flac(f) => f.reset(),
            Coder::Opus(o) => o.reset(),
        }
    }

    /// Pass each chunk's data to `emit` with the time it is due.
    fn push(&mut self, pts_ns: i64, samples: &[f32], emit: &mut dyn FnMut(i64, &[u8])) {
        match self {
            Coder::Pcm(buf) => {
                buf.clear();
                for &s in samples {
                    buf.extend_from_slice(&crate::speaker_proto::to_l16(s).to_le_bytes());
                }
                emit(pts_ns, buf);
            }
            Coder::Flac(f) => f.push(pts_ns, samples, emit),
            Coder::Opus(o) => o.push(pts_ns, samples, emit),
        }
    }

    fn finish(&mut self, emit: &mut dyn FnMut(i64, &[u8])) {
        match self {
            Coder::Pcm(_) => {}
            Coder::Flac(f) => f.finish(emit),
            Coder::Opus(o) => o.finish(emit),
        }
    }
}

/// A one-channel sink that streams to one Snapcast client.
pub struct SnapcastSink {
    info: SinkInfo,
    rate: u32,
    slot: Arc<Slot>,
    paced: PacedOutput,
    codec: SinkCodec,
    coder: Coder,
    /// Queued audio was dropped: the next write starts a stream.
    restart: Arc<AtomicBool>,
}

impl SnapcastSink {
    /// Whether the client is connected now.
    pub fn connected(&self) -> bool {
        self.slot.connected()
    }

    /// Send what `code` makes as wire chunks.
    fn send_chunks(&mut self, code: impl FnOnce(&mut Coder, &mut dyn FnMut(i64, &[u8]))) {
        let mut full = 0;
        let slot = &self.slot;
        code(&mut self.coder, &mut |pts, data| {
            let msg = proto::wire_chunk_message(pts - BUFFER_MS * 1_000_000, data);
            if let Err(SendError::Full) = slot.send(msg) {
                full += 1;
            }
        });
        if full > 0 {
            self.shared()
                .device_errors
                .fetch_add(full, Ordering::Relaxed);
        }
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
        let codec = *lock(&self.slot.selected);
        if codec != self.codec {
            info!(
                "Snapcast client {}: {codec} from here on",
                self.slot.client_id
            );
            self.codec = codec;
            self.coder = Coder::new(codec, self.rate);
            self.slot.set_format(Format {
                rate: self.rate,
                codec,
            });
        }
        if self.restart.swap(false, Ordering::AcqRel) || !self.connected() {
            self.coder.reset();
        }
        if self.connected() {
            self.send_chunks(|coder, emit| coder.push(pts_ns, samples, emit));
        }
        self.paced.wrote(pts_ns, samples.len() as u64);
        samples.len()
    }

    fn end_of_stream(&mut self) {
        self.send_chunks(|coder, emit| coder.finish(emit));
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
