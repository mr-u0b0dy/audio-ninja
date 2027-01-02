// SPDX-License-Identifier: Apache-2.0

//! Network audio streams: internet radio (Icecast/SHOUTcast) and audio files
//! over HTTP(S), played by the engine like a file.
//!
//! A [`StreamConnector`] opens the connection; the daemon's uses reqwest and
//! the tests use in-memory streams, so this module needs no HTTP client. A
//! background thread decodes what arrives (any format [`FileDecoder`]
//! knows) into a ring buffer, and the engine reads fixed-size blocks from
//! the [`NetStream`].
//!
//! - **Buffer**: playback starts once `buffer_ms` of audio is buffered, and
//!   after running dry it waits for that much again (an underrun).
//! - **Reconnect**: when the connection fails, or a live stream (one with no
//!   declared length) ends, the thread connects again after 0.5 s, doubling
//!   up to 8 s, and gives up after [`NetStreamOptions::max_retries`]
//!   attempts in a row (after one retry, if no audio has come yet). A stream with a declared length ends at its end, so
//!   a URL can be a track in the play queue.
//! - **Tracks without a length** ([`NetStreamOptions::finite`]): a sender's
//!   track (`receiver`) ends when its body ends even if no length was
//!   declared, and after a dropped connection it carries on where it was.
//!   [`NetStreamOptions::start_ms`] starts inside the track. Both decode
//!   and drop the audio before that point.
//! - **ICY metadata** ([`IcyReader`]): the de-facto SHOUTcast/Icecast
//!   protocol: with `Icy-MetaData: 1` sent, the server answers
//!   `icy-metaint: N` and puts a metadata block after every N audio bytes:
//!   one length byte L, then `16 × L` bytes such as
//!   `StreamTitle='Artist - Song';`, padded with NULs.
//!
//! If a reconnect brings a different sample rate or channel count, the audio
//! is resampled and fitted to the first one, so the engine sees one format.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};

use crate::artwork::Artwork;
use crate::decode::{DecodeError, FileDecoder, MediaInfo};
use crate::resample::Resampler;
use crate::spatial::{speaker_at, PositionMap, Spread};
use crate::tags::Tags;
use crate::AudioBlock;

/// Audio buffered before playback starts, and again after an underrun.
pub const DEFAULT_BUFFER_MS: u32 = 2_000;
/// Accepted `buffer_ms` range.
pub const MIN_BUFFER_MS: u32 = 200;
pub const MAX_BUFFER_MS: u32 = 30_000;
/// Frames the decoding thread decodes at a time.
const DECODE_FRAMES: usize = 1024;
/// How long the decoding thread sleeps while the ring is full.
const FULL_WAIT: Duration = Duration::from_millis(5);

/// One open connection.
pub struct Connection {
    /// The body, with nothing stripped yet (ICY blocks are removed here).
    pub reader: Box<dyn Read + Send>,
    /// `Content-Type`, e.g. `audio/mpeg`.
    pub content_type: Option<String>,
    /// `icy-metaint`: audio bytes between metadata blocks.
    pub icy_metaint: Option<usize>,
    /// `icy-name`: the station's name.
    pub icy_name: Option<String>,
    /// `Content-Length`, when declared: the stream then ends at its end
    /// instead of reconnecting.
    pub length: Option<u64>,
}

/// Opens connections to one stream.
pub trait StreamConnector: Send + 'static {
    /// Connect, or say why not. `stop` is set when the stream is dropped;
    /// a reader should notice it and return an error soon after.
    fn connect(&mut self, stop: &Arc<AtomicBool>) -> Result<Connection, String>;
}

#[derive(Clone, Debug)]
pub struct NetStreamOptions {
    pub buffer_ms: u32,
    /// Failed connection attempts in a row before giving up.
    pub max_retries: u32,
    pub first_retry: Duration,
    pub max_retry_delay: Duration,
    /// Longest [`NetStream::open`] waits for the first audio.
    pub open_timeout: Duration,
    /// This is a track, not a live stream: it ends when its body ends, and
    /// a reconnect goes on from where the audio stopped.
    pub finite: bool,
    /// Skip this much audio at the start.
    pub start_ms: u64,
}

impl Default for NetStreamOptions {
    fn default() -> Self {
        Self {
            buffer_ms: DEFAULT_BUFFER_MS,
            max_retries: 5,
            first_retry: Duration::from_millis(500),
            max_retry_delay: Duration::from_secs(8),
            open_timeout: Duration::from_secs(15),
            finite: false,
            start_ms: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NetState {
    Connecting,
    /// Filling the buffer, at the start or after an underrun.
    Buffering,
    Playing,
    /// The connection dropped; trying again.
    Reconnecting,
    /// A stream with a declared length was played to its end.
    Ended,
    /// Gave up after the retries.
    Failed,
}

/// How a network stream is doing.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NetStreamStatus {
    pub url: String,
    pub state: NetState,
    /// `icy-name`.
    pub station: Option<String>,
    /// The latest ICY `StreamTitle`.
    pub title: Option<String>,
    pub codec: String,
    pub buffered_ms: u32,
    pub buffer_ms: u32,
    pub reconnects: u32,
    pub underruns: u64,
    pub last_error: Option<String>,
}

/// What the engine gets when it asks for a block.
#[derive(Debug)]
pub enum NetRead {
    Block(AudioBlock),
    /// Buffering: nothing to play yet.
    Wait,
    End,
}

/// What the decoding thread is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Connecting,
    Connected,
    Reconnecting,
    Ended,
    Failed,
}

struct Shared {
    phase: Mutex<Phase>,
    station: Mutex<Option<String>>,
    title: Mutex<Option<String>>,
    /// The tags and the cover in the audio itself, read when it connects.
    tags: Mutex<(Arc<Tags>, Option<Artwork>)>,
    last_error: Mutex<Option<String>>,
    reconnects: AtomicU64,
    /// The thread has stopped: what is in the ring is all there will be.
    finished: AtomicBool,
}

impl Shared {
    fn set_phase(&self, p: Phase) {
        if let Ok(mut g) = self.phase.lock() {
            *g = p;
        }
    }

    fn set_error(&self, e: String) {
        if let Ok(mut g) = self.last_error.lock() {
            *g = Some(e);
        }
    }
}

/// A network stream the engine reads like a file.
pub struct NetStream {
    url: String,
    info: MediaInfo,
    consumer: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    buffer_ms: u32,
    prebuffer_frames: usize,
    buffering: bool,
    underruns: u64,
}

impl NetStream {
    /// Connect and wait for the first decoded audio (not for the buffer to
    /// fill: see [`NetStream::ready`]).
    pub fn open(
        url: &str,
        connector: Box<dyn StreamConnector>,
        opts: NetStreamOptions,
    ) -> Result<Self, DecodeError> {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Shared {
            phase: Mutex::new(Phase::Connecting),
            station: Mutex::new(None),
            title: Mutex::new(None),
            tags: Mutex::default(),
            last_error: Mutex::new(None),
            reconnects: AtomicU64::new(0),
            finished: AtomicBool::new(false),
        });
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = Worker {
            connector,
            opts: opts.clone(),
            shared: shared.clone(),
            stop: stop.clone(),
            pushed: 0,
        };
        thread::Builder::new()
            .name("netstream".into())
            .spawn(move || worker.run(tx))
            .map_err(|e| DecodeError::Open(e.to_string()))?;

        let first = rx.recv_timeout(opts.open_timeout);
        let (info, consumer) = match first {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                return Err(DecodeError::Open(e));
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                return Err(DecodeError::Open(format!(
                    "no audio from {url} within {} s",
                    opts.open_timeout.as_secs()
                )));
            }
        };
        let prebuffer_frames = (info.sample_rate as u64 * opts.buffer_ms as u64 / 1000) as usize;
        Ok(Self {
            url: url.to_string(),
            info,
            consumer,
            shared,
            stop,
            buffer_ms: opts.buffer_ms,
            prebuffer_frames: prebuffer_frames.max(1),
            buffering: true,
            underruns: 0,
        })
    }

    /// The stream's format; `total_frames` is always `None`.
    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The tags and the cover in the audio, read at the last connection.
    pub fn tags(&self) -> (Arc<Tags>, Option<Artwork>) {
        self.shared
            .tags
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn buffered_frames(&self) -> usize {
        self.consumer.slots() / self.info.channels.max(1)
    }

    fn finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Whether playback can start: the buffer is full, or the stream ended
    /// with something left to play.
    pub fn ready(&self) -> bool {
        let buffered = self.buffered_frames();
        buffered >= self.prebuffer_frames || (self.finished() && buffered > 0)
    }

    /// How many frames are left, once the last of the track has arrived.
    pub fn remaining(&self) -> Option<u64> {
        self.finished().then(|| self.buffered_frames() as u64)
    }

    /// The next `frames` frames; fewer only at the end.
    pub fn read_block(&mut self, frames: usize) -> NetRead {
        let finished = self.finished();
        let buffered = self.buffered_frames();
        if self.buffering {
            if self.ready() {
                self.buffering = false;
            } else if finished {
                return NetRead::End;
            } else {
                return NetRead::Wait;
            }
        }
        let take = if buffered >= frames {
            frames
        } else if finished {
            if buffered == 0 {
                return NetRead::End;
            }
            buffered
        } else {
            // Ran dry: fill the buffer again before going on.
            self.underruns += 1;
            self.buffering = true;
            return NetRead::Wait;
        };

        let ch = self.info.channels;
        let mut channels = vec![Vec::with_capacity(take); ch];
        if let Ok(chunk) = self.consumer.read_chunk(take * ch) {
            let (a, b) = chunk.as_slices();
            for (i, &v) in a.iter().chain(b.iter()).enumerate() {
                channels[i % ch].push(v);
            }
            chunk.commit_all();
        }
        NetRead::Block(AudioBlock {
            sample_rate: self.info.sample_rate,
            channels,
        })
    }

    pub fn status(&self) -> NetStreamStatus {
        let phase = self
            .shared
            .phase
            .lock()
            .map(|p| *p)
            .unwrap_or(Phase::Failed);
        let state = match phase {
            Phase::Connecting => NetState::Connecting,
            Phase::Reconnecting => NetState::Reconnecting,
            Phase::Failed if self.buffered_frames() == 0 => NetState::Failed,
            Phase::Ended if self.buffered_frames() == 0 => NetState::Ended,
            _ if self.buffering => NetState::Buffering,
            _ => NetState::Playing,
        };
        let get = |m: &Mutex<Option<String>>| m.lock().ok().and_then(|g| g.clone());
        NetStreamStatus {
            url: self.url.clone(),
            state,
            station: get(&self.shared.station),
            title: get(&self.shared.title),
            codec: self.info.codec.clone(),
            buffered_ms: (self.buffered_frames() as u64 * 1000
                / self.info.sample_rate.max(1) as u64) as u32,
            buffer_ms: self.buffer_ms,
            reconnects: self.shared.reconnects.load(Ordering::Relaxed) as u32,
            underruns: self.underruns,
            last_error: get(&self.shared.last_error),
        }
    }
}

impl Drop for NetStream {
    fn drop(&mut self) {
        // The thread notices and ends; it is not joined, because a reader
        // can take a moment to return.
        self.stop.store(true, Ordering::Relaxed);
    }
}

type FirstAudio = Result<(MediaInfo, rtrb::Consumer<f32>), String>;

/// Where decoded audio goes once the format is fixed.
struct Output {
    producer: rtrb::Producer<f32>,
    info: MediaInfo,
    /// For a reconnect at another rate.
    resampler: Option<Resampler>,
}

struct Worker {
    connector: Box<dyn StreamConnector>,
    opts: NetStreamOptions,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    /// Frames put in the ring so far.
    pushed: u64,
}

/// How one connection ended.
enum ConnectionEnd {
    /// The declared length was played.
    Complete,
    /// Dropped, or a live stream ended; `played` is whether any audio came.
    Dropped {
        error: String,
        played: bool,
    },
    Stopped,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn run(mut self, first: mpsc::SyncSender<FirstAudio>) {
        let mut out: Option<Output> = None;
        let mut first = Some(first);
        let mut failures = 0u32;
        let mut delay = self.opts.first_retry;

        while !self.stopped() {
            let end = match self.connect() {
                Ok((conn_length, decoder)) => {
                    self.shared.set_phase(Phase::Connected);
                    self.play(decoder, conn_length, &mut out, &mut first)
                }
                Err(e) => ConnectionEnd::Dropped {
                    error: e,
                    played: false,
                },
            };
            match end {
                ConnectionEnd::Complete => {
                    self.shared.set_phase(Phase::Ended);
                    break;
                }
                ConnectionEnd::Stopped => break,
                ConnectionEnd::Dropped { error, played } => {
                    tracing::warn!("network stream: {error}");
                    self.shared.set_error(error.clone());
                    if played {
                        failures = 0;
                        delay = self.opts.first_retry;
                    }
                    failures += 1;
                    // Before any audio came, one retry is enough to tell a
                    // wrong URL from a hiccup; the caller is waiting.
                    let limit = if out.is_some() {
                        self.opts.max_retries
                    } else {
                        self.opts.max_retries.min(1)
                    };
                    if failures > limit {
                        self.shared.set_phase(Phase::Failed);
                        if let Some(tx) = first.take() {
                            let _ = tx.send(Err(error));
                        }
                        break;
                    }
                    self.shared.set_phase(if out.is_some() {
                        Phase::Reconnecting
                    } else {
                        Phase::Connecting
                    });
                    if !self.sleep(delay) {
                        break;
                    }
                    delay = (delay * 2).min(self.opts.max_retry_delay);
                    if out.is_some() {
                        self.shared.reconnects.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        self.shared.finished.store(true, Ordering::Release);
    }

    /// Sleep `d`, waking for a stop. `false` if stopped.
    fn sleep(&self, d: Duration) -> bool {
        let until = Instant::now() + d;
        while Instant::now() < until {
            if self.stopped() {
                return false;
            }
            thread::sleep(Duration::from_millis(20).min(d));
        }
        !self.stopped()
    }

    fn connect(&mut self) -> Result<(Option<u64>, FileDecoder), String> {
        let conn = self.connector.connect(&self.stop)?;
        if let Some(name) = conn.icy_name.clone().filter(|n| !n.trim().is_empty()) {
            if let Ok(mut g) = self.shared.station.lock() {
                *g = Some(name.trim().to_string());
            }
        }
        let shared = self.shared.clone();
        let reader = IcyReader::new(conn.reader, conn.icy_metaint.unwrap_or(0), move |t| {
            if let Ok(mut g) = shared.title.lock() {
                *g = t;
            }
        });
        let mss = MediaSourceStream::new(
            Box::new(ReadOnlySource::new(Exclusive(Mutex::new(reader)))),
            Default::default(),
        );
        let mut hint = Hint::new();
        if let Some(ct) = &conn.content_type {
            let mime = ct
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            if let Some(ext) = extension_for(&mime) {
                hint.with_extension(ext);
            }
            hint.mime_type(&mime);
        }
        let decoder = FileDecoder::open_stream(mss, &hint).map_err(|e| e.to_string())?;
        if let Ok(mut g) = self.shared.tags.lock() {
            *g = (Arc::new(decoder.tags()), decoder.cover());
        }
        Ok((conn.length, decoder))
    }

    fn play(
        &mut self,
        mut decoder: FileDecoder,
        length: Option<u64>,
        out: &mut Option<Output>,
        first: &mut Option<mpsc::SyncSender<FirstAudio>>,
    ) -> ConnectionEnd {
        let info = decoder.info().clone();
        if out.is_none() {
            // Room for the start buffer and as much again, at least 5 s.
            let seconds = (self.opts.buffer_ms as usize * 2).max(5_000);
            let capacity = info.sample_rate as usize * info.channels * seconds / 1000;
            let (producer, consumer) = rtrb::RingBuffer::new(capacity.max(DECODE_FRAMES * 8));
            let mut stream_info = info.clone();
            stream_info.total_frames = None;
            match first.take() {
                Some(tx) => {
                    if tx.send(Ok((stream_info.clone(), consumer))).is_err() {
                        return ConnectionEnd::Stopped;
                    }
                }
                None => return ConnectionEnd::Stopped,
            }
            *out = Some(Output {
                producer,
                info: stream_info,
                resampler: None,
            });
        }
        let o = out.as_mut().expect("output set above");
        o.resampler = (info.sample_rate != o.info.sample_rate)
            .then(|| Resampler::new(info.sample_rate, o.info.sample_rate, o.info.channels));

        // Another channel layout than the first connection's: its channels go
        // to the first one's by position.
        let same = info.channels == o.info.channels
            && (info.channel_labels == o.info.channel_labels || info.channel_labels.is_empty());
        let map = (!same).then(|| {
            let first: Vec<_> = o
                .info
                .channel_labels
                .iter()
                .map(|&l| speaker_at(l))
                .collect();
            if first.len() == o.info.channels {
                PositionMap::for_room(&info.channel_labels, info.channels, &first, Spread::Front)
            } else {
                PositionMap::by_index(info.channels, o.info.channels)
            }
        });
        // Where this connection's audio starts to count: the asked-for start,
        // and after a drop of a finite stream, where it stopped.
        let mut skip = match (self.opts.finite, self.pushed) {
            (true, pushed) => self.start_frames(&o.info) + pushed,
            (false, 0) => self.start_frames(&o.info),
            (false, _) => 0,
        };

        let mut played = false;
        loop {
            if self.stopped() {
                return ConnectionEnd::Stopped;
            }
            match decoder.read_block(DECODE_FRAMES) {
                Ok(Some(block)) => {
                    let block = match &map {
                        Some(m) => {
                            let mut fitted = AudioBlock::silence(0, 0, block.sample_rate);
                            m.process(&block, &mut fitted);
                            fitted
                        }
                        None => block,
                    };
                    let block = match &mut o.resampler {
                        Some(r) => r.process(&block),
                        None => block,
                    };
                    let block = match skip {
                        0 => block,
                        n if n >= block.frame_len() as u64 => {
                            skip -= block.frame_len() as u64;
                            continue;
                        }
                        n => {
                            skip = 0;
                            drop_frames(block, n as usize)
                        }
                    };
                    if !self.push(&mut o.producer, &block) {
                        return ConnectionEnd::Stopped;
                    }
                    self.pushed += block.frame_len() as u64;
                    played = true;
                }
                Ok(None) if length.is_some() || self.opts.finite => return ConnectionEnd::Complete,
                Ok(None) => {
                    return ConnectionEnd::Dropped {
                        error: "the stream ended".into(),
                        played,
                    }
                }
                Err(e) => {
                    return ConnectionEnd::Dropped {
                        error: e.to_string(),
                        played,
                    }
                }
            }
        }
    }

    fn start_frames(&self, info: &MediaInfo) -> u64 {
        self.opts.start_ms.saturating_mul(info.sample_rate as u64) / 1000
    }

    /// Push a block, waiting while the ring is full. `false` if stopped.
    fn push(&self, producer: &mut rtrb::Producer<f32>, block: &AudioBlock) -> bool {
        let frames = block.frame_len();
        let ch = block.channels.len();
        let mut frame = 0;
        while frame < frames {
            let room = producer.slots() / ch.max(1);
            if room == 0 {
                if self.stopped() {
                    return false;
                }
                thread::sleep(FULL_WAIT);
                continue;
            }
            let n = room.min(frames - frame);
            if let Ok(mut chunk) = producer.write_chunk(n * ch) {
                let (a, b) = chunk.as_mut_slices();
                for (i, slot) in a.iter_mut().chain(b.iter_mut()).enumerate() {
                    *slot = block.channels[i % ch][frame + i / ch];
                }
                chunk.commit_all();
            }
            frame += n;
        }
        true
    }
}

/// `block` without its first `n` frames.
fn drop_frames(mut block: AudioBlock, n: usize) -> AudioBlock {
    for ch in &mut block.channels {
        ch.drain(..n.min(ch.len()));
    }
    block
}

/// Makes a `Send` reader `Sync` (symphonia's sources must be), by owning
/// it: reads go through `&mut self`, so the lock is never contended.
struct Exclusive<R>(Mutex<R>);

impl<R: Read> Read for Exclusive<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.0.get_mut() {
            Ok(r) => r.read(buf),
            Err(p) => p.into_inner().read(buf),
        }
    }
}

/// File extension symphonia knows for a stream's content type.
pub fn extension_for(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mpeg" => "mp3",
        "audio/aac" | "audio/aacp" | "audio/x-aac" | "audio/x-aacp" | "audio/vnd.dlna.adts" => {
            "aac"
        }
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/ogg" | "application/ogg" | "audio/vorbis" | "audio/x-ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        _ => return None,
    })
}

/// Strips ICY metadata blocks from a stream and reports each `StreamTitle`.
pub struct IcyReader<R> {
    inner: R,
    metaint: usize,
    until_meta: usize,
    on_title: Box<dyn FnMut(Option<String>) + Send>,
}

impl<R: Read> IcyReader<R> {
    /// `metaint` 0 means the stream has no metadata blocks.
    pub fn new(
        inner: R,
        metaint: usize,
        on_title: impl FnMut(Option<String>) + Send + 'static,
    ) -> Self {
        Self {
            inner,
            metaint,
            until_meta: metaint,
            on_title: Box::new(on_title),
        }
    }

    fn read_metadata(&mut self) -> io::Result<()> {
        let mut len = [0u8; 1];
        self.inner.read_exact(&mut len)?;
        let size = len[0] as usize * 16;
        if size > 0 {
            let mut block = vec![0u8; size];
            self.inner.read_exact(&mut block)?;
            if let Some(title) = parse_stream_title(&block) {
                (self.on_title)(Some(title).filter(|t| !t.is_empty()));
            }
        }
        self.until_meta = self.metaint;
        Ok(())
    }
}

impl<R: Read> Read for IcyReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.metaint == 0 {
            return self.inner.read(buf);
        }
        if self.until_meta == 0 {
            self.read_metadata()?;
        }
        let want = buf.len().min(self.until_meta);
        let n = self.inner.read(&mut buf[..want])?;
        self.until_meta -= n;
        Ok(n)
    }
}

/// `StreamTitle='…';` from a metadata block. Titles may hold apostrophes,
/// so the value runs to the last `';` (or the end). Text that is not UTF-8
/// is read as Latin-1, which older servers send.
pub fn parse_stream_title(block: &[u8]) -> Option<String> {
    let end = block.iter().position(|&b| b == 0).unwrap_or(block.len());
    let block = &block[..end];
    let text = match std::str::from_utf8(block) {
        Ok(s) => s.to_string(),
        Err(_) => block.iter().map(|&b| b as char).collect(),
    };
    let start = text.find("StreamTitle='")? + "StreamTitle='".len();
    let rest = &text[start..];
    // Stop at the next field (`';StreamUrl='`), or the last `';`.
    let stop = rest
        .find("';Stream")
        .or_else(|| rest.rfind("';"))
        .unwrap_or(rest.len());
    Some(rest[..stop].trim().to_string())
}
