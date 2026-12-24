// SPDX-License-Identifier: Apache-2.0

//! A sink that discards audio at real-time pace, for headless machines and tests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{
    consume_into, ring_capacity, RingSink, SinkCapabilities, SinkInfo, SinkKind, SinkShared,
};

pub(super) fn info(channels: usize) -> SinkInfo {
    SinkInfo {
        id: if channels == 2 {
            "null".to_string()
        } else {
            format!("null:{channels}")
        },
        name: format!("Null output ({channels} ch)"),
        kind: SinkKind::Null,
        channels,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: channels,
            sample_rates: vec![44_100, 48_000, 88_200, 96_000, 192_000],
        },
        clock_domain: "system".to_string(),
        is_default: false,
    }
}

/// The most a null sink consumes per wake-up. Far below what the engine
/// keeps queued (at least ~100 ms), so the engine has always had the time
/// to refill before a wake-up consumes.
const MAX_STEP: Duration = Duration::from_millis(20);

/// A null sink's own time. It follows the wall clock, but a late wake-up
/// (the thread or the whole machine paused) moves it on by at most
/// [`MAX_STEP`]: the rest is skipped, not played in a burst. Nothing is
/// heard from a null sink, so skipping costs nothing, while a burst would
/// drain the ring faster than real time and count an underrun the engine
/// did not cause.
struct NullClock {
    rate: f64,
    last: Instant,
    /// Frames due but not consumed yet (the fraction of one frame).
    owed: f64,
}

impl NullClock {
    fn new(rate: u32, now: Instant) -> Self {
        Self {
            rate: rate as f64,
            last: now,
            owed: 0.0,
        }
    }

    /// Frames to consume at `now`.
    fn due(&mut self, now: Instant) -> usize {
        let elapsed = now.saturating_duration_since(self.last).min(MAX_STEP);
        self.last = now;
        self.owed += elapsed.as_secs_f64() * self.rate;
        let n = self.owed.floor();
        self.owed -= n;
        n as usize
    }
}

/// Stops and joins the pacing thread when the sink is dropped.
struct PacingThread {
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for PacingThread {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub(super) fn open(channels: usize, sample_rate: u32) -> RingSink {
    let (producer, mut consumer) =
        rtrb::RingBuffer::<f32>::new(ring_capacity(sample_rate, channels));
    let shared = Arc::new(SinkShared::default());
    let alive = Arc::new(AtomicBool::new(true));

    let thread = {
        let shared = shared.clone();
        let alive = alive.clone();
        std::thread::Builder::new()
            .name("audio-ninja-null-sink".into())
            .spawn(move || {
                let max_frames = (MAX_STEP.as_secs_f64() * sample_rate as f64).ceil() as usize;
                let mut scratch = vec![0.0f32; max_frames * channels];
                let mut clock = NullClock::new(sample_rate, Instant::now());
                while alive.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(5));
                    let n = clock.due(Instant::now()).min(max_frames);
                    if n == 0 {
                        continue;
                    }
                    // These frames fell due over the last `n` frames of
                    // time; the first of them was "heard" that long ago.
                    let first_due = Instant::now()
                        .checked_sub(Duration::from_secs_f64(n as f64 / sample_rate as f64));
                    consume_into(
                        &mut consumer,
                        &shared,
                        &mut scratch[..n * channels],
                        channels,
                        first_due,
                    );
                }
            })
            .expect("spawn null sink thread")
    };

    RingSink {
        info: info(channels),
        sample_rate,
        producer,
        shared,
        _backend: Box::new(PacingThread {
            alive,
            thread: Some(thread),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn test_null_clock_follows_real_time_in_small_steps() {
        let t0 = Instant::now();
        let mut clock = NullClock::new(48_000, t0);
        // Uneven wake-ups, as sleep gives them: no frame lost or gained.
        let mut total = 0;
        let mut at = t0;
        for step in [5, 6, 5, 7, 5, 9, 5, 13] {
            at += step * MS;
            total += clock.due(at);
        }
        assert_eq!(total, 55 * 48);
        // Fractions of a frame carry over.
        let mut clock = NullClock::new(44_100, t0);
        let total: usize = (1..=1000).map(|i| clock.due(t0 + i * MS)).sum();
        assert_eq!(total, 44_100);
    }

    #[test]
    fn test_null_clock_skips_a_stall_instead_of_bursting() {
        let t0 = Instant::now();
        let mut clock = NullClock::new(48_000, t0);
        // Paused for half a second: at most one step is consumed...
        assert_eq!(clock.due(t0 + 500 * MS), 20 * 48);
        // ...and real time is followed again from there.
        assert_eq!(clock.due(t0 + 505 * MS), 5 * 48);
        // Time going backwards (it cannot, but) consumes nothing.
        assert_eq!(clock.due(t0 + 400 * MS), 0);
    }
}
