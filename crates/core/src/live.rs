// SPDX-License-Identifier: Apache-2.0

//! Live input for the engine: audio captured from an input device (line in,
//! a turntable, or system audio through a loopback or monitor device) and
//! played through the renderer and sinks like a file.
//!
//! A [`LiveWriter`] (the capture callback) pushes interleaved frames into a
//! lock-free ring; the engine reads fixed-size blocks from the
//! [`LiveInput`]. The input device and the outputs run on different clocks,
//! so the backlog between them slowly grows or shrinks: the input keeps it
//! near its target by dropping or repeating a single frame now and then.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::decode::MediaInfo;
use crate::denoise::{Cleaner, CleaningStatus};
use crate::AudioBlock;

/// How much audio the ring can hold.
const CAPACITY_SECONDS: usize = 2;
/// Weight of a new latency reading in the smoothed latency. At most one
/// frame is slipped per block read: about 1000 ppm for the engine's
/// 1024-frame blocks at 48 kHz, ten times a poor crystal.
const BACKLOG_SMOOTHING: f64 = 0.02;
/// Faster smoothing while the baseline is learnt.
const WARMUP_SMOOTHING: f64 = 0.1;
/// Audio read after starting before the latency it settled at becomes the
/// level to hold, seconds.
const WARMUP_SECONDS: usize = 1;
/// A new noise reduction listens along this long before it is heard: until
/// then it doesn't know the noise. Tenths of a second.
const CLEANER_WARMUP_TENTHS: usize = 5;

/// What the engine gets when it asks for a block.
#[derive(Debug)]
pub enum LiveRead {
    Block(AudioBlock),
    /// Not enough audio has arrived yet.
    Wait,
}

#[derive(Default)]
struct Shared {
    /// Frames the writer could not fit.
    overruns: AtomicU64,
    /// The capture's first error, if any.
    error: Mutex<Option<String>>,
    /// Frames written before the last [`LiveWriter::flush`]: not to be
    /// played.
    flushed: AtomicU64,
}

/// The capture side.
pub struct LiveWriter {
    producer: rtrb::Producer<f32>,
    channels: usize,
    /// Frames written.
    written: u64,
    shared: Arc<Shared>,
}

impl LiveWriter {
    /// Drop what is queued: the engine plays only what is pushed from now
    /// on, once enough of it has built up.
    pub fn flush(&mut self) {
        self.shared.flushed.store(self.written, Ordering::Release);
    }

    /// Push interleaved frames of `in_channels` channels; extra channels
    /// are dropped and missing ones are silent. Frames that do not fit are
    /// counted and lost.
    pub fn push<T: Copy>(&mut self, data: &[T], in_channels: usize, convert: impl Fn(T) -> f32) {
        let in_channels = in_channels.max(1);
        let frames = data.len() / in_channels;
        let room = self.producer.slots() / self.channels;
        let take = frames.min(room);
        if take < frames {
            self.shared
                .overruns
                .fetch_add((frames - take) as u64, Ordering::Relaxed);
        }
        if take == 0 {
            return;
        }
        let Ok(mut chunk) = self.producer.write_chunk(take * self.channels) else {
            return;
        };
        let (a, b) = chunk.as_mut_slices();
        let mut out = a.iter_mut().chain(b.iter_mut());
        for frame in data.chunks_exact(in_channels).take(take) {
            for c in 0..self.channels {
                let v = frame.get(c).map_or(0.0, |&x| convert(x));
                if let Some(slot) = out.next() {
                    *slot = v;
                }
            }
        }
        chunk.commit_all();
        self.written += take as u64;
    }

    /// Record a capture error; the first one is kept.
    pub fn fail(&self, error: String) {
        if let Ok(mut slot) = self.shared.error.lock() {
            slot.get_or_insert(error);
        }
    }
}

/// How the live input is doing.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct LiveStats {
    /// Audio waiting to be played, ms.
    pub backlog_ms: f64,
    /// Frames lost because the engine fell behind.
    pub overruns: u64,
    /// Times the input and the outputs ran dry together after it started.
    pub underflows: u64,
    /// Frames dropped (+) or repeated (−) to hold the latency steady.
    pub slipped_frames: i64,
    pub error: Option<String>,
    /// The noise reduction that is on, and what it costs.
    pub noise_reduction: Option<CleaningStatus>,
}

/// A noise reduction (or none) that is about to take over.
struct NextCleaner {
    cleaner: Option<Box<Cleaner>>,
    /// Frames until it does.
    wait: usize,
}

/// The engine side.
pub struct LiveInput {
    consumer: rtrb::Consumer<f32>,
    info: MediaInfo,
    name: String,
    channels: usize,
    /// Backlog to build before playing, frames.
    target: usize,
    primed: bool,
    smoothed: f64,
    /// Frames read since playing started.
    read_since_start: usize,
    /// Frames taken out of the ring, to compare with the writer's flush.
    taken: u64,
    /// The latency to hold, learnt once playback has settled: the target
    /// plus whatever the outputs add (a device's buffer, network sinks'
    /// lead time).
    baseline: Option<f64>,
    underflows: u64,
    slipped: i64,
    /// Writer overruns before the last reset, not counted again.
    overruns_base: u64,
    shared: Arc<Shared>,
    /// The output device it hears, if any.
    captures: Option<String>,
    cleaner: Option<Box<Cleaner>>,
    next_cleaner: Option<NextCleaner>,
    /// Keeps the capture running; dropped with the input.
    _guard: Option<Box<dyn Send>>,
}

/// A connected writer and input: `channels` channels at `rate`, keeping
/// about `target_ms` of audio queued.
pub fn channel(name: &str, rate: u32, channels: usize, target_ms: u32) -> (LiveWriter, LiveInput) {
    let channels = channels.max(1);
    let (producer, consumer) =
        rtrb::RingBuffer::<f32>::new(rate as usize * channels * CAPACITY_SECONDS);
    let shared = Arc::new(Shared::default());
    let target = (rate as usize * target_ms as usize / 1000).max(1);
    (
        LiveWriter {
            producer,
            channels,
            written: 0,
            shared: shared.clone(),
        },
        LiveInput {
            consumer,
            info: MediaInfo {
                sample_rate: rate,
                channels,
                total_frames: None,
                codec: "live".into(),
                channel_labels: crate::spatial::labels_for_count(channels).unwrap_or_default(),
                iamf: None,
            },
            name: name.to_string(),
            channels,
            target,
            primed: false,
            smoothed: 0.0,
            read_since_start: 0,
            taken: 0,
            baseline: None,
            underflows: 0,
            slipped: 0,
            overruns_base: 0,
            shared,
            captures: None,
            cleaner: None,
            next_cleaner: None,
            _guard: None,
        },
    )
}

impl LiveInput {
    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    /// The device it captures from.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Keep `guard` (the capture stream) alive as long as this input.
    pub fn set_guard(&mut self, guard: Box<dyn Send>) {
        self._guard = Some(guard);
    }

    /// The output device this input hears, by its name: what is played there
    /// comes back in.
    pub fn captures(&self) -> Option<&str> {
        self.captures.as_deref()
    }

    /// Say that this input hears what `output` plays.
    pub fn set_captures(&mut self, output: impl Into<String>) {
        self.captures = Some(output.into());
    }

    /// Take noise out with `cleaner` from now on, or leave it in. While
    /// playing, the change is a short crossfade.
    pub fn set_cleaner(&mut self, cleaner: Option<Box<Cleaner>>) {
        let fits = |c: &Cleaner| c.rate() == self.info.sample_rate && c.channels() == self.channels;
        let cleaner = cleaner.filter(|c| fits(c));
        if self.primed {
            let warmup = self.info.sample_rate as usize * CLEANER_WARMUP_TENTHS / 10;
            let wait = cleaner.as_ref().map_or(0, |c| c.delay() + warmup);
            self.next_cleaner = Some(NextCleaner { cleaner, wait });
        } else {
            self.cleaner = cleaner;
            self.next_cleaner = None;
        }
    }

    fn clean(&mut self, block: &mut AudioBlock) {
        let mut taking_over = None;
        if let Some(next) = &mut self.next_cleaner {
            let mut cleaned = block.clone();
            if let Some(c) = &mut next.cleaner {
                c.process(&mut cleaned);
            }
            let frames = block.frame_len();
            if next.wait == 0 {
                taking_over = Some(cleaned);
            }
            next.wait = next.wait.saturating_sub(frames);
        }
        if let Some(c) = &mut self.cleaner {
            c.process(block);
        }
        if let Some(new) = taking_over {
            let step = 1.0 / block.frame_len().max(1) as f32;
            for (old, new) in block.channels.iter_mut().zip(&new.channels) {
                for (i, (o, n)) in old.iter_mut().zip(new).enumerate() {
                    *o += (n - *o) * (i + 1) as f32 * step;
                }
            }
            self.cleaner = self.next_cleaner.take().and_then(|n| n.cleaner);
        }
    }

    /// Playing starts anew: what the noise reduction still holds is old.
    fn restart_cleaner(&mut self) {
        if let Some(next) = self.next_cleaner.take() {
            self.cleaner = next.cleaner;
        }
        if let Some(c) = &mut self.cleaner {
            c.restart();
        }
    }

    /// Frames queued before the writer's last flush.
    fn stale(&self) -> usize {
        let flushed = self.shared.flushed.load(Ordering::Acquire);
        flushed.saturating_sub(self.taken) as usize
    }

    fn available(&self) -> usize {
        (self.consumer.slots() / self.channels).saturating_sub(self.stale())
    }

    /// Take `frames` out of the ring unplayed.
    fn discard(&mut self, frames: usize) {
        if let Ok(chunk) = self.consumer.read_chunk(frames * self.channels) {
            chunk.commit_all();
            self.taken += frames as u64;
        }
    }

    pub fn stats(&self) -> LiveStats {
        LiveStats {
            backlog_ms: self.available() as f64 * 1000.0 / self.info.sample_rate as f64,
            overruns: self
                .shared
                .overruns
                .load(Ordering::Relaxed)
                .saturating_sub(self.overruns_base),
            underflows: self.underflows,
            slipped_frames: self.slipped,
            error: self.shared.error.lock().ok().and_then(|e| e.clone()),
            noise_reduction: match &self.next_cleaner {
                Some(next) => next.cleaner.as_ref().map(|c| c.status()),
                None => self.cleaner.as_ref().map(|c| c.status()),
            },
        }
    }

    /// True once a read of `frames` would start playing (the backlog has
    /// built up), or while playing.
    pub fn ready(&self, frames: usize) -> bool {
        (self.primed && self.stale() == 0) || self.available() >= self.target + frames
    }

    /// Start again at the target latency: the next read keeps only the
    /// newest audio (or waits for enough). Overruns from before (audio that
    /// arrived while nothing played) are not counted.
    pub fn reset(&mut self) {
        self.overruns_base = self.shared.overruns.load(Ordering::Relaxed);
        self.primed = false;
    }

    /// The next `frames` frames, once the backlog has built up.
    ///
    /// `downstream` is how many frames (at this input's rate) are already
    /// queued after it, at the outputs. The engine reads as soon as audio
    /// arrives, so most of the latency sits there: the latency kept near
    /// the target is the backlog here plus `downstream`. Running dry here
    /// is normal; only when the outputs are empty too does the input wait
    /// for a full backlog again.
    pub fn read_block(&mut self, frames: usize, downstream: usize) -> LiveRead {
        let stale = self.stale();
        if stale > 0 {
            self.discard(stale);
            self.primed = false;
        }
        let mut avail = self.available();
        if !self.primed {
            if avail < self.target + frames {
                return LiveRead::Wait;
            }
            // Start at the target latency: drop the oldest of any excess.
            let excess = avail - self.target - frames;
            if excess > 0 {
                self.discard(excess);
                avail -= excess;
            }
            self.primed = true;
            self.restart_cleaner();
            self.smoothed = (avail - frames + downstream) as f64;
            self.read_since_start = 0;
            self.baseline = None;
        }
        if avail < frames {
            if downstream == 0 {
                // Everything ran dry: build the backlog up again.
                self.primed = false;
                self.underflows += 1;
            }
            return LiveRead::Wait;
        }

        // The latency left once this block is taken.
        let latency = (avail - frames + downstream) as f64;
        let alpha = if self.baseline.is_some() {
            BACKLOG_SMOOTHING
        } else {
            WARMUP_SMOOTHING
        };
        self.smoothed += alpha * (latency - self.smoothed);
        self.read_since_start += frames;
        if self.baseline.is_none()
            && self.read_since_start >= self.info.sample_rate as usize * WARMUP_SECONDS
        {
            self.baseline = Some(self.smoothed);
        }
        let hysteresis = (self.target / 2).max(frames) as f64;
        // Hold the settled latency: drop a frame when it grows, repeat one
        // when it shrinks. Nothing is slipped while it settles.
        let target = self.baseline.unwrap_or(self.smoothed);
        let (take, repeat) = if self.smoothed > target + hysteresis && avail > frames {
            self.slipped += 1;
            self.smoothed -= 1.0;
            (frames + 1, false)
        } else if self.smoothed < target - hysteresis && frames > 1 {
            self.slipped -= 1;
            self.smoothed += 1.0;
            (frames - 1, true)
        } else {
            (frames, false)
        };

        let mut block = AudioBlock {
            sample_rate: self.info.sample_rate,
            channels: vec![Vec::with_capacity(frames); self.channels],
        };
        let Ok(chunk) = self.consumer.read_chunk(take * self.channels) else {
            return LiveRead::Wait;
        };
        let (a, b) = chunk.as_slices();
        for (i, &v) in a.iter().chain(b.iter()).enumerate() {
            let f = i / self.channels;
            if f < frames {
                block.channels[i % self.channels].push(v);
            }
        }
        chunk.commit_all();
        self.taken += take as u64;
        if repeat {
            for ch in &mut block.channels {
                let last = ch.last().copied().unwrap_or(0.0);
                ch.push(last);
            }
        }
        self.clean(&mut block);
        LiveRead::Block(block)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(block: &LiveRead) -> Vec<f32> {
        match block {
            LiveRead::Block(b) => b.channels[0].clone(),
            LiveRead::Wait => Vec::new(),
        }
    }

    #[test]
    fn test_flush_plays_only_what_comes_after() {
        let (mut w, mut r) = channel("test", 1000, 1, 10);
        let old = vec![-1.0f32; 40];
        w.push(&old, 1, |x| x);
        assert!(matches!(r.read_block(5, 0), LiveRead::Block(_)));
        w.flush();
        assert!(!r.ready(5));
        assert_eq!(r.stats().backlog_ms, 0.0);
        assert!(
            matches!(r.read_block(5, 0), LiveRead::Wait),
            "builds up again"
        );
        let new: Vec<f32> = (0..20).map(|i| i as f32).collect();
        w.push(&new, 1, |x| x);
        assert!(r.ready(5));
        let got = frames(&r.read_block(5, 0));
        assert_eq!(got.len(), 5);
        assert!(got.iter().all(|x| *x >= 0.0), "{got:?}");
        assert_eq!(frames(&r.read_block(5, 5))[0], got[4] + 1.0);
    }

    #[test]
    fn test_waits_for_the_backlog_then_plays_in_order() {
        // 1 kHz, 10 ms target = 10 frames.
        let (mut w, mut r) = channel("test", 1000, 1, 10);
        let data: Vec<f32> = (0..14).map(|i| i as f32).collect();
        w.push(&data, 1, |x| x);
        assert!(matches!(r.read_block(5, 0), LiveRead::Wait), "14 < 10 + 5");
        w.push(&[14.0], 1, |x| x);
        assert_eq!(frames(&r.read_block(5, 0)), [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(frames(&r.read_block(5, 0)), [5.0, 6.0, 7.0, 8.0, 9.0]);
    }

    #[test]
    fn test_starts_at_the_target_latency() {
        let (mut w, mut r) = channel("test", 1000, 1, 2);
        let data: Vec<f32> = (0..10).map(|i| i as f32).collect();
        w.push(&data, 1, |x| x);
        // 10 frames queued, 2 + 3 wanted: the 5 oldest are dropped.
        assert_eq!(frames(&r.read_block(3, 0)), [5.0, 6.0, 7.0]);
        assert_eq!(r.stats().backlog_ms, 2.0);
    }

    #[test]
    fn test_maps_channels() {
        let (mut w, mut r) = channel("test", 1000, 2, 1);
        // Three input channels: the third is dropped. Exactly target (1)
        // plus one block (4) frames, so nothing is skipped at the start.
        let data: Vec<i16> = (0..15).collect();
        w.push(&data, 3, |x| x as f32);
        let LiveRead::Block(b) = r.read_block(4, 0) else {
            panic!("expected a block");
        };
        assert_eq!(b.channels[0], [0.0, 3.0, 6.0, 9.0]);
        assert_eq!(b.channels[1], [1.0, 4.0, 7.0, 10.0]);
    }

    #[test]
    fn test_underflow_waits_to_rebuild() {
        let (mut w, mut r) = channel("test", 1000, 1, 4);
        w.push(&[0.0f32; 8], 1, |x| x);
        assert!(matches!(r.read_block(4, 0), LiveRead::Block(_)));
        assert!(matches!(r.read_block(4, 0), LiveRead::Block(_)));
        assert!(matches!(r.read_block(4, 0), LiveRead::Wait));
        assert_eq!(r.stats().underflows, 1);
        w.push(&[0.0f32; 4], 1, |x| x);
        assert!(matches!(r.read_block(4, 0), LiveRead::Wait), "rebuilding");
    }

    #[test]
    fn test_overflow_is_counted() {
        let (mut w, r) = channel("test", 100, 1, 10);
        w.push(&[0.0f32; 250], 1, |x| x); // capacity 200
        assert_eq!(r.stats().overruns, 50);
        let mut r = r;
        r.reset();
        assert_eq!(r.stats().overruns, 0);
    }

    /// Input 1000 ppm faster than it is read (ten times a poor crystal):
    /// frames are dropped one at a time and the backlog stays bounded.
    /// At most one frame is slipped per block, about 2000 ppm here.
    #[test]
    fn test_fast_input_is_slipped() {
        let (mut w, mut r) = channel("test", 48_000, 1, 20); // 960 frames
        let mut written = 0usize;
        let mut wrote_f = 0.0f64;
        for _ in 0..2000 {
            wrote_f += 480.0 * 1.001;
            let n = wrote_f as usize - written;
            written += n;
            w.push(&vec![0.5f32; n], 1, |x| x);
            let _ = r.read_block(480, 0);
        }
        let s = r.stats();
        assert!(s.slipped_frames > 200, "slipped {}", s.slipped_frames);
        assert!(s.backlog_ms < 45.0, "backlog {} ms", s.backlog_ms);
        assert_eq!(s.overruns, 0);
    }

    /// An engine that reads whenever its outputs hold under 100 ms: the
    /// input runs dry all the time, which is not an underflow, and the
    /// latency (input plus outputs) stays at the target without slips.
    #[test]
    fn test_eager_reader_keeps_the_latency() {
        let (mut w, mut r) = channel("test", 48_000, 1, 30); // 1440 frames
        let mut queued = 0usize; // at the outputs
        let mut started = false;
        for step in 0..4000 {
            w.push(&[0.25f32; 240], 1, |x| x); // 5 ms arrives
            if started {
                queued = queued.saturating_sub(240); // 5 ms is played
            }
            while queued < 4800 {
                match r.read_block(480, queued) {
                    LiveRead::Block(_) => {
                        queued += 480;
                        started = true;
                    }
                    LiveRead::Wait => break,
                }
            }
            if step > 100 {
                assert!(queued > 0, "outputs ran dry at step {step}");
            }
        }
        let s = r.stats();
        assert_eq!(s.underflows, 0);
        assert_eq!(s.slipped_frames, 0);
        let total_ms = s.backlog_ms + queued as f64 / 48.0;
        assert!((20.0..=50.0).contains(&total_ms), "latency {total_ms} ms");
    }

    /// Outputs that add a fixed 300 ms (a network sink's lead) are part of
    /// the latency held, not drift: nothing is slipped.
    #[test]
    fn test_fixed_output_delay_is_not_drift() {
        let (mut w, mut r) = channel("test", 48_000, 1, 30);
        let lead = 14_400; // 300 ms
        for _ in 0..3000 {
            w.push(&[0.0f32; 480], 1, |x| x);
            let _ = r.read_block(480, lead);
        }
        let s = r.stats();
        assert_eq!(s.slipped_frames, 0);
        assert_eq!(s.underflows, 0);
    }

    /// Input 1000 ppm slower: frames are repeated and it never runs dry.
    #[test]
    fn test_slow_input_is_slipped() {
        let (mut w, mut r) = channel("test", 48_000, 1, 20);
        let mut written = 0usize;
        let mut wrote_f = 0.0f64;
        let mut blocks = 0;
        for _ in 0..2000 {
            wrote_f += 480.0 * 0.999;
            let n = wrote_f as usize - written;
            written += n;
            w.push(&vec![0.5f32; n], 1, |x| x);
            if let LiveRead::Block(b) = r.read_block(480, 0) {
                assert_eq!(b.channels[0].len(), 480);
                blocks += 1;
            }
        }
        let s = r.stats();
        assert!(s.slipped_frames < -200, "slipped {}", s.slipped_frames);
        assert_eq!(s.underflows, 0);
        assert!(blocks > 1900, "{blocks} blocks");
    }
}
