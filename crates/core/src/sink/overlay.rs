// SPDX-License-Identifier: Apache-2.0

//! Sound that goes to a device past the engine: the anti-noise of
//! [`crate::anti_noise`].
//!
//! It has a ring of its own, and the device's callback mixes it in, so that it
//! can be gone within [`FADE_MS`] whatever the engine has queued. The side that
//! plays it makes sure of that by itself. It fades out, and stays out until it
//! is opened again, when
//!
//! - it is closed,
//! - the engine plays something on the same device,
//! - or what is queued runs out, because whoever makes it has stalled.
//!
//! It is never louder than [`MOST`] on a channel, whatever it is given.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// How long fading in or out takes.
pub const FADE_MS: u32 = 60;
/// The highest sample that leaves here, of full scale: −18 dB.
pub const MOST: f32 = 0.125;
/// What the ring holds.
const CAPACITY_MS: u32 = 1000;

#[derive(Default)]
struct Shared {
    open: AtomicBool,
    /// The faded level is above nothing.
    heard: AtomicBool,
    /// Frames taken out of the ring since it was made.
    taken: AtomicU64,
    /// Frames the device asked for at once, at most.
    largest: AtomicU64,
    /// Goes up by one before and after the two below change.
    turn: AtomicU64,
    /// The frame that was first in a buffer, and when that is heard, in ns
    /// since [`super::time_origin`].
    mark_frame: AtomicU64,
    mark_ns: AtomicI64,
}

/// The side that makes the sound.
pub struct Overlay {
    rate: u32,
    channels: usize,
    shared: Arc<Shared>,
    producer: Mutex<rtrb::Producer<f32>>,
    /// Frames put into the ring since it was made.
    pushed: AtomicU64,
    record: Option<Record>,
}

/// What came out, for tests: when a stretch is heard, and its samples,
/// interleaved.
type Record = Arc<Mutex<VecDeque<(i64, Vec<f32>)>>>;

/// The side that the device's callback has.
pub struct OverlayEnd {
    channels: usize,
    consumer: rtrb::Consumer<f32>,
    shared: Arc<Shared>,
    /// How far it is faded in, 0 to 1, and how much that changes in a frame.
    level: f32,
    step: f32,
    record: Option<Record>,
}

/// Both sides, for a device with `channels` channels.
pub fn overlay(rate: u32, channels: usize) -> (Overlay, OverlayEnd) {
    make(rate, channels, None)
}

/// Like [`overlay`], with [`Overlay::recorded`]. Not for a real device: its
/// callback must not lock.
pub fn recorded_overlay(rate: u32, channels: usize) -> (Overlay, OverlayEnd) {
    make(rate, channels, Some(Record::default()))
}

fn make(rate: u32, channels: usize, record: Option<Record>) -> (Overlay, OverlayEnd) {
    let frames = (rate as usize * CAPACITY_MS as usize / 1000).max(1);
    let (producer, consumer) = rtrb::RingBuffer::new(frames * channels);
    let shared = Arc::new(Shared::default());
    let near = Overlay {
        rate,
        channels,
        shared: shared.clone(),
        producer: Mutex::new(producer),
        pushed: AtomicU64::new(0),
        record: record.clone(),
    };
    let step = 1.0 / (rate as f32 * FADE_MS as f32 / 1000.0).max(1.0);
    let end = OverlayEnd {
        channels,
        consumer,
        shared,
        level: 0.0,
        step,
        record,
    };
    (near, end)
}

impl Overlay {
    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    fn producer(&self) -> MutexGuard<'_, rtrb::Producer<f32>> {
        self.producer.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Play what is pushed from now on.
    pub fn open(&self) {
        self.shared.open.store(true, Ordering::Release);
    }

    /// Fade out and drop the rest.
    pub fn close(&self) {
        self.shared.open.store(false, Ordering::Release);
    }

    /// False once it was closed, from either side.
    pub fn is_open(&self) -> bool {
        self.shared.open.load(Ordering::Acquire)
    }

    /// Whether any of it may still come out.
    pub fn is_heard(&self) -> bool {
        self.shared.heard.load(Ordering::Acquire)
    }

    /// The frame that was first in the device's last buffer, and when it is
    /// heard.
    pub fn mark(&self) -> Option<(u64, i64)> {
        loop {
            let before = self.shared.turn.load(Ordering::Acquire);
            let frame = self.shared.mark_frame.load(Ordering::Acquire);
            let ns = self.shared.mark_ns.load(Ordering::Acquire);
            if before.is_multiple_of(2) && before == self.shared.turn.load(Ordering::Acquire) {
                return (before > 0).then_some((frame, ns));
            }
            std::hint::spin_loop();
        }
    }

    /// The most frames that can be queued.
    pub fn capacity(&self) -> usize {
        self.producer().buffer().capacity() / self.channels
    }

    /// Frames that were pushed and not played yet.
    pub fn queued(&self) -> usize {
        let producer = self.producer();
        (producer.buffer().capacity() - producer.slots()) / self.channels
    }

    /// The number of the frame that is pushed next.
    pub fn next_frame(&self) -> u64 {
        // They are taken in the order in which they were pushed.
        self.pushed.load(Ordering::Acquire)
    }

    /// The most frames that the device has asked for at once.
    pub fn largest_buffer(&self) -> usize {
        self.shared.largest.load(Ordering::Relaxed) as usize
    }

    /// Queue interleaved frames; those that don't fit are lost.
    pub fn push(&self, samples: &[f32]) {
        let mut producer = self.producer();
        let n = samples.len().min(producer.slots());
        let n = n - n % self.channels;
        if let Ok(chunk) = producer.write_chunk_uninit(n) {
            chunk.fill_from_iter(samples[..n].iter().copied());
            let frames = (n / self.channels) as u64;
            self.pushed.fetch_add(frames, Ordering::AcqRel);
        }
    }

    /// What has come out since the last time, in a simulation.
    pub fn recorded(&self) -> Vec<(i64, Vec<f32>)> {
        let record = self.record.as_ref().and_then(|r| r.lock().ok());
        record.map_or(Vec::new(), |mut r| r.drain(..).collect())
    }
}

impl OverlayEnd {
    /// Add it to `out`, whose first frame is heard at `heard_ns`. `busy`: the
    /// engine plays on this device. Real-time safe: no allocation, locking or
    /// logging.
    pub fn mix_into(&mut self, out: &mut [f32], busy: bool, heard_ns: i64) {
        let channels = self.channels;
        let frames = out.len() / channels;
        let shared = self.shared.clone();
        shared.largest.fetch_max(frames as u64, Ordering::Relaxed);
        if self.level > 0.0 && busy {
            shared.open.store(false, Ordering::Release);
        }
        let open = shared.open.load(Ordering::Acquire) && !busy;
        let queued = self.consumer.slots() / channels;
        if self.level == 0.0 && (!open || queued < frames + (1.0 / self.step) as usize) {
            if !open {
                self.take(queued);
            }
            shared.heard.store(false, Ordering::Release);
            return;
        }
        shared.heard.store(true, Ordering::Release);
        let taken = shared.taken.load(Ordering::Relaxed);
        shared.turn.fetch_add(1, Ordering::AcqRel);
        shared.mark_frame.store(taken, Ordering::Release);
        shared.mark_ns.store(heard_ns, Ordering::Release);
        shared.turn.fetch_add(1, Ordering::AcqRel);

        let n = queued.min(frames);
        let mut starved = false;
        if let Ok(chunk) = self.consumer.read_chunk(n * channels) {
            let (a, b) = chunk.as_slices();
            let mut samples = a.iter().chain(b);
            for (i, frame) in out.chunks_exact_mut(channels).take(n).enumerate() {
                // Once just enough is left to fade out with, it does.
                let enough = (queued - i) as f32 * self.step > self.level + self.step;
                let up = open && !starved && enough;
                starved |= open && !up;
                let step = if up { self.step } else { -self.step };
                self.level = (self.level + step).clamp(0.0, 1.0);
                for out in frame {
                    let x = samples.next().copied().unwrap_or(0.0) * self.level;
                    *out += if x.is_finite() {
                        x.clamp(-MOST, MOST)
                    } else {
                        0.0
                    };
                }
            }
            chunk.commit_all();
            shared.taken.fetch_add(n as u64, Ordering::AcqRel);
        }
        if starved || n < frames {
            shared.open.store(false, Ordering::Release);
        }
        if n < frames {
            self.level = 0.0;
        }
        if let Some(record) = &self.record {
            if let Ok(mut r) = record.lock() {
                r.push_back((heard_ns, out.to_vec()));
                while r.len() > 400 {
                    r.pop_front();
                }
            }
        }
    }

    fn take(&mut self, frames: usize) {
        if let Ok(chunk) = self.consumer.read_chunk(frames * self.channels) {
            chunk.commit_all();
            self.shared.taken.fetch_add(frames as u64, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 1000;
    const BUFFER: usize = 10;
    /// Frames in [`FADE_MS`].
    const FADE: usize = 60;

    fn buffer(end: &mut OverlayEnd, busy: bool) -> Vec<f32> {
        let mut out = vec![0.0; BUFFER * 2];
        end.mix_into(&mut out, busy, 5);
        out
    }

    /// Open, faded in, and with `queued` frames of 0.1 and −0.1 left.
    fn playing(queued: usize) -> (Overlay, OverlayEnd) {
        let (near, mut end) = overlay(RATE, 2);
        near.open();
        near.push(&[0.1, -0.1].repeat(FADE + queued));
        for _ in 0..FADE / BUFFER {
            buffer(&mut end, false);
        }
        assert!((end.level - 1.0).abs() < 1e-3);
        (near, end)
    }

    #[test]
    fn test_it_fades_in_and_says_when_it_is_heard() {
        let (near, mut end) = overlay(RATE, 2);
        near.push(&[0.1; 400]);
        assert_eq!(buffer(&mut end, false), [0.0; 20], "not open");
        assert_eq!(near.queued(), 0, "and nothing old plays later");
        assert!(near.mark().is_none());
        near.open();
        near.push(&[0.1; 40]);
        assert_eq!(buffer(&mut end, false), [0.0; 20], "too little to start");
        assert_eq!(near.queued(), 20);
        near.push(&[0.1; 160]);
        let out = buffer(&mut end, false);
        assert!(out.windows(2).all(|w| w[1] >= w[0]) && out[19] > out[0]);
        assert_eq!(near.mark(), Some((200, 5)));
        assert_eq!(near.next_frame(), 300);
    }

    #[test]
    fn test_it_is_gone_within_the_fade() {
        for why in ["closed", "busy", "stalled"] {
            let queued = if why == "stalled" { FADE } else { 300 };
            let (near, mut end) = playing(queued);
            assert!(near.is_open() && near.is_heard());
            if why == "closed" {
                near.close();
            }
            let mut last = 0.1f32;
            for _ in 0..FADE / BUFFER {
                for x in buffer(&mut end, why == "busy").iter().step_by(2) {
                    assert!((0.0..0.004).contains(&(last - x)), "{why}: {last} to {x}");
                    last = *x;
                }
            }
            assert!(last < 1e-6, "{why}: {last}");
            buffer(&mut end, why == "busy");
            assert!(!near.is_open() && !near.is_heard(), "{why}");
            // It doesn't come back by itself.
            near.push(&[0.1; 200]);
            assert_eq!(buffer(&mut end, false), [0.0; 20], "{why}");
        }
    }

    #[test]
    fn test_it_is_never_louder_than_its_cap() {
        let (near, mut end) = overlay(RATE, 2);
        near.open();
        near.push(&[9.0, f32::NAN].repeat(200));
        let out: Vec<f32> = (0..10).flat_map(|_| buffer(&mut end, false)).collect();
        assert!(out.chunks(2).all(|f| f[0] <= MOST && f[1] == 0.0));
        assert_eq!(out[198], MOST);
    }
}
