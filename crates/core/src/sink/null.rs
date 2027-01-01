// SPDX-License-Identifier: Apache-2.0

//! A sink that discards audio at real-time pace, for headless machines and tests.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::local::Link;
use super::{
    consume_into_counting, ring_capacity, ChannelOrder, LocalOutput, RingSink, SinkCapabilities,
    SinkInfo, SinkKind, SinkShared,
};

/// What a null sink behaves like; all but the first are for tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Like {
    Plain,
    /// A surround output on Linux: ALSA's order, and stereo until more
    /// channels are needed.
    Alsa,
    /// One that has to wake up: it fills its buffer, then takes nothing for
    /// [`WAKES_AFTER`].
    Late,
    /// One that is unplugged [`LEAVES_AFTER`] it was opened.
    Leaves,
}

const WAKES_AFTER: Duration = Duration::from_secs(1);
const LEAVES_AFTER: Duration = Duration::from_millis(700);

/// Which null sink it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Output {
    pub channels: usize,
    pub like: Like,
}

impl Output {
    pub fn plain(channels: usize) -> Self {
        Self {
            channels,
            like: Like::Plain,
        }
    }

    /// The channels it opens with by default.
    fn usual(self) -> usize {
        match self.like {
            Like::Alsa => self.channels.min(2),
            Like::Plain | Like::Late | Like::Leaves => self.channels,
        }
    }
}

/// The sink as it is used.
pub(super) fn info(output: Output) -> SinkInfo {
    super::local::as_used(device(output), Link::Wired)
}

pub(super) fn device(output: Output) -> SinkInfo {
    let channels = output.channels;
    let (suffix, name, order) = match output.like {
        Like::Plain => ("", "", ChannelOrder::Wave),
        Like::Alsa => (":alsa", ", ALSA order", ChannelOrder::Alsa),
        Like::Late => (":late", ", wakes up late", ChannelOrder::Wave),
        Like::Leaves => (":leaves", ", goes away", ChannelOrder::Wave),
    };
    let id = match (channels, output.like) {
        (2, Like::Plain) => "null".to_string(),
        _ => format!("null:{channels}{suffix}"),
    };
    SinkInfo {
        id,
        name: format!("Null output ({channels} ch{name})"),
        kind: SinkKind::Null,
        channels: output.usual(),
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: channels,
            sample_rates: vec![44_100, 48_000, 88_200, 96_000, 192_000],
            stereo_zone: false,
        },
        clock_domain: "system".to_string(),
        is_default: false,
        codec: None,
        local: Some(LocalOutput::wired(channels, order)),
    }
}

/// A wake-up this late (it sleeps 5 ms) means the thread was paused. The
/// engine keeps ~100 ms queued, so only a pause of the whole process or
/// machine, not of the sink alone, can leave the ring short after one.
const STALL: Duration = Duration::from_millis(50);
/// How long after such a pause the engine gets to refill the ring before a
/// short ring counts as an underrun again.
const RECOVERY: Duration = Duration::from_millis(50);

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

/// Frames due between the start of the current run and `now`; as many as
/// a second's worth if the start is unknown.
fn frames_since_run_start(shared: &SinkShared, now: Instant, sample_rate: u32) -> usize {
    let since = shared.running_since_ns.load(Ordering::Acquire);
    if since <= 0 {
        return sample_rate as usize;
    }
    let start = super::time_origin() + Duration::from_nanos(since as u64);
    (now.saturating_duration_since(start).as_secs_f64() * sample_rate as f64) as usize
}

/// With at least `min_channels` channels, which it has to have.
pub(super) fn open(output: Output, min_channels: usize, sample_rate: u32) -> RingSink {
    let channels = output.usual().max(min_channels);
    let (producer, mut consumer) =
        rtrb::RingBuffer::<f32>::new(ring_capacity(sample_rate, channels));
    let shared = Arc::new(SinkShared::default());
    let alive = Arc::new(AtomicBool::new(true));
    #[cfg(feature = "anc")]
    let (overlay, mut overlay_end) = super::overlay::recorded_overlay(sample_rate, channels);

    let thread = {
        let shared = shared.clone();
        let alive = alive.clone();
        std::thread::Builder::new()
            .name("audio-ninja-null-sink".into())
            .spawn(move || {
                let mut scratch = vec![0.0f32; sample_rate as usize * channels];
                if output.like == Like::Late {
                    let buffer = &mut scratch[..sample_rate as usize / 10 * channels];
                    consume_into_counting(&mut consumer, &shared, buffer, channels, None, false);
                    std::thread::sleep(WAKES_AFTER);
                }
                let started = Instant::now();
                let mut frames_due: u64 = 0;
                let mut was_running = false;
                let mut last_wake = started;
                // Underruns aren't counted until then (after a pause).
                let mut quiet_until = started;
                while alive.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(5));
                    let now = Instant::now();
                    if output.like == Like::Leaves && now - started > LEAVES_AFTER {
                        shared.device_errors.fetch_add(1, Ordering::Relaxed);
                        break;
                    }
                    if now.duration_since(last_wake) >= STALL {
                        quiet_until = now + RECOVERY;
                    }
                    last_wake = now;
                    // This thread was just paused along with the engine (a
                    // VM or the whole process stopping): a short ring is not
                    // the engine falling behind, so it isn't counted while
                    // the engine refills. The frames are still consumed, so
                    // the sink stays on real time.
                    let quiet = now < quiet_until;
                    // Pace against the wall clock so sleep jitter doesn't
                    // drift. Measured at `now`, so a pause later in this
                    // pass falls into the next one, which sees it.
                    let target =
                        (now.duration_since(started).as_secs_f64() * sample_rate as f64) as u64;
                    let mut n = ((target - frames_due) as usize).min(sample_rate as usize);
                    frames_due = target;
                    let running = shared.running.load(Ordering::Acquire);
                    if running && !was_running {
                        // A run starts when the engine says, not when this
                        // thread next wakes: frames due before then are not
                        // part of it. Otherwise a late wake looks like a late
                        // start, or audio played before its time.
                        n = n.min(frames_since_run_start(&shared, now, sample_rate));
                    }
                    was_running = running;
                    if n == 0 {
                        continue;
                    }
                    // These frames fell due over the last `n` frames of
                    // time; the first of them was "heard" that long ago.
                    let first_due =
                        now.checked_sub(Duration::from_secs_f64(n as f64 / sample_rate as f64));
                    consume_into_counting(
                        &mut consumer,
                        &shared,
                        &mut scratch[..n * channels],
                        channels,
                        first_due,
                        !quiet,
                    );
                    #[cfg(feature = "anc")]
                    overlay_end.mix_into(
                        &mut scratch[..n * channels],
                        running,
                        super::since_origin_ns(first_due.unwrap_or(now)),
                    );
                }
            })
            .expect("spawn null sink thread")
    };

    RingSink {
        info: SinkInfo {
            channels,
            ..device(output)
        },
        sample_rate,
        producer,
        shared,
        #[cfg(feature = "anc")]
        overlay: Some(Arc::new(overlay)),
        _backend: Box::new(PacingThread {
            alive,
            thread: Some(thread),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn since(shared: &SinkShared, at: Instant) {
        let ns = at.duration_since(super::super::time_origin()).as_nanos() as i64;
        shared.running_since_ns.store(ns.max(1), Ordering::Release);
    }

    #[test]
    fn test_run_counts_only_frames_since_it_started() {
        let shared = SinkShared::default();
        // Well after the time origin. `Instant::now()` right after setting
        // the origin can land in the same clock tick on Windows (100 ns), and
        // a run stored as starting at the origin is kept 1 ns later (0 means
        // "unknown"), which made this exact count 479.
        let start = super::super::time_origin() + Duration::from_secs(1);
        since(&shared, start);
        let now = start + Duration::from_millis(10);
        assert_eq!(frames_since_run_start(&shared, now, 48_000), 480);
        // A run that has not started yet has nothing due.
        assert_eq!(frames_since_run_start(&shared, start, 48_000), 0);
    }

    #[test]
    fn test_unknown_run_start_does_not_limit() {
        let shared = SinkShared::default();
        assert_eq!(
            frames_since_run_start(&shared, Instant::now(), 48_000),
            48_000
        );
    }
}
