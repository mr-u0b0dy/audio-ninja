// SPDX-License-Identifier: Apache-2.0

//! Engine time, presentation timestamps, and clock-offset estimation.
//!
//! Every time value here is `i64` nanoseconds on some [`Clock`]'s monotonic
//! timeline. Two machines' clocks differ by an offset that changes slowly
//! (drift, typically under 100 ppm). [`ClockEstimator`] learns both from
//! NTP-style exchanges, so a block stamped on the engine's clock can be
//! played at the right moment on a speaker's clock.

use std::collections::VecDeque;
#[cfg(target_has_atomic = "64")]
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Instant;

const NANOS_PER_SEC: i128 = 1_000_000_000;

/// A monotonic source of time.
pub trait Clock: Send + Sync {
    /// Nanoseconds since this clock's epoch. Never goes backwards.
    fn now_ns(&self) -> i64;
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn now_ns(&self) -> i64 {
        (**self).now_ns()
    }
}

/// The machine's monotonic clock, counted from when it was created.
#[derive(Clone, Debug)]
pub struct MonotonicClock {
    epoch: Instant,
}

impl MonotonicClock {
    pub fn new() -> Self {
        Self {
            epoch: Instant::now(),
        }
    }

    /// The `Instant` at which this clock reads `ns`.
    pub fn instant_at(&self, ns: i64) -> Instant {
        self.epoch + std::time::Duration::from_nanos(ns.max(0) as u64)
    }

    /// What this clock reads at `instant` (negative before its epoch).
    pub fn ns_at(&self, instant: Instant) -> i64 {
        match instant.checked_duration_since(self.epoch) {
            Some(d) => d.as_nanos() as i64,
            None => -(self.epoch.duration_since(instant).as_nanos() as i64),
        }
    }
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for MonotonicClock {
    fn now_ns(&self) -> i64 {
        self.epoch.elapsed().as_nanos() as i64
    }
}

/// A clock moved by hand. For tests and simulations, and not on the boards that
/// can't count so far in one step.
#[cfg(target_has_atomic = "64")]
#[derive(Debug, Default)]
pub struct ManualClock {
    now: AtomicI64,
}

#[cfg(target_has_atomic = "64")]
impl ManualClock {
    pub fn new(start_ns: i64) -> Self {
        Self {
            now: AtomicI64::new(start_ns),
        }
    }

    pub fn set(&self, ns: i64) {
        self.now.store(ns, Ordering::SeqCst);
    }

    pub fn advance(&self, ns: i64) {
        self.now.fetch_add(ns, Ordering::SeqCst);
    }
}

#[cfg(target_has_atomic = "64")]
impl Clock for ManualClock {
    fn now_ns(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

/// Another clock seen through a fixed offset and a rate error: reads
/// `base + offset + base·drift_ppm/1e6`. Simulates a remote machine.
pub struct SkewedClock<C: Clock> {
    pub base: C,
    pub offset_ns: i64,
    pub drift_ppm: f64,
}

impl<C: Clock> Clock for SkewedClock<C> {
    fn now_ns(&self) -> i64 {
        let b = self.base.now_ns();
        b + self.offset_ns + (b as f64 * self.drift_ppm / 1e6) as i64
    }
}

/// Maps frame numbers of one playback run to the time they must be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaTimeline {
    /// When frame 0 is due, on the engine clock.
    pub anchor_ns: i64,
    pub sample_rate: u32,
}

impl MediaTimeline {
    pub fn new(anchor_ns: i64, sample_rate: u32) -> Self {
        Self {
            anchor_ns,
            sample_rate,
        }
    }

    /// Presentation time of `frame`.
    pub fn pts(&self, frame: u64) -> i64 {
        self.anchor_ns + (frame as i128 * NANOS_PER_SEC / self.sample_rate as i128) as i64
    }

    /// Frames that should have been heard by `now_ns`.
    pub fn frames_due(&self, now_ns: i64) -> u64 {
        if now_ns <= self.anchor_ns {
            return 0;
        }
        ((now_ns - self.anchor_ns) as i128 * self.sample_rate as i128 / NANOS_PER_SEC) as u64
    }
}

/// One NTP-style exchange. `t1`/`t4` are on the local clock (request sent,
/// response received); `t2`/`t3` on the remote clock (request received,
/// response sent).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncSample {
    pub t1: i64,
    pub t2: i64,
    pub t3: i64,
    pub t4: i64,
}

/// `t2`/`t3` come from the network, so the arithmetic runs in i128 and
/// results saturate to i64; [`ClockEstimator::add`] rejects samples whose
/// results do not fit.
impl SyncSample {
    fn wide(&self) -> [i128; 4] {
        [self.t1, self.t2, self.t3, self.t4].map(i128::from)
    }

    fn offset_wide(&self) -> i128 {
        let [t1, t2, t3, t4] = self.wide();
        ((t2 - t1) + (t3 - t4)) / 2
    }

    fn delay_wide(&self) -> i128 {
        let [t1, t2, t3, t4] = self.wide();
        (t4 - t1) - (t3 - t2)
    }

    /// Remote minus local, assuming both network legs took equally long.
    /// The error is at most half the difference between the legs.
    pub fn offset_ns(&self) -> i64 {
        saturate(self.offset_wide())
    }

    /// Round-trip network time, excluding the remote's processing time.
    pub fn delay_ns(&self) -> i64 {
        saturate(self.delay_wide())
    }

    /// Local time the offset was observed at.
    pub fn local_mid_ns(&self) -> i64 {
        let [t1, _, _, t4] = self.wide();
        saturate(t1 + (t4 - t1) / 2)
    }

    /// Offset and delay both fit in i64.
    fn fits(&self) -> bool {
        let fit = |v: i128| i64::try_from(v).is_ok();
        fit(self.offset_wide()) && fit(self.delay_wide())
    }
}

/// `a − b` without overflow, for the fit's floating-point maths.
fn span(a: i64, b: i64) -> f64 {
    (a as i128 - b as i128) as f64
}

fn saturate(v: i128) -> i64 {
    v.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// Offset and rate of a remote clock relative to the local one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Fit {
    /// Local time the fit is centred on.
    t_ref: i64,
    /// Remote − local at `t_ref`, in ns.
    offset: f64,
    /// d(offset)/d(local): the rate error, dimensionless.
    drift: f64,
}

/// Estimates a remote clock's offset and drift from [`SyncSample`]s.
///
/// It keeps a window of recent samples and fits a line through the offsets
/// of the fastest round trips. Fast round trips leave the least room for
/// asymmetric network delay, which is what limits NTP-style accuracy.
#[derive(Clone, Debug)]
pub struct ClockEstimator {
    samples: VecDeque<SyncSample>,
    capacity: usize,
    fit: Option<Fit>,
}

/// Fraction of the window (fastest round trips) used for the fit.
const SELECT_FRACTION: usize = 4;
/// Fewest samples used for a fit.
const MIN_SELECTED: usize = 4;
/// Real oscillators stay well inside this; larger slopes are noise.
const MAX_DRIFT: f64 = 500e-6;

impl Default for ClockEstimator {
    fn default() -> Self {
        Self::new(64)
    }
}

impl ClockEstimator {
    pub fn new(capacity: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(capacity.max(1)),
            capacity: capacity.max(1),
            fit: None,
        }
    }

    /// Add a sample. Impossible ones (negative round trip, or values too
    /// far apart to compute with) are rejected.
    pub fn add(&mut self, sample: SyncSample) -> bool {
        if !sample.fits() || sample.delay_ns() < 0 || sample.t4 < sample.t1 {
            return false;
        }
        if self.samples.len() == self.capacity {
            self.samples.pop_front();
        }
        self.samples.push_back(sample);
        self.refit();
        true
    }

    pub fn sample_count(&self) -> usize {
        self.samples.len()
    }

    pub fn reset(&mut self) {
        self.samples.clear();
        self.fit = None;
    }

    /// True once enough samples have been seen to trust the estimate.
    pub fn is_synced(&self) -> bool {
        self.samples.len() >= MIN_SELECTED
    }

    /// Fastest round trip in the window.
    pub fn min_delay_ns(&self) -> Option<i64> {
        self.samples.iter().map(SyncSample::delay_ns).min()
    }

    /// Remote − local at local time `local_ns`.
    pub fn offset_ns(&self, local_ns: i64) -> Option<i64> {
        let f = self.fit?;
        Some((f.offset + f.drift * span(local_ns, f.t_ref)).round() as i64)
    }

    /// How much faster the remote clock runs, in parts per million.
    pub fn drift_ppm(&self) -> Option<f64> {
        self.fit.map(|f| f.drift * 1e6)
    }

    /// The remote clock's reading at local time `local_ns`.
    pub fn to_remote(&self, local_ns: i64) -> Option<i64> {
        Some(local_ns.saturating_add(self.offset_ns(local_ns)?))
    }

    /// The local time at which the remote clock reads `remote_ns`.
    pub fn to_local(&self, remote_ns: i64) -> Option<i64> {
        let f = self.fit?;
        // remote = local + offset + drift·(local − t_ref), solved for local.
        let local = (remote_ns as f64 - f.offset + f.drift * f.t_ref as f64) / (1.0 + f.drift);
        Some(local.round() as i64)
    }

    fn refit(&mut self) {
        let mut all: Vec<SyncSample> = self.samples.iter().copied().collect();
        all.sort_by_key(SyncSample::local_mid_ns);

        if all.len() < 3 {
            // Too few points for a slope: trust the fastest round trip.
            let best = *all.iter().min_by_key(|s| s.delay_ns()).unwrap();
            self.fit = Some(Fit {
                t_ref: best.local_mid_ns(),
                offset: best.offset_ns() as f64,
                drift: 0.0,
            });
            return;
        }

        let t_ref = mean_time(&all);

        // 1. Rough rate: a line through the offsets of the fastest round trips.
        let mut fastest = all.clone();
        fastest.sort_by_key(SyncSample::delay_ns);
        let keep = (fastest.len() / SELECT_FRACTION)
            .max(MIN_SELECTED)
            .min(fastest.len());
        fastest.truncate(keep);
        let mut drift = regression_slope(&fastest);

        // 2. Refine the rate from the envelope offsets of each half.
        if all.len() >= 8 {
            let (early, late) = all.split_at(all.len() / 2);
            let (c1, c2) = (mean_time(early), mean_time(late));
            if span(c2, c1) > MIN_RATE_SPAN_NS as f64 {
                for _ in 0..2 {
                    let o1 = envelope(early, drift, c1);
                    let o2 = envelope(late, drift, c2);
                    // Each envelope is taken at its own half's centre, so
                    // their difference is the whole rate, not a correction.
                    drift = ((o2 - o1) / span(c2, c1)).clamp(-MAX_DRIFT, MAX_DRIFT);
                }
            }
        }

        // 3. Offset from the envelope of the whole window.
        self.fit = Some(Fit {
            t_ref,
            offset: envelope(&all, drift, t_ref),
            drift,
        });
    }
}

/// Shortest stretch of time over which a rate is estimated.
const MIN_RATE_SPAN_NS: i64 = 100_000_000;

fn mean_time(samples: &[SyncSample]) -> i64 {
    (samples
        .iter()
        .map(|s| s.local_mid_ns() as i128)
        .sum::<i128>()
        / samples.len() as i128) as i64
}

/// Least-squares slope of offset over time; 0 when the points span too
/// little time to say anything about the rate.
fn regression_slope(samples: &[SyncSample]) -> f64 {
    let n = samples.len() as f64;
    let t0 = mean_time(samples);
    let xs: Vec<f64> = samples.iter().map(|s| span(s.local_mid_ns(), t0)).collect();
    let ys: Vec<f64> = samples.iter().map(|s| s.offset_ns() as f64).collect();
    let x_mean = xs.iter().sum::<f64>() / n;
    let y_mean = ys.iter().sum::<f64>() / n;
    let sxx: f64 = xs.iter().map(|x| (x - x_mean).powi(2)).sum();
    let sxy: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(x, y)| (x - x_mean) * (y - y_mean))
        .sum();
    if sxx > 1e12 {
        (sxy / sxx).clamp(-MAX_DRIFT, MAX_DRIFT)
    } else {
        0.0
    }
}

/// The offset at local time `at`, from the tightest bounds the samples give.
///
/// A request's one-way reading `t2 − t1` is the offset plus the forward
/// delay, so it can only overstate the offset; the reply's `t3 − t4` is the
/// offset minus the return delay and can only understate it. The lowest and
/// highest of these bracket the true offset; delayed packets never tighten
/// the bracket, so they cannot pull the estimate.
fn envelope(samples: &[SyncSample], drift: f64, at: i64) -> f64 {
    let mut upper = f64::INFINITY;
    let mut lower = f64::NEG_INFINITY;
    for s in samples {
        let rate = drift * span(s.local_mid_ns(), at);
        upper = upper.min(span(s.t2, s.t1) - rate);
        lower = lower.max(span(s.t3, s.t4) - rate);
    }
    (upper + lower) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sample_math() {
        // Remote is 1000 ns ahead; 100 ns each way; 50 ns processing.
        let s = SyncSample {
            t1: 0,
            t2: 1100,
            t3: 1150,
            t4: 250,
        };
        assert_eq!(s.offset_ns(), 1000);
        assert_eq!(s.delay_ns(), 200);
        assert_eq!(s.local_mid_ns(), 125);
    }

    #[test]
    fn test_rejects_impossible_samples() {
        let mut e = ClockEstimator::default();
        assert!(!e.add(SyncSample {
            t1: 100,
            t2: 0,
            t3: 500,
            t4: 200
        }));
        assert_eq!(e.sample_count(), 0);
        assert_eq!(e.offset_ns(0), None);
    }

    #[test]
    fn test_timeline() {
        let t = MediaTimeline::new(1_000_000, 48_000);
        assert_eq!(t.pts(0), 1_000_000);
        assert_eq!(t.pts(48_000), 1_001_000_000);
        assert_eq!(t.frames_due(0), 0);
        assert_eq!(t.frames_due(1_000_000 + 500_000_000), 24_000);
    }

    #[test]
    fn test_skewed_clock() {
        let base = ManualClock::new(1_000_000_000);
        let c = SkewedClock {
            base,
            offset_ns: 5,
            drift_ppm: 100.0,
        };
        assert_eq!(c.now_ns(), 1_000_000_000 + 5 + 100_000);
    }
}
