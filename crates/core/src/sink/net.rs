// SPDX-License-Identifier: Apache-2.0

//! Pacing shared by network sinks.
//!
//! A network sink sends audio as soon as the engine writes it, each chunk
//! stamped with its presentation time. Nothing local consumes it, so a
//! pacing thread plays the part of a device: it counts frames as their time
//! comes, so the engine sees progress, queue depth, heard times and
//! underruns as for a local sink.

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{time_origin, SinkShared};
use crate::clock::Clock;

const PACE: Duration = Duration::from_millis(5);

pub(crate) fn frames_to_ns(frames: u64, rate: u32) -> i64 {
    (frames as u128 * 1_000_000_000 / rate.max(1) as u128) as i64
}

/// Whole frames between `now` and `end`.
pub(crate) fn frames_until(end_ns: i64, now_ns: i64, rate: u32) -> u64 {
    if end_ns <= now_ns {
        return 0;
    }
    ((end_ns - now_ns) as u128 * rate as u128 / 1_000_000_000) as u64
}

/// What the engine has handed the sink, shared with its pacing thread.
#[derive(Default)]
struct Schedule {
    /// Frames accepted since the sink opened.
    written: AtomicU64,
    /// Frames dropped by flushes.
    flushed: AtomicU64,
    /// Engine-clock time just after the last accepted frame.
    end_ns: AtomicI64,
}

/// The pacing thread and the bookkeeping it shares with the sink.
pub(crate) struct PacedOutput {
    shared: Arc<SinkShared>,
    sched: Arc<Schedule>,
    clock: Arc<dyn Clock>,
    rate: u32,
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl PacedOutput {
    /// Start pacing. `on_flush` runs on the pacing thread when the engine
    /// asks for queued audio to be dropped: tell the receiver to drop it.
    pub(crate) fn start(
        name: &str,
        clock: Arc<dyn Clock>,
        rate: u32,
        on_flush: Box<dyn Fn() + Send>,
    ) -> Self {
        let shared = Arc::new(SinkShared::default());
        let sched = Arc::new(Schedule::default());
        let alive = Arc::new(AtomicBool::new(true));
        let thread = {
            let pacer = Pacer {
                shared: shared.clone(),
                sched: sched.clone(),
                clock: clock.clone(),
                rate,
                on_flush,
            };
            let alive = alive.clone();
            std::thread::Builder::new()
                .name(name.into())
                .spawn(move || pacer.run(&alive))
                .expect("spawn sink pacing thread")
        };
        Self {
            shared,
            sched,
            clock,
            rate,
            alive,
            thread: Some(thread),
        }
    }

    pub(crate) fn shared(&self) -> &Arc<SinkShared> {
        &self.shared
    }

    /// Frames accepted and not yet due.
    pub(crate) fn queued_frames(&self) -> usize {
        let now = self.clock.now_ns();
        let unplayed = self
            .sched
            .written
            .load(Ordering::Acquire)
            .saturating_sub(self.sched.flushed.load(Ordering::Acquire))
            .saturating_sub(self.shared.frames_played.load(Ordering::Relaxed));
        frames_until(self.sched.end_ns.load(Ordering::Acquire), now, self.rate).min(unplayed)
            as usize
    }

    /// Where audio written without a presentation time goes: after what is
    /// queued, or `lead_ns` from now.
    pub(crate) fn next_pts(&self, lead_ns: i64) -> i64 {
        let now = self.clock.now_ns();
        let end = self.sched.end_ns.load(Ordering::Acquire);
        if end > now {
            end
        } else {
            now + lead_ns
        }
    }

    /// Record that `frames` were sent to be heard from `pts_ns`.
    pub(crate) fn wrote(&self, pts_ns: i64, frames: u64) {
        self.sched.written.fetch_add(frames, Ordering::AcqRel);
        self.sched
            .end_ns
            .store(pts_ns + frames_to_ns(frames, self.rate), Ordering::Release);
    }
}

impl Drop for PacedOutput {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Pacer {
    shared: Arc<SinkShared>,
    sched: Arc<Schedule>,
    clock: Arc<dyn Clock>,
    rate: u32,
    on_flush: Box<dyn Fn() + Send>,
}

impl Pacer {
    fn run(&self, alive: &AtomicBool) {
        let (sh, sched) = (&*self.shared, &*self.sched);
        let mut was_empty = true;
        while alive.load(Ordering::Acquire) {
            std::thread::sleep(PACE);
            if sh.flush.load(Ordering::Acquire) {
                let played = sh.frames_played.load(Ordering::Relaxed);
                let written = sched.written.load(Ordering::Acquire);
                sched
                    .flushed
                    .store(written.saturating_sub(played), Ordering::Release);
                sched.end_ns.store(self.clock.now_ns(), Ordering::Release);
                (self.on_flush)();
                sh.flush.store(false, Ordering::Release);
                was_empty = true;
                continue;
            }
            // Chunks carry exact presentation times: nothing to align.
            sh.align_frames.store(0, Ordering::Release);
            if !sh.running.load(Ordering::Acquire) {
                continue;
            }

            let now = self.clock.now_ns();
            let at = Instant::now();
            let played = sh.frames_played.load(Ordering::Relaxed);
            let unplayed = sched
                .written
                .load(Ordering::Acquire)
                .saturating_sub(sched.flushed.load(Ordering::Acquire))
                .saturating_sub(played);
            let end = sched.end_ns.load(Ordering::Acquire);
            let queued = frames_until(end, now, self.rate).min(unplayed);
            let played = played + (unplayed - queued);
            sh.frames_played.store(played, Ordering::Relaxed);

            if queued > 0 {
                // Frame `played` is heard when the queue in front of it has.
                let due = end - frames_to_ns(queued, self.rate);
                let ns =
                    at.saturating_duration_since(time_origin()).as_nanos() as i64 + (due - now);
                sh.heard_frame.store(played, Ordering::Relaxed);
                sh.heard_at_ns.store(ns.max(1), Ordering::Release);
                was_empty = false;
            } else {
                if !was_empty && !sh.draining.load(Ordering::Acquire) {
                    sh.underruns.fetch_add(1, Ordering::Relaxed);
                }
                was_empty = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frames_until() {
        assert_eq!(frames_until(0, 10, 48_000), 0);
        assert_eq!(frames_until(1_000_000_000, 0, 48_000), 48_000);
        assert_eq!(frames_to_ns(48_000, 48_000), 1_000_000_000);
    }
}
