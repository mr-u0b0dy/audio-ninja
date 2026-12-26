// SPDX-License-Identifier: Apache-2.0

//! HTTP audio streams: the system's stereo downmix as a URL that a player
//! pulls, for speakers that can only fetch a stream (UPnP/DLNA renderers,
//! Google Cast, or any player such as VLC, ffplay or `curl`).
//!
//! A [`StreamHub`] holds the streams by sink id. Each [`Stream`] is fed by a
//! stereo-zone sink ([`HttpStreamSink`]) and served to any number of clients
//! at `/stream/<sink-id>.<ext>?t=<token>` as WAV, raw LPCM (`audio/L16`) or
//! FLAC (see [`StreamFormat`]). User streams have sink ids `http:<name>`;
//! other sinks (the DLNA and Cast sinks) register streams under their own ids.
//!
//! Formats come from public descriptions: RIFF/WAVE, RFC 2586 / 3551 (L16,
//! network byte order) and RFC 9639 (FLAC, via [`crate::flac`]). MP3 is not
//! offered: no permissively licensed encoder exists.
//!
//! Timing: a player buffers what it fetches before it plays, so audio due at
//! `pts` is handed to clients at `pts − lead`, where the lead is the player's
//! expected buffering up to [`MAX_LEAD_NS`]. The rest of the buffering is
//! reported as the sink's device latency: the stream is heard that much
//! after the timeline. While nothing plays, connected clients get silence at
//! real-time pace, so players keep the connection; silence only fills real
//! gaps and never adds delay.
//!
//! Access: no bearer token; each URL carries a stream token. The API lists
//! URLs with a stable share token. Sinks that instruct a renderer issue it a
//! token bound to the renderer's address ([`Stream::issue_token`]), which
//! lapses after 10 minutes unused; it may be reused until then, because
//! renderers send `HEAD` before `GET` and reconnect after a drop.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use thiserror::Error;
use tokio::sync::broadcast;
use tracing::debug;

use super::net::{frames_to_ns, PacedOutput};
use super::{SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink};
use crate::clock::Clock;
use crate::flac::FlacEncoder;

/// The prefix of user stream sink ids: `http:<name>`.
pub const PREFIX: &str = "http:";
/// The path every stream is served under.
pub const PATH_PREFIX: &str = "/stream/";
/// Buffering assumed for a player when none is given.
pub const DEFAULT_BUFFER_MS: u32 = 1000;
pub const MAX_BUFFER_MS: u32 = 30_000;
/// The most audio is sent ahead of its time: the engine keeps only about
/// half a second queued, so a longer lead could not be filled.
pub const MAX_LEAD_NS: i64 = 200_000_000;
/// Sample rates a stream accepts.
pub const SAMPLE_RATES: [u32; 6] = [32_000, 44_100, 48_000, 88_200, 96_000, 192_000];
/// Streams are stereo.
pub const CHANNELS: usize = 2;
/// Longest stream name.
pub const MAX_NAME_LEN: usize = 32;
/// A renderer token lapses after this long unused.
const TOKEN_IDLE: Duration = Duration::from_secs(600);
/// Silence goes out once clients have had nothing for this long...
const FILL_AFTER_NS: i64 = 40_000_000;
/// ...in chunks of at most this much.
const FILL_STEP_NS: i64 = 20_000_000;
/// ...going back at most this far.
const FILL_MAX_BACK_NS: i64 = 100_000_000;
const PUMP_TICK: Duration = Duration::from_millis(5);
/// Chunks a slow client may fall behind by before it skips ahead.
const BROADCAST_CAPACITY: usize = 512;
/// FLAC frames are this many samples per channel.
const FLAC_BLOCK: usize = 1152;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How a stream is encoded for one client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamFormat {
    /// RIFF/WAVE, 16-bit PCM, sizes "unknown" (`0xFFFFFFFF`).
    Wav,
    /// Raw 16-bit big-endian PCM, `audio/L16` (RFC 2586).
    L16,
    /// FLAC, 16-bit (RFC 9639).
    Flac,
}

impl StreamFormat {
    pub const ALL: [StreamFormat; 3] = [StreamFormat::Wav, StreamFormat::L16, StreamFormat::Flac];

    /// The file extension in stream URLs.
    pub fn ext(self) -> &'static str {
        match self {
            StreamFormat::Wav => "wav",
            StreamFormat::L16 => "l16",
            StreamFormat::Flac => "flac",
        }
    }

    pub fn from_ext(ext: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|f| f.ext().eq_ignore_ascii_case(ext))
    }

    /// The `Content-Type` of the stream.
    pub fn content_type(self, sample_rate: u32, channels: usize) -> String {
        match self {
            StreamFormat::Wav => "audio/wav".into(),
            StreamFormat::L16 => format!("audio/L16;rate={sample_rate};channels={channels}"),
            StreamFormat::Flac => "audio/flac".into(),
        }
    }
}

/// The 44-byte header of a WAV stream of unknown length.
pub fn wav_header(sample_rate: u32, channels: usize) -> [u8; 44] {
    let ch = channels as u16;
    let block_align = ch * 2;
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&ch.to_le_bytes());
    h[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    h[28..32].copy_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    h[32..34].copy_from_slice(&block_align.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
    h
}

/// Encodes interleaved 16-bit audio for one client.
pub struct StreamEncoder {
    format: StreamFormat,
    sample_rate: u32,
    channels: usize,
    flac: Option<FlacEncoder>,
    /// FLAC: samples waiting for a whole block.
    pending: Vec<i32>,
}

impl StreamEncoder {
    pub fn new(format: StreamFormat, sample_rate: u32, channels: usize) -> Self {
        Self {
            format,
            sample_rate,
            channels,
            flac: (format == StreamFormat::Flac)
                .then(|| FlacEncoder::new(sample_rate, channels, 16)),
            pending: Vec::new(),
        }
    }

    /// What goes before the audio (empty for L16).
    pub fn header(&self) -> Vec<u8> {
        match (self.format, &self.flac) {
            (StreamFormat::Wav, _) => wav_header(self.sample_rate, self.channels).to_vec(),
            (StreamFormat::Flac, Some(f)) => f
                .header(crate::flac::MIN_BLOCK as u16, FLAC_BLOCK as u16)
                .to_vec(),
            _ => Vec::new(),
        }
    }

    /// Append the encoding of `pcm` (interleaved) to `out`. FLAC holds back
    /// a partial block until the next call.
    pub fn encode(&mut self, pcm: &[i16], out: &mut Vec<u8>) {
        match self.format {
            StreamFormat::Wav => {
                out.reserve(pcm.len() * 2);
                for s in pcm {
                    out.extend_from_slice(&s.to_le_bytes());
                }
            }
            StreamFormat::L16 => {
                out.reserve(pcm.len() * 2);
                for s in pcm {
                    out.extend_from_slice(&s.to_be_bytes());
                }
            }
            StreamFormat::Flac => {
                self.pending.extend(pcm.iter().map(|&s| i32::from(s)));
                let block = FLAC_BLOCK * self.channels;
                let whole = self.pending.len() / block * block;
                if let Some(enc) = &mut self.flac {
                    for frame in self.pending[..whole].chunks(block) {
                        out.extend_from_slice(&enc.encode_frame(frame));
                    }
                }
                self.pending.drain(..whole);
            }
        }
    }
}

/// Convert to 16 bits, clipping.
pub fn to_i16(samples: &[f32], out: &mut Vec<i16>) {
    out.clear();
    out.extend(
        samples
            .iter()
            .map(|&s| (s.clamp(-1.0, 1.0) * 32_767.0).round() as i16),
    );
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum StreamError {
    #[error("no such stream")]
    NotFound,
    #[error("the stream token is missing, wrong or expired")]
    Forbidden,
    #[error("unknown stream format (use .wav, .l16 or .flac)")]
    BadFormat,
}

/// One chunk of audio for every client.
#[derive(Clone)]
struct Chunk {
    rate: u32,
    pcm: Arc<[i16]>,
}

/// A token bound to one renderer address.
struct Grant {
    token: String,
    peer: IpAddr,
    last_used: Instant,
}

/// Releases queued audio at its time and fills gaps with silence.
struct Pump {
    /// Audio to hand out: when (engine clock), how many frames, the samples.
    queue: Mutex<VecDeque<(i64, Chunk)>>,
    wake: Condvar,
    alive: AtomicBool,
}

/// One stream and its clients.
pub struct Stream {
    id: String,
    clock: Arc<dyn Clock>,
    rate: AtomicU32,
    buffer_ms: AtomicU32,
    tx: broadcast::Sender<Chunk>,
    pump: Arc<Pump>,
    thread: Mutex<Option<JoinHandle<()>>>,
    share_token: String,
    grants: Mutex<Vec<Grant>>,
    clients: Arc<AtomicUsize>,
    connects: AtomicU64,
    disconnects: Arc<AtomicU64>,
    opens: AtomicUsize,
}

/// A stream's state, for the API.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct StreamStatus {
    pub sink_id: String,
    pub sample_rate: u32,
    /// How much the players are expected to buffer.
    pub buffer_ms: u32,
    /// The part of `buffer_ms` made up by sending audio early.
    pub compensated_ms: u32,
    /// How long after the timeline the stream is heard: `buffer_ms` less
    /// `compensated_ms`. Other outputs would need this much delay to match.
    pub latency_ms: u32,
    /// Clients connected now.
    pub clients: usize,
    /// Connections since the stream was made, and how many have ended.
    pub connects: u64,
    pub disconnects: u64,
    /// A sink is open (the engine is feeding the stream).
    pub in_use: bool,
    pub formats: Vec<StreamFormat>,
}

fn random_token() -> String {
    let bytes: [u8; 16] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lead for a player buffering `buffer_ms`.
fn lead_ns(buffer_ms: u32) -> i64 {
    (i64::from(buffer_ms) * 1_000_000).min(MAX_LEAD_NS)
}

impl Stream {
    fn new(id: &str, clock: Arc<dyn Clock>, buffer_ms: u32) -> Arc<Self> {
        let (tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let pump = Arc::new(Pump {
            queue: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            alive: AtomicBool::new(true),
        });
        let stream = Arc::new(Self {
            id: id.to_string(),
            clock,
            rate: AtomicU32::new(48_000),
            buffer_ms: AtomicU32::new(buffer_ms.min(MAX_BUFFER_MS)),
            tx,
            pump,
            thread: Mutex::new(None),
            share_token: random_token(),
            grants: Mutex::new(Vec::new()),
            clients: Arc::new(AtomicUsize::new(0)),
            connects: AtomicU64::new(0),
            disconnects: Arc::new(AtomicU64::new(0)),
            opens: AtomicUsize::new(0),
        });
        let worker = PumpWorker {
            pump: stream.pump.clone(),
            tx: stream.tx.clone(),
            clock: stream.clock.clone(),
            clients: stream.clients.clone(),
            rate: stream.rate.load(Ordering::Acquire),
            stream: Arc::downgrade(&stream),
        };
        let handle = std::thread::Builder::new()
            .name("audio-ninja-http-stream".into())
            .spawn(move || worker.run())
            .expect("spawn HTTP stream thread");
        *lock(&stream.thread) = Some(handle);
        stream
    }

    pub fn sink_id(&self) -> &str {
        &self.id
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate.load(Ordering::Acquire)
    }

    pub fn buffer_ms(&self) -> u32 {
        self.buffer_ms.load(Ordering::Acquire)
    }

    /// Set the players' expected buffering; an open sink keeps its lead
    /// until it reopens.
    pub fn set_buffer_ms(&self, ms: u32) {
        self.buffer_ms
            .store(ms.min(MAX_BUFFER_MS), Ordering::Release);
    }

    /// How long after the timeline the stream is heard (see [`StreamStatus`]).
    pub fn latency(&self) -> Duration {
        let buffer = i64::from(self.buffer_ms()) * 1_000_000;
        Duration::from_nanos((buffer - lead_ns(self.buffer_ms())).max(0) as u64)
    }

    pub fn clients(&self) -> usize {
        self.clients.load(Ordering::Acquire)
    }

    pub fn in_use(&self) -> bool {
        self.opens.load(Ordering::Acquire) > 0
    }

    /// The stable token for URLs the API lists.
    pub fn share_token(&self) -> &str {
        &self.share_token
    }

    /// A token only `peer` may use, for a renderer the daemon instructs.
    /// It lapses after 10 minutes unused.
    pub fn issue_token(&self, peer: IpAddr) -> String {
        let token = random_token();
        let mut grants = lock(&self.grants);
        grants.retain(|g| g.last_used.elapsed() < TOKEN_IDLE);
        grants.push(Grant {
            token: token.clone(),
            peer: canonical(peer),
            last_used: Instant::now(),
        });
        token
    }

    /// Withdraw every renderer token (the share token stays).
    pub fn revoke_tokens(&self) {
        lock(&self.grants).clear();
    }

    /// Whether `token` admits a client at `peer`.
    pub fn check_token(&self, token: &str, peer: IpAddr) -> bool {
        if token.is_empty() {
            return false;
        }
        if constant_eq(token, &self.share_token) {
            return true;
        }
        let peer = canonical(peer);
        let mut grants = lock(&self.grants);
        grants.retain(|g| g.last_used.elapsed() < TOKEN_IDLE);
        match grants
            .iter_mut()
            .find(|g| constant_eq(&g.token, token) && g.peer == peer)
        {
            Some(g) => {
                g.last_used = Instant::now();
                true
            }
            None => false,
        }
    }

    /// Start a client on the stream at its current rate.
    pub fn subscribe(self: &Arc<Self>, format: StreamFormat) -> Subscription {
        let rate = self.sample_rate();
        let rx = self.tx.subscribe();
        self.clients.fetch_add(1, Ordering::AcqRel);
        self.connects.fetch_add(1, Ordering::AcqRel);
        debug!(
            "HTTP stream {}: client connected ({})",
            self.id,
            format.ext()
        );
        let enc = StreamEncoder::new(format, rate, CHANNELS);
        Subscription {
            header: Some(enc.header()),
            rx,
            enc,
            rate,
            content_type: format.content_type(rate, CHANNELS),
            clients: self.clients.clone(),
            disconnects: self.disconnects.clone(),
            lagged: 0,
        }
    }

    pub fn status(&self) -> StreamStatus {
        let buffer = self.buffer_ms();
        let compensated = (lead_ns(buffer) / 1_000_000) as u32;
        StreamStatus {
            sink_id: self.id.clone(),
            sample_rate: self.sample_rate(),
            buffer_ms: buffer,
            compensated_ms: compensated,
            latency_ms: buffer - compensated,
            clients: self.clients(),
            connects: self.connects.load(Ordering::Acquire),
            disconnects: self.disconnects.load(Ordering::Acquire),
            in_use: self.in_use(),
            formats: StreamFormat::ALL.to_vec(),
        }
    }

    fn info(&self) -> SinkInfo {
        let listening = match self.clients() {
            0 => "no one listening".to_string(),
            1 => "1 listening".to_string(),
            n => format!("{n} listening"),
        };
        let name = self.id.strip_prefix(PREFIX).unwrap_or(&self.id);
        SinkInfo {
            id: self.id.clone(),
            name: format!("HTTP stream \"{name}\" (stereo zone, {listening})"),
            kind: SinkKind::HttpStream,
            channels: CHANNELS,
            capabilities: SinkCapabilities {
                discrete_channels: false,
                max_channels: CHANNELS,
                sample_rates: SAMPLE_RATES.to_vec(),
                stereo_zone: true,
            },
            // Players run on their own clocks.
            clock_domain: self.id.clone(),
            is_default: false,
            codec: None,
            local: None,
        }
    }

    pub fn probe(&self) -> SinkInfo {
        self.info()
    }

    /// Open the stream's sink at `sample_rate`. Clients connected at another
    /// rate are ended (their headers carry the old rate) and reconnect.
    pub fn open(self: &Arc<Self>, sample_rate: u32) -> Result<HttpStreamSink, SinkError> {
        if !SAMPLE_RATES.contains(&sample_rate) {
            return Err(SinkError::Open {
                id: self.id.clone(),
                reason: format!("HTTP streams do not run at {sample_rate} Hz"),
            });
        }
        self.rate.store(sample_rate, Ordering::Release);
        self.opens.fetch_add(1, Ordering::AcqRel);
        let lead = lead_ns(self.buffer_ms());
        let epoch = Arc::new(AtomicU64::new(0));
        let on_flush = {
            let (epoch, pump) = (epoch.clone(), self.pump.clone());
            Box::new(move || {
                epoch.fetch_add(1, Ordering::AcqRel);
                lock(&pump.queue).clear();
            })
        };
        let paced = PacedOutput::start(
            "audio-ninja-http-stream-sink",
            self.clock.clone(),
            sample_rate,
            on_flush,
        );
        paced
            .shared()
            .device_latency_ns
            .store(self.latency().as_nanos() as u64, Ordering::Relaxed);
        Ok(HttpStreamSink {
            info: self.info(),
            stream: self.clone(),
            rate: sample_rate,
            lead,
            paced,
            scratch: Vec::new(),
        })
    }

    fn push(&self, release_ns: i64, chunk: Chunk) {
        lock(&self.pump.queue).push_back((release_ns, chunk));
        self.pump.wake.notify_one();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.pump.alive.store(false, Ordering::Release);
        self.pump.wake.notify_all();
        if let Some(t) = lock(&self.thread).take() {
            if t.thread().id() != std::thread::current().id() {
                let _ = t.join();
            }
        }
    }
}

/// IPv4-mapped IPv6 addresses compare as IPv4.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

fn constant_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// The stream's thread.
struct PumpWorker {
    pump: Arc<Pump>,
    tx: broadcast::Sender<Chunk>,
    clock: Arc<dyn Clock>,
    clients: Arc<AtomicUsize>,
    rate: u32,
    stream: std::sync::Weak<Stream>,
}

impl PumpWorker {
    fn run(mut self) {
        // Engine time up to which clients have been given audio.
        let mut sent_until = self.clock.now_ns();
        let mut q = lock(&self.pump.queue);
        while self.pump.alive.load(Ordering::Acquire) {
            let now = self.clock.now_ns();
            let listening = self.clients.load(Ordering::Acquire) > 0;
            if let Some(s) = self.stream.upgrade() {
                self.rate = s.sample_rate();
            }
            while q.front().is_some_and(|(at, _)| *at <= now) {
                let (at, chunk) = q.pop_front().expect("front");
                let frames = (chunk.pcm.len() / CHANNELS) as u64;
                sent_until = sent_until.max(at + frames_to_ns(frames, chunk.rate));
                if listening {
                    let _ = self.tx.send(chunk);
                }
            }
            if !listening {
                // A new client starts from now, without a burst of silence.
                sent_until = now;
            } else if now - sent_until > FILL_AFTER_NS {
                // Fill up to now (or the next chunk), at most a little way
                // back: a client that stalled is not sent a burst.
                let next = q.front().map_or(i64::MAX, |(at, _)| *at);
                let mut start = sent_until.max(now - FILL_MAX_BACK_NS);
                let end = now.min(next);
                while end - start >= FILL_STEP_NS / 4 {
                    let step = (end - start).min(FILL_STEP_NS);
                    let frames = (step as i128 * self.rate as i128 / 1_000_000_000) as usize;
                    if frames == 0 {
                        break;
                    }
                    let _ = self.tx.send(Chunk {
                        rate: self.rate,
                        pcm: vec![0i16; frames * CHANNELS].into(),
                    });
                    start += frames_to_ns(frames as u64, self.rate);
                }
                sent_until = sent_until.max(start);
            }
            let nap = q.front().map_or(PUMP_TICK, |(at, _)| {
                Duration::from_nanos((at - now).clamp(100_000, PUMP_TICK.as_nanos() as i64) as u64)
            });
            q = self
                .pump
                .wake
                .wait_timeout(q, nap)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

/// One client's view of a stream: the header, then encoded audio.
pub struct Subscription {
    header: Option<Vec<u8>>,
    rx: broadcast::Receiver<Chunk>,
    enc: StreamEncoder,
    rate: u32,
    /// The `Content-Type` to send.
    pub content_type: String,
    clients: Arc<AtomicUsize>,
    disconnects: Arc<AtomicU64>,
    lagged: u64,
}

impl Subscription {
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Chunks this client missed because it read too slowly.
    pub fn lagged(&self) -> u64 {
        self.lagged
    }

    /// The next bytes to send, or `None` when the stream ends (it was
    /// removed, or its rate changed and the client must reconnect).
    pub async fn next_bytes(&mut self) -> Option<Vec<u8>> {
        if let Some(h) = self.header.take() {
            if !h.is_empty() {
                return Some(h);
            }
        }
        loop {
            match self.rx.recv().await {
                Ok(chunk) if chunk.rate != self.rate => return None,
                Ok(chunk) => {
                    let mut out = Vec::new();
                    self.enc.encode(&chunk.pcm, &mut out);
                    if !out.is_empty() {
                        return Some(out);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => self.lagged += n,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.clients.fetch_sub(1, Ordering::AcqRel);
        self.disconnects.fetch_add(1, Ordering::AcqRel);
    }
}

/// The stream feeding sink: two channels, a stereo zone.
pub struct HttpStreamSink {
    info: SinkInfo,
    stream: Arc<Stream>,
    rate: u32,
    lead: i64,
    paced: PacedOutput,
    scratch: Vec<i16>,
}

impl SpeakerSink for HttpStreamSink {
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
        let pts = self.paced.next_pts(self.lead);
        self.write_timed(pts, samples)
    }

    fn write_timed(&mut self, pts_ns: i64, samples: &[f32]) -> usize {
        let frames = samples.len() / CHANNELS;
        if frames == 0 {
            return 0;
        }
        to_i16(&samples[..frames * CHANNELS], &mut self.scratch);
        self.stream.push(
            pts_ns - self.lead,
            Chunk {
                rate: self.rate,
                pcm: self.scratch.as_slice().into(),
            },
        );
        self.paced.wrote(pts_ns, frames as u64);
        frames
    }

    fn lead_ns(&self) -> i64 {
        self.lead
    }
}

impl Drop for HttpStreamSink {
    fn drop(&mut self) {
        self.stream.opens.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Whether `name` may follow `http:` in a sink id: 1–32 of `a-z 0-9 - _`.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME_LEN).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The streams the daemon serves.
pub struct StreamHub {
    clock: Arc<dyn Clock>,
    port: AtomicU16,
    streams: Mutex<HashMap<String, Arc<Stream>>>,
}

impl StreamHub {
    pub fn new(clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self {
            clock,
            port: AtomicU16::new(0),
            streams: Mutex::new(HashMap::new()),
        })
    }

    /// The daemon's HTTP port, for URLs handed to renderers.
    pub fn set_port(&self, port: u16) {
        self.port.store(port, Ordering::Release);
    }

    pub fn port(&self) -> u16 {
        self.port.load(Ordering::Acquire)
    }

    /// Make the user stream `http:<name>`.
    pub fn add_stream(&self, name: &str, buffer_ms: u32) -> Result<Arc<Stream>, String> {
        if !valid_name(name) {
            return Err(format!(
                "stream names are 1-{MAX_NAME_LEN} of a-z, 0-9, '-' and '_'; got {name:?}"
            ));
        }
        let id = format!("{PREFIX}{name}");
        let mut streams = lock(&self.streams);
        if streams.contains_key(&id) {
            return Err(format!("{id} already exists"));
        }
        let s = Stream::new(&id, self.clock.clone(), buffer_ms);
        streams.insert(id, s.clone());
        Ok(s)
    }

    /// The stream for a sink that serves through the hub (a DLNA or Cast
    /// sink), made on first use.
    pub fn register(&self, sink_id: &str, buffer_ms: u32) -> Arc<Stream> {
        let mut streams = lock(&self.streams);
        if let Some(s) = streams.get(sink_id) {
            s.set_buffer_ms(buffer_ms);
            return s.clone();
        }
        let s = Stream::new(sink_id, self.clock.clone(), buffer_ms);
        streams.insert(sink_id.to_string(), s.clone());
        s
    }

    /// Remove a stream; its clients' connections end.
    pub fn remove(&self, sink_id: &str) -> bool {
        lock(&self.streams).remove(sink_id).is_some()
    }

    pub fn get(&self, sink_id: &str) -> Option<Arc<Stream>> {
        lock(&self.streams).get(sink_id).cloned()
    }

    /// Every stream, by sink id.
    pub fn streams(&self) -> Vec<Arc<Stream>> {
        let mut v: Vec<_> = lock(&self.streams).values().cloned().collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    /// The user streams as sinks (other sinks list their own).
    pub fn sinks(&self) -> Vec<SinkInfo> {
        self.streams()
            .iter()
            .filter(|s| s.id.starts_with(PREFIX))
            .map(|s| s.info())
            .collect()
    }

    /// Find the stream a request for `file` (`<sink-id>.<ext>`, decoded)
    /// asks for, if `token` admits `peer`.
    pub fn resolve(
        &self,
        file: &str,
        token: &str,
        peer: IpAddr,
    ) -> Result<(Arc<Stream>, StreamFormat), StreamError> {
        let (id, ext) = file.rsplit_once('.').ok_or(StreamError::BadFormat)?;
        let stream = self.get(id).ok_or(StreamError::NotFound)?;
        let format = StreamFormat::from_ext(ext).ok_or(StreamError::BadFormat)?;
        if !stream.check_token(token, peer) {
            return Err(StreamError::Forbidden);
        }
        Ok((stream, format))
    }

    /// A full URL a renderer at `peer` can fetch: this machine's address on
    /// the route to it, the daemon's port and the path.
    pub fn url_toward(&self, peer: IpAddr, path: &str) -> io::Result<String> {
        let local = local_ip_toward(peer)?;
        let host = match local {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => format!("[{ip}]"),
        };
        Ok(format!("http://{host}:{}{path}", self.port()))
    }
}

/// `/stream/<sink-id>.<ext>?t=<token>`, the sink id percent-encoded where
/// needed (`:` stays, as in `http:kitchen`).
pub fn stream_path(sink_id: &str, format: StreamFormat, token: &str) -> String {
    let mut id = String::new();
    for b in sink_id.bytes() {
        if b.is_ascii_alphanumeric() || b"-_~:".contains(&b) {
            id.push(b as char);
        } else {
            id.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{PATH_PREFIX}{id}.{}?t={token}", format.ext())
}

/// This machine's address on the route to `peer`.
pub fn local_ip_toward(peer: IpAddr) -> io::Result<IpAddr> {
    let any: SocketAddr = match peer {
        IpAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        IpAddr::V6(_) => (Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let probe = UdpSocket::bind(any)?;
    probe.connect((peer, 9))?;
    let ip = probe.local_addr()?.ip();
    if ip.is_unspecified() {
        return Err(io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "no route to the renderer",
        ));
    }
    Ok(ip)
}

static HUB: OnceLock<Arc<StreamHub>> = OnceLock::new();

/// Make `hub` the one `http:` sink ids refer to. Only the first call takes
/// effect.
pub fn install(hub: Arc<StreamHub>) -> Result<(), Arc<StreamHub>> {
    HUB.set(hub)
}

pub fn installed() -> Option<&'static Arc<StreamHub>> {
    HUB.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wav_header_fields() {
        let h = wav_header(48_000, 2);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(&h[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(h[24..28].try_into().unwrap()), 48_000);
        assert_eq!(u32::from_le_bytes(h[28..32].try_into().unwrap()), 192_000);
        assert_eq!(&h[36..40], b"data");
    }

    #[test]
    fn test_formats() {
        assert_eq!(StreamFormat::from_ext("FLAC"), Some(StreamFormat::Flac));
        assert_eq!(StreamFormat::from_ext("mp3"), None);
        assert_eq!(
            StreamFormat::L16.content_type(44_100, 2),
            "audio/L16;rate=44100;channels=2"
        );
    }

    #[test]
    fn test_l16_is_big_endian() {
        let mut e = StreamEncoder::new(StreamFormat::L16, 48_000, 2);
        assert!(e.header().is_empty());
        let mut out = Vec::new();
        e.encode(&[0x0102, -2], &mut out);
        assert_eq!(out, [0x01, 0x02, 0xFF, 0xFE]);
    }

    #[test]
    fn test_names_and_paths() {
        assert!(valid_name("living-room_2"));
        assert!(!valid_name(""));
        assert!(!valid_name("Kitchen"));
        assert!(!valid_name(&"a".repeat(33)));
        assert_eq!(
            stream_path("http:kitchen", StreamFormat::Wav, "ab"),
            "/stream/http:kitchen.wav?t=ab"
        );
        assert_eq!(
            stream_path("dlna:uuid 1/x", StreamFormat::Flac, "t"),
            "/stream/dlna:uuid%201%2Fx.flac?t=t"
        );
    }

    #[test]
    fn test_canonical_mapped_v4() {
        let mapped: IpAddr = "::ffff:10.0.0.7".parse().unwrap();
        assert_eq!(canonical(mapped), "10.0.0.7".parse::<IpAddr>().unwrap());
    }
}
