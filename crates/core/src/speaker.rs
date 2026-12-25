// SPDX-License-Identifier: Apache-2.0

//! The reference network speaker: receives one channel, or the stereo or
//! headphone mix it asks for, from an Audio Ninja daemon
//! ([`crate::sink::rtp`]) and plays every frame when it is due.
//!
//! - A [`Speaker`] says hello to the daemon every second, keeps a
//!   [`ClockEstimator`] in step with the daemon's time-sync service, and
//!   feeds received packets to a [`Playout`].
//! - The [`Playout`] writes audio to a local [`SpeakerSink`] in order,
//!   decodes Opus packets, fills in lost ones (PCM with silence, Opus with
//!   the decoder's guess at what was in them), drops late ones, starts the sink when
//!   the first frame is due, and from then on compares when frames are
//!   heard with when they are due, skipping or holding back frames when the
//!   two differ by more than [`ALIGN_TOLERANCE_NS`].

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use opus_pure::OpusDecoder;
use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::task::JoinHandle as TaskHandle;
use tracing::{debug, info, warn};

use crate::clock::{Clock, ClockEstimator};
use crate::listener::ListenerRequest;
use crate::sink::{self, time_origin, SinkCodec, SpeakerSink};
use crate::speaker_proto::{self as proto, Control, MediaPacket, Payload};
use crate::timesync::TimeSyncClient;

/// Larger differences between when a frame is heard and when it is due are
/// corrected at once (skipping or holding back audio).
pub const ALIGN_TOLERANCE_NS: i64 = 1_000_000;
/// Smaller ones (once smoothed) are walked back a few frames per check, one
/// frame at a time: how a device clock's steady drift is followed without
/// audible jumps.
pub const SLIP_TOLERANCE_NS: i64 = 200_000;
/// Most frames slipped per check: 4 every 50 ms is 80 frames a second,
/// over 1600 ppm at 48 kHz.
const MAX_SLIP_FRAMES: i64 = 4;
/// Weight of a new measurement in the smoothed error.
const ERR_SMOOTHING: f64 = 0.25;
/// How often the timing is checked once playing.
const CHECK_INTERVAL_NS: i64 = 50_000_000;
/// A gap is filled with silence once less than this is left to play.
const GAP_MARGIN_NS: i64 = 20_000_000;
/// Packets due sooner than this cannot be played in time and are dropped
/// before a run starts.
const START_MARGIN_NS: i64 = 10_000_000;
/// A run ends after this long with nothing to play.
const IDLE_NS: i64 = 200_000_000;
/// At most this much audio is held waiting to be played.
const MAX_PENDING_NS: i64 = 2_000_000_000;
/// Opus conceals lost audio in multiples of this many frames (2.5 ms).
const OPUS_STEP: usize = 120;
const HELLO_INTERVAL: Duration = Duration::from_secs(1);
const SYNC_INTERVAL: Duration = Duration::from_secs(1);
/// The daemon counts as there while it answered this recently.
const WELCOME_TIMEOUT: Duration = Duration::from_secs(3);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The machine's monotonic clock counted from [`time_origin`], the base of
/// the times sinks report frames heard at.
#[derive(Clone, Copy, Debug, Default)]
pub struct OriginClock;

impl Clock for OriginClock {
    fn now_ns(&self) -> i64 {
        Instant::now()
            .saturating_duration_since(time_origin())
            .as_nanos() as i64
    }
}

/// What a [`Playout`] has done so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PlayoutStats {
    pub packets: u64,
    /// Packets that arrived after their audio was due.
    pub late_packets: u64,
    /// The codec of the latest packet played.
    pub codec: Option<SinkCodec>,
    /// Channels of the latest packet played: 1, or 2 for a mix.
    pub channels: Option<usize>,
    /// Frames filled in because their packet never came.
    pub lost_frames: u64,
    /// Times the timing was corrected at once after the run started.
    pub corrections: u64,
    /// Frames skipped (+) or repeated (−) one at a time to follow drift.
    pub slipped_frames: i64,
    pub underruns: u64,
    /// Heard minus due for the latest heard frame, ms. Positive is late.
    pub sync_error_ms: Option<f64>,
    pub playing: bool,
}

/// Plays one stream on one local sink. Time values are on [`OriginClock`];
/// `to_local` maps daemon-clock times to it.
pub struct Playout {
    sink: Box<dyn SpeakerSink>,
    channels: usize,
    rate: u32,
    clock: Arc<dyn Clock>,
    epoch: Option<u16>,
    /// The stream (RTP SSRC) played: the daemon opens a new one when it
    /// starts to send something else.
    ssrc: Option<u32>,
    /// Packets not yet written, by extended RTP timestamp.
    pending: BTreeMap<u64, MediaPacket>,
    /// The latest extended timestamp seen, for extending the next one.
    last_ts: Option<u64>,
    /// Next stream frame to write.
    next: Option<u64>,
    /// Frames written to the sink (its ring index of the next frame).
    written: u64,
    /// Stream frame minus ring index, constant during a run.
    offset: i64,
    /// A stream frame and its daemon-clock presentation time.
    anchor: Option<(u64, i64)>,
    /// Ring index of the run's first frame.
    run_start: u64,
    playing: bool,
    /// Waiting for the sink to drop what was queued.
    flushing: bool,
    next_check: i64,
    /// Smoothed heard-minus-due error (ns), for slips.
    smoothed_err: Option<f64>,
    idle_since: Option<i64>,
    last_heard: Option<(i64, i64)>,
    scratch: Vec<f32>,
    /// Present once an Opus packet was played, with its channels.
    opus: Option<(Box<OpusDecoder>, usize)>,
    /// Decoded audio, one channel or left and right interleaved, before it
    /// goes to the output's channels.
    decoded: Vec<f32>,
    stats: PlayoutStats,
}

impl Playout {
    pub fn new(sink: Box<dyn SpeakerSink>, clock: Arc<dyn Clock>) -> Self {
        let channels = sink.channels().max(1);
        let rate = sink.sample_rate();
        Self {
            sink,
            channels,
            rate,
            clock,
            epoch: None,
            ssrc: None,
            pending: BTreeMap::new(),
            last_ts: None,
            next: None,
            written: 0,
            offset: 0,
            anchor: None,
            run_start: 0,
            playing: false,
            flushing: false,
            next_check: 0,
            smoothed_err: None,
            idle_since: None,
            last_heard: None,
            scratch: Vec::new(),
            opus: None,
            decoded: Vec::new(),
            stats: PlayoutStats::default(),
        }
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    pub fn sink_id(&self) -> &str {
        self.sink.id()
    }

    pub fn stats(&self) -> PlayoutStats {
        let mut s = self.stats.clone();
        s.underruns = self.sink.shared().underruns.load(Ordering::Relaxed);
        s.playing = self.playing;
        s
    }

    /// The latest heard frame: when it was due (daemon clock) and when it
    /// was heard (local clock).
    pub fn last_heard(&self) -> Option<(i64, i64)> {
        self.last_heard
    }

    fn frames_ns(&self, frames: i64) -> i64 {
        (frames as i128 * 1_000_000_000 / self.rate as i128) as i64
    }

    fn ns_frames(&self, ns: i64) -> i64 {
        (ns as i128 * self.rate as i128 / 1_000_000_000) as i64
    }

    /// Accept a packet. Packets at another rate are ignored (the caller
    /// opens a new playout for them).
    pub fn push(&mut self, p: MediaPacket) {
        if p.sample_rate != self.rate || p.frames() == 0 {
            return;
        }
        if self.epoch != Some(p.epoch) || self.ssrc != Some(p.ssrc) {
            if self.epoch.is_some() {
                debug!("stream restarted (epoch {})", p.epoch);
            }
            self.restart();
            self.epoch = Some(p.epoch);
            self.ssrc = Some(p.ssrc);
        }
        self.stats.packets += 1;

        // Extend the 32-bit timestamp around the latest one seen.
        let ts = match self.last_ts {
            None => p.timestamp as u64 + (1u64 << 32),
            Some(last) => {
                let delta = p.timestamp.wrapping_sub(last as u32) as i32 as i64;
                (last as i64 + delta).max(0) as u64
            }
        };
        self.last_ts = Some(self.last_ts.map_or(ts, |l| l.max(ts)));

        if self.next.is_some_and(|next| ts + p.frames() as u64 <= next) {
            self.stats.late_packets += 1;
            return;
        }
        self.pending.insert(ts, p);
        let limit = self.ns_frames(MAX_PENDING_NS) as u64;
        while let (Some((&first, _)), Some((&last, _))) = (
            self.pending.first_key_value(),
            self.pending.last_key_value(),
        ) {
            if last - first <= limit {
                break;
            }
            self.pending.pop_first();
            self.stats.late_packets += 1;
        }
    }

    /// Drop everything queued and start over with the next packet.
    fn restart(&mut self) {
        self.pending.clear();
        self.last_ts = None;
        self.next = None;
        self.anchor = None;
        self.idle_since = None;
        let sh = self.sink.shared();
        sh.running.store(false, Ordering::Release);
        if self.written > sh.frames_played.load(Ordering::Relaxed) {
            sh.flush.store(true, Ordering::Release);
            self.flushing = true;
        }
        self.playing = false;
    }

    /// Do whatever is due: write audio, start the sink, correct timing.
    /// `to_local` maps a daemon-clock time to the local clock; `None` while
    /// the clocks are not in step.
    pub fn tick(&mut self, to_local: &dyn Fn(i64) -> Option<i64>) {
        let now = self.clock.now_ns();
        let sh = self.sink.shared().clone();
        if self.flushing {
            if sh.flush.load(Ordering::Acquire) {
                return;
            }
            self.flushing = false;
            self.written = sh.frames_played.load(Ordering::Relaxed);
        }

        if self.next.is_none() && !self.begin_run(now, to_local) {
            return;
        }
        self.write_ready(now, to_local);

        let queued = self
            .written
            .saturating_sub(sh.frames_played.load(Ordering::Relaxed));
        sh.draining
            .store(self.pending.is_empty(), Ordering::Release);

        if !self.playing {
            self.maybe_start(now, &sh, to_local);
        } else if now >= self.next_check {
            self.next_check = now + CHECK_INTERVAL_NS;
            self.check_timing(now, &sh, to_local);
        }

        // End the run when everything has played and nothing is coming.
        if self.playing && queued == 0 && self.pending.is_empty() {
            let since = *self.idle_since.get_or_insert(now);
            if now - since > IDLE_NS {
                sh.running.store(false, Ordering::Release);
                self.playing = false;
                self.next = None;
                self.anchor = None;
                self.idle_since = None;
            }
        } else {
            self.idle_since = None;
        }
    }

    /// Pick the first packet that can still be played in time.
    fn begin_run(&mut self, now: i64, to_local: &dyn Fn(i64) -> Option<i64>) -> bool {
        while let Some((&ts, p)) = self.pending.first_key_value() {
            let Some(due) = to_local(p.pts_ns) else {
                return false; // not in step with the daemon yet
            };
            // pts is from the wire: saturate, so an absurd one is late or
            // waited on, never an overflow.
            let end = due.saturating_add(self.frames_ns(p.frames() as i64));
            if end.saturating_sub(START_MARGIN_NS) > now {
                if let Some((d, _)) = &mut self.opus {
                    let _ = d.reset_state();
                }
                self.next = Some(ts);
                self.offset = ts as i64 - self.written as i64;
                self.run_start = self.written;
                self.anchor = Some((ts, p.pts_ns));
                return true;
            }
            self.pending.pop_first();
            self.stats.late_packets += 1;
        }
        false
    }

    /// Write contiguous audio, filling a gap once it must be played.
    fn write_ready(&mut self, now: i64, to_local: &dyn Fn(i64) -> Option<i64>) {
        let Some(mut next) = self.next else {
            return;
        };
        while let Some((&ts, p)) = self.pending.first_key_value() {
            let free = self.sink.free_frames() as u64;
            if ts > next {
                // A gap: wait for the packet until its audio is nearly due.
                let due = self.due_daemon(next).and_then(to_local);
                if due.is_none_or(|due| now < due - GAP_MARGIN_NS) {
                    break;
                }
                let n = (ts - next).min(free);
                if n == 0 {
                    break;
                }
                let (opus, channels) = (p.payload.is_opus(), p.payload.channels());
                let n = self.fill_in(n as usize, opus, channels) as u64;
                self.stats.lost_frames += n;
                next += n;
                continue;
            }
            let p = self.pending.pop_first().expect("first entry").1;
            let skip = (next - ts) as usize; // overlap with what was written
            let frames = p.frames().saturating_sub(skip);
            if frames == 0 {
                continue;
            }
            if frames as u64 > free {
                self.pending.insert(ts, p); // no room yet
                break;
            }
            self.decode(&p.payload);
            self.write_decoded(skip, p.payload.channels());
            self.anchor = Some((ts, p.pts_ns));
            next += frames as u64;
        }
        self.next = Some(next);
    }

    /// Decode a packet into `decoded`. One that cannot be decoded is silence.
    fn decode(&mut self, payload: &Payload) {
        self.decoded.clear();
        let channels = payload.channels();
        self.stats.channels = Some(channels);
        match payload {
            Payload::Pcm(samples) | Payload::PcmStereo(samples) => {
                self.decoded
                    .extend(samples.iter().map(|&x| proto::from_l16(x)));
                self.stats.codec = Some(SinkCodec::Pcm);
            }
            Payload::Opus(packet) | Payload::OpusStereo(packet) => {
                let frames = payload.frames();
                self.decoded.resize(frames * channels, 0.0);
                self.stats.codec = Some(SinkCodec::Opus);
                if !decode_opus(&mut self.opus, channels, packet, &mut self.decoded) {
                    self.decoded.fill(0.0);
                    self.stats.lost_frames += frames as u64;
                }
            }
        }
    }

    /// Write up to `frames` frames in place of a lost packet; returns how
    /// many.
    fn fill_in(&mut self, frames: usize, opus: bool, channels: usize) -> usize {
        // Opus conceals in steps of 2.5 ms; a whole packet at a time here.
        let step = frames.min(sink::codec::OPUS_FRAME) / OPUS_STEP * OPUS_STEP;
        let conceal = opus && step > 0 && self.opus.as_ref().is_some_and(|(_, c)| *c == channels);
        let n = if conceal { step } else { frames };
        self.decoded.clear();
        self.decoded.resize(n * channels, 0.0);
        if conceal && !decode_opus(&mut self.opus, channels, &[], &mut self.decoded) {
            self.decoded.fill(0.0);
        }
        self.write_decoded(0, channels);
        n
    }

    /// Write `decoded` from frame `skip` on. One channel goes to every output
    /// channel; left and right to the first two, or both to a mono output.
    fn write_decoded(&mut self, skip: usize, channels: usize) {
        let c = self.channels;
        let samples = &self.decoded[skip * channels..];
        self.scratch.clear();
        self.scratch.reserve(samples.len() / channels * c);
        for frame in samples.chunks_exact(channels) {
            match (frame, c) {
                (&[x], _) => self.scratch.extend(std::iter::repeat_n(x, c)),
                (&[l, r], 1) => self.scratch.push(0.5 * (l + r)),
                _ => {
                    self.scratch.extend_from_slice(frame);
                    self.scratch
                        .extend(std::iter::repeat_n(0.0, c - frame.len()));
                }
            }
        }
        let n = self.sink.write_interleaved(&self.scratch);
        // Sinks answer in frames.
        self.written += n as u64;
    }

    /// Daemon-clock time when stream frame `frame` is due.
    fn due_daemon(&self, frame: u64) -> Option<i64> {
        let (af, apts) = self.anchor?;
        Some(apts.saturating_add(self.frames_ns(frame as i64 - af as i64)))
    }

    /// Start the sink so the run's first frame is heard when it is due.
    fn maybe_start(
        &mut self,
        now: i64,
        sh: &sink::SinkShared,
        to_local: &dyn Fn(i64) -> Option<i64>,
    ) {
        if self.written <= self.run_start {
            return;
        }
        let first = (self.run_start as i64 + self.offset) as u64;
        let Some(due) = self.due_daemon(first).and_then(to_local) else {
            return;
        };
        let latency = sh.device_latency_ns.load(Ordering::Relaxed) as i64;
        if now >= due - latency {
            sh.running.store(true, Ordering::Release);
            self.playing = true;
            self.next_check = now + CHECK_INTERVAL_NS / 2;
            self.smoothed_err = None;
        }
    }

    /// Compare when the latest heard frame was heard with when it was due.
    fn check_timing(
        &mut self,
        now: i64,
        sh: &sink::SinkShared,
        to_local: &dyn Fn(i64) -> Option<i64>,
    ) {
        let at = sh.heard_at_ns.load(Ordering::Acquire);
        let frame = sh.heard_frame.load(Ordering::Relaxed);
        if at <= 0 || frame < self.run_start {
            return;
        }
        let stream_frame = (frame as i64 + self.offset) as u64;
        let Some(due_daemon) = self.due_daemon(stream_frame) else {
            return;
        };
        let Some(due) = to_local(due_daemon) else {
            return;
        };
        let err = at.saturating_sub(due);
        self.last_heard = Some((due_daemon, at));
        self.stats.sync_error_ms = Some(err as f64 / 1e6);
        if err.abs() > ALIGN_TOLERANCE_NS {
            let frames = self.ns_frames(err);
            if frames != 0 {
                sh.align_frames.store(frames, Ordering::Release);
                self.stats.corrections += 1;
                self.smoothed_err = None;
                // Let the correction take effect before judging again.
                self.next_check = now + 2 * CHECK_INTERVAL_NS;
            }
            return;
        }
        // Follow drift: slip a few frames toward the smoothed error.
        let e = match self.smoothed_err {
            Some(prev) => prev + ERR_SMOOTHING * (err as f64 - prev),
            None => err as f64,
        };
        self.smoothed_err = Some(e);
        if e.abs() > SLIP_TOLERANCE_NS as f64 {
            let frames = (self.ns_frames(e.abs() as i64) / 8).clamp(1, MAX_SLIP_FRAMES);
            let frames = if e > 0.0 { frames } else { -frames };
            sh.align_frames.store(frames, Ordering::Release);
            self.stats.slipped_frames += frames;
            // The slip moves the error by this much; do not count it twice.
            self.smoothed_err = Some(e - self.frames_ns(frames) as f64);
        }
    }
}

/// Decode a packet of `channels` channels (or, for an empty one, guess at a
/// lost packet) that fills exactly `out`. False if that failed.
fn decode_opus(
    decoder: &mut Option<(Box<OpusDecoder>, usize)>,
    channels: usize,
    packet: &[u8],
    out: &mut [f32],
) -> bool {
    if decoder.as_ref().is_none_or(|(_, c)| *c != channels) {
        *decoder = OpusDecoder::new(proto::OPUS_RATE as i32, channels)
            .ok()
            .map(|d| (Box::new(d), channels));
    }
    let Some((d, _)) = decoder else { return false };
    let frames = out.len() / channels;
    let ok = matches!(d.decode(packet, frames, out), Ok(n) if n == frames);
    // The codec rings slightly past full scale.
    for x in out {
        *x = x.clamp(-1.0, 1.0);
    }
    ok
}

/// How to reach the daemon and where to play.
#[derive(Clone, Debug)]
pub struct SpeakerConfig {
    /// The daemon's speaker port.
    pub server: SocketAddr,
    /// Stable id: letters, digits, `-`, `_`, `.`; becomes sink `rtp:<id>`.
    pub id: String,
    /// Readable name shown in the daemon.
    pub name: String,
    /// Local sink to play on; the system default (or `null`) if `None`.
    pub output: Option<String>,
    /// What to hear: a channel, a stereo mix or a headphone mix of the
    /// layout. `None`: the channel the daemon wires to this speaker.
    pub request: Option<ListenerRequest>,
}

/// What the speaker is doing, for display.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SpeakerStatus {
    /// The daemon answered within the last few seconds.
    pub connected: bool,
    pub clock_synced: bool,
    /// Daemon clock minus local clock, ms.
    pub clock_offset_ms: Option<f64>,
    pub clock_drift_ppm: Option<f64>,
    /// Fastest recent round trip to the daemon, ms.
    pub round_trip_ms: Option<f64>,
    pub sample_rate: Option<u32>,
    pub output: Option<String>,
    /// The mode the daemon understood; `None` if none was asked for, or the
    /// daemon is too old to know it.
    pub mode: Option<String>,
    pub error: Option<String>,
    pub playout: PlayoutStats,
    #[serde(skip)]
    last_heard: Option<(i64, i64)>,
}

struct Shared {
    status: Mutex<SpeakerStatus>,
    estimator: Mutex<ClockEstimator>,
    last_welcome: Mutex<Option<Instant>>,
    alive: AtomicBool,
}

/// A running speaker. Says goodbye and stops when dropped.
pub struct Speaker {
    config: SpeakerConfig,
    socket: Arc<UdpSocket>,
    shared: Arc<Shared>,
    tasks: Vec<TaskHandle<()>>,
    playout: Option<JoinHandle<()>>,
}

impl Speaker {
    /// Start talking to the daemon. Needs a Tokio runtime.
    pub async fn start(config: SpeakerConfig) -> std::io::Result<Self> {
        if !proto::valid_id(&config.id) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "invalid speaker id {:?}: use 1-64 letters, digits, '-', '_' or '.'",
                    config.id
                ),
            ));
        }
        let bind: SocketAddr = if config.server.is_ipv4() {
            "0.0.0.0:0".parse().unwrap()
        } else {
            "[::]:0".parse().unwrap()
        };
        let socket = Arc::new(UdpSocket::bind(bind).await?);
        // Only the daemon's datagrams are accepted.
        socket.connect(config.server).await?;
        let shared = Arc::new(Shared {
            status: Mutex::new(SpeakerStatus::default()),
            estimator: Mutex::new(ClockEstimator::default()),
            last_welcome: Mutex::new(None),
            alive: AtomicBool::new(true),
        });
        let (tx, rx) = mpsc::channel::<MediaPacket>();

        let hello = {
            let (socket, msg) = (
                socket.clone(),
                proto::encode_control(&Control::Hello {
                    id: config.id.clone(),
                    name: config.name.clone(),
                    version: env!("CARGO_PKG_VERSION").to_string(),
                    codecs: proto::CODECS.map(String::from).to_vec(),
                    mode: config.request.as_ref().map(|r| r.mode.to_string()),
                    facing: config.request.as_ref().map_or(0, |r| r.facing),
                }),
            );
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(HELLO_INTERVAL);
                loop {
                    tick.tick().await;
                    if let Err(e) = socket.send(&msg).await {
                        debug!("hello failed: {e}");
                    }
                }
            })
        };
        let recv = tokio::spawn(receive(
            socket.clone(),
            shared.clone(),
            config.server,
            config.request.clone(),
            tx,
        ));
        let playout = {
            let (shared, output) = (shared.clone(), config.output.clone());
            std::thread::Builder::new()
                .name("audio-ninja-speaker-playout".into())
                .spawn(move || play(rx, shared, output))?
        };
        Ok(Self {
            config,
            socket,
            shared,
            tasks: vec![hello, recv],
            playout: Some(playout),
        })
    }

    pub fn id(&self) -> &str {
        &self.config.id
    }

    pub fn status(&self) -> SpeakerStatus {
        let mut s = lock(&self.shared.status).clone();
        s.connected =
            lock(&self.shared.last_welcome).is_some_and(|t| t.elapsed() < WELCOME_TIMEOUT);
        let est = lock(&self.shared.estimator);
        s.clock_synced = est.is_synced();
        s.clock_offset_ms = est.offset_ns(OriginClock.now_ns()).map(|o| o as f64 / 1e6);
        s.clock_drift_ppm = est.drift_ppm();
        s.round_trip_ms = est.min_delay_ns().map(|d| d as f64 / 1e6);
        s
    }

    /// The latest heard frame: when it was due (daemon clock) and when it
    /// was heard (local clock).
    pub fn last_heard(&self) -> Option<(i64, i64)> {
        lock(&self.shared.status).last_heard
    }

    /// Say goodbye and stop.
    pub async fn stop(mut self) {
        let bye = proto::encode_control(&Control::Bye {
            id: self.config.id.clone(),
        });
        let _ = self.socket.send(&bye).await;
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.shared.alive.store(false, Ordering::Release);
        for t in self.tasks.drain(..) {
            t.abort();
        }
        if let Some(t) = self.playout.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        if self.playout.is_some() {
            let bye = proto::encode_control(&Control::Bye {
                id: self.config.id.clone(),
            });
            let _ = self.socket.try_send(&bye);
            self.shutdown();
        }
    }
}

/// Receive welcomes and media; start time sync on the first welcome.
async fn receive(
    socket: Arc<UdpSocket>,
    shared: Arc<Shared>,
    server: SocketAddr,
    request: Option<ListenerRequest>,
    tx: mpsc::Sender<MediaPacket>,
) {
    let mut buf = vec![0u8; 65_536];
    let mut sync: Option<TaskHandle<()>> = None;
    loop {
        let n = match socket.recv(&mut buf).await {
            Ok(n) => n,
            Err(e) => {
                // ICMP errors while the daemon is down; keep listening.
                debug!("receive failed: {e}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let b = &buf[..n];
        if b.starts_with(&proto::MAGIC) {
            match proto::decode_control(b) {
                Ok(Control::Welcome {
                    timesync_port,
                    mode,
                    ..
                }) => {
                    let first = lock(&shared.last_welcome).replace(Instant::now()).is_none();
                    if first {
                        info!("connected to {server}");
                        if let (Some(r), None) = (&request, &mode) {
                            warn!(
                                "this daemon does not know the mode {}: update it. Until then \
                                 it sends the channel it wires to this speaker, if any",
                                r.mode
                            );
                        }
                    }
                    lock(&shared.status).mode = mode;
                    if sync.as_ref().is_none_or(|t| t.is_finished()) {
                        let to = SocketAddr::new(server.ip(), timesync_port);
                        sync = Some(tokio::spawn(keep_in_step(to, shared.clone())));
                    }
                }
                Ok(_) => {}
                Err(e) => debug!("bad control message: {e}"),
            }
            continue;
        }
        match MediaPacket::decode(b) {
            Ok(p) => {
                if tx.send(p).is_err() {
                    return;
                }
            }
            Err(e) => debug!("bad media packet: {e}"),
        }
    }
}

/// Keep the shared estimator in step with the daemon's time-sync service.
async fn keep_in_step(server: SocketAddr, shared: Arc<Shared>) {
    let mut client = match TimeSyncClient::connect(server, Arc::new(OriginClock)).await {
        Ok(c) => c,
        Err(e) => {
            warn!("time sync with {server} failed: {e}");
            return;
        }
    };
    // A quick burst to get going, then one exchange a second.
    let timeout = Duration::from_millis(500);
    client.sync(8, Duration::from_millis(30), timeout).await;
    *lock(&shared.estimator) = client.estimator.clone();
    loop {
        tokio::time::sleep(SYNC_INTERVAL).await;
        if client.exchange(timeout).await.is_ok() {
            *lock(&shared.estimator) = client.estimator.clone();
        }
    }
}

/// The playout thread: opens the output at the stream's rate and plays.
fn play(rx: mpsc::Receiver<MediaPacket>, shared: Arc<Shared>, output: Option<String>) {
    let clock: Arc<dyn Clock> = Arc::new(OriginClock);
    let output = output
        .or_else(sink::default_sink_id)
        .unwrap_or_else(|| "null".to_string());
    let mut playout: Option<Playout> = None;
    let mut retry_at: Option<Instant> = None;
    let mut publish_at = Instant::now();

    while shared.alive.load(Ordering::Acquire) {
        let first = match rx.recv_timeout(Duration::from_millis(2)) {
            Ok(p) => Some(p),
            Err(mpsc::RecvTimeoutError::Timeout) => None,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        for p in first.into_iter().chain(rx.try_iter()) {
            if playout.as_ref().map(|o| o.sample_rate()) != Some(p.sample_rate) {
                if retry_at.is_some_and(|t| Instant::now() < t) {
                    continue;
                }
                playout = None;
                match sink::open_sink(&output, p.sample_rate) {
                    Ok(s) => {
                        info!("playing on {} at {} Hz", s.id(), p.sample_rate);
                        let mut st = lock(&shared.status);
                        st.output = Some(s.id().to_string());
                        st.sample_rate = Some(p.sample_rate);
                        st.error = None;
                        playout = Some(Playout::new(s, clock.clone()));
                        retry_at = None;
                    }
                    Err(e) => {
                        warn!("cannot open {output}: {e}");
                        lock(&shared.status).error = Some(e.to_string());
                        retry_at = Some(Instant::now() + Duration::from_secs(1));
                        continue;
                    }
                }
            }
            if let Some(o) = playout.as_mut() {
                o.push(p);
            }
        }

        if let Some(o) = playout.as_mut() {
            let est = lock(&shared.estimator).clone();
            o.tick(&|remote| est.to_local(remote));
            if publish_at.elapsed() > Duration::from_millis(100) {
                publish_at = Instant::now();
                let mut st = lock(&shared.status);
                st.playout = o.stats();
                st.last_heard = o.last_heard();
            }
        }
    }
}
