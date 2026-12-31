// SPDX-License-Identifier: Apache-2.0

//! Bringing what was played and what the microphone heard onto one clock.

use std::collections::VecDeque;

const NANOS: f64 = 1e9;

/// What the speakers play, by when it is due. A few seconds of it.
#[derive(Default)]
pub struct Reel {
    rate: u32,
    /// When the first frame here is due.
    start_ns: i64,
    channels: Vec<VecDeque<f32>>,
    /// The filter that reads it, for [`PHASES`] places between two frames.
    filters: Vec<Vec<f32>>,
}

const PHASES: usize = 1024;

/// How long the reel keeps what was played.
const KEPT_SECONDS: f64 = 3.0;
/// Half the length of the filter that reads the reel, in samples of
/// [`super::RATE`].
const HALF_WIDTH: f64 = 8.0;
/// What is kept of the frequencies below half of [`super::RATE`].
const CUTOFF: f64 = 0.92;

impl Reel {
    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    fn frames(&self) -> usize {
        self.channels.first().map_or(0, VecDeque::len)
    }

    /// When what is known ends.
    pub fn end_ns(&self) -> i64 {
        self.start_ns + self.ns(self.frames())
    }

    fn ns(&self, frames: usize) -> i64 {
        (frames as f64 / f64::from(self.rate.max(1)) * NANOS).round() as i64
    }

    pub fn clear(&mut self) {
        self.channels.clear();
    }

    /// Add frames that are due at `pts_ns`. What was there for that time or a
    /// later one is replaced: it never played.
    pub fn push<'a>(
        &mut self,
        pts_ns: i64,
        rate: u32,
        channels: impl ExactSizeIterator<Item = &'a [f32]>,
    ) {
        let off = (pts_ns - self.end_ns()) as f64 / NANOS * f64::from(rate);
        let fits = rate == self.rate && channels.len() == self.channels.len();
        if !fits || off.abs() > KEPT_SECONDS * f64::from(rate) || pts_ns <= self.start_ns {
            if rate != self.rate {
                self.rate = rate;
                self.filters = filters(rate);
            }
            self.start_ns = pts_ns;
            self.channels = vec![VecDeque::new(); channels.len()];
        } else if off.abs() >= 1.5 {
            let frames = (self.frames() as i64 + off.round() as i64).max(0) as usize;
            self.channels.iter_mut().for_each(|c| c.resize(frames, 0.0));
        }
        for (kept, new) in self.channels.iter_mut().zip(channels) {
            kept.extend(new);
        }
        let keep = (KEPT_SECONDS * f64::from(rate)) as usize;
        let old = self.frames().saturating_sub(keep);
        if old > 0 {
            self.start_ns += self.ns(old);
            self.channels.iter_mut().for_each(|c| {
                c.drain(..old);
            });
        }
    }

    /// `n` samples of channel `c` at [`super::RATE`], the first at `from_ns`.
    /// Silence where nothing is known.
    pub fn read(&self, c: usize, from_ns: i64, n: usize) -> Vec<f32> {
        let kept = &self.channels[c];
        let rate = f64::from(self.rate);
        let step = rate / f64::from(super::RATE);
        let first = (from_ns - self.start_ns) as f64 / NANOS * rate;
        (0..n)
            .map(|i| {
                let place = ((first + i as f64 * step) * PHASES as f64).round() as i64;
                let phases = PHASES as i64;
                let filter = &self.filters[place.rem_euclid(phases) as usize];
                let from = place.div_euclid(phases) + 1 - filter.len() as i64 / 2;
                let skipped = (-from).max(0) as usize;
                let from = from.max(0) as usize;
                if from >= kept.len() || skipped >= filter.len() {
                    return 0.0;
                }
                let filter = &filter[skipped..];
                let to = kept.len().min(from + filter.len());
                let frames = kept.range(from..to);
                frames.zip(filter).map(|(x, f)| x * f).sum()
            })
            .collect()
    }
}

/// Of the frames around each place between two of them.
fn filters(rate: u32) -> Vec<Vec<f32>> {
    // Below that rate nothing has to be left out.
    let scale = (f64::from(rate) / f64::from(super::RATE)).max(1.0);
    let half = (HALF_WIDTH * scale).ceil() as usize;
    let filter = |phase| {
        let at = phase as f64 / PHASES as f64;
        let weight = |k: usize| {
            let x = (k as f64 + 1.0 - half as f64 - at) / scale;
            if x.abs() >= HALF_WIDTH {
                return 0.0;
            }
            let window = (std::f64::consts::FRAC_PI_2 * x / HALF_WIDTH).cos();
            (sinc(x * CUTOFF) * window * window * CUTOFF / scale) as f32
        };
        (0..2 * half).map(weight).collect()
    };
    (0..PHASES).map(filter).collect()
}

fn sinc(x: f64) -> f64 {
    let x = x * std::f64::consts::PI;
    if x.abs() < 1e-6 {
        1.0
    } else {
        x.sin() / x
    }
}

/// When each sample of an input was heard, going by when it arrived.
///
/// Samples arrive late by turns, never early, so the earliest ones of a few
/// seconds tell the time; a line through those tells how fast the input's own
/// clock runs. That is what counts. How long an input always takes stays
/// unknown, and the model of the room takes it for a longer way. So a time that
/// is a little off is left so: putting it right would upset the model.
pub struct ArrivalClock {
    rate: f64,
    heard: u64,
    /// The earliest arrival in this window, beyond when it was due, and where
    /// the window began.
    earliest: f64,
    window: u64,
    /// Of the windows before: the middle in seconds, and the earliest.
    windows: VecDeque<(f64, f64)>,
    /// What is added to a sample's own time: from which second on, how much,
    /// and by how much that changes in a second.
    offset: Option<(f64, f64, f64)>,
    /// The engine's time that everything here counts from.
    origin_ns: i64,
}

const WINDOW_SECONDS: f64 = 2.0;
const WINDOWS: usize = 30;
/// Fewer windows make no line.
const ENOUGH_WINDOWS: usize = 4;
/// Clocks are at most this far apart.
const MOST_DRIFT: f64 = 500e-6;
/// So much may be off, in seconds. More is put right as slowly as the model of
/// the room can follow.
const MOST_OFF: f64 = 0.002;
const REPAIR: f64 = 20e-6;
/// An input this late lost samples, or stood still.
const LOST_SECONDS: f64 = 0.06;

impl ArrivalClock {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            heard: 0,
            earliest: f64::INFINITY,
            window: 0,
            windows: VecDeque::new(),
            offset: None,
            origin_ns: 0,
        }
    }

    /// `samples` more have arrived by `now_ns`. False if time has jumped, and
    /// what comes before it has nothing to do with what comes now.
    pub fn arrived(&mut self, samples: usize, now_ns: i64) -> bool {
        if self.heard == 0 {
            self.origin_ns = now_ns;
        }
        self.heard += samples as u64;
        let own = self.heard as f64 / self.rate;
        let late = (now_ns - self.origin_ns) as f64 / NANOS - own;
        self.earliest = self.earliest.min(late);
        // Early on nothing is known of how late samples can be.
        if self.windows.is_empty() {
            self.offset = Some((own, self.earliest, 0.0));
        }
        let passed = (self.heard - self.window) as f64 / self.rate;
        if passed < WINDOW_SECONDS {
            return true;
        }
        let earliest = std::mem::replace(&mut self.earliest, f64::INFINITY);
        self.window = self.heard;
        if self
            .windows
            .back()
            .is_some_and(|(_, before)| (earliest - before).abs() > LOST_SECONDS)
        {
            *self = Self::new(self.rate as u32);
            return false;
        }
        if self.windows.len() == WINDOWS {
            self.windows.pop_front();
        }
        self.windows.push_back((own - passed / 2.0, earliest));
        let now = self.offset(own);
        let (there, drift) = self.line(own);
        let off = there - now;
        let repair = if off.abs() > MOST_OFF {
            REPAIR.copysign(off)
        } else {
            0.0
        };
        let change = if self.windows.len() < ENOUGH_WINDOWS {
            0.0
        } else {
            drift + repair
        };
        self.offset = Some((own, now, change));
        true
    }

    fn offset(&self, own: f64) -> f64 {
        self.offset
            .map_or(0.0, |(at, offset, change)| offset + change * (own - at))
    }

    /// The line through the windows: where it is at `own` seconds, and how much
    /// it surely changes in a second, whatever chance did to the windows.
    fn line(&self, own: f64) -> (f64, f64) {
        let n = self.windows.len() as f64;
        let mean = |of: fn(&(f64, f64)) -> f64| self.windows.iter().map(of).sum::<f64>() / n;
        let (x, y) = (mean(|w| w.0), mean(|w| w.1));
        let xy: f64 = self.windows.iter().map(|w| (w.0 - x) * (w.1 - y)).sum();
        let xx: f64 = self.windows.iter().map(|w| (w.0 - x).powi(2)).sum();
        let drift = if xx > 0.0 { xy / xx } else { 0.0 };
        let drift = drift.clamp(-MOST_DRIFT, MOST_DRIFT);
        let off = |w: &(f64, f64)| (w.1 - y - drift * (w.0 - x)).powi(2);
        let scatter: f64 = self.windows.iter().map(off).sum();
        let doubt = 2.0 * (scatter / (n - 2.0).max(1.0) / xx.max(1.0)).sqrt();
        let sure = (drift.abs() - doubt).max(0.0).copysign(drift);
        (y + drift * (own - x), sure)
    }

    /// Samples that have arrived.
    pub fn heard(&self) -> u64 {
        self.heard
    }

    /// The engine's time of the sample with this number.
    pub fn time_ns(&self, sample: u64) -> i64 {
        let own = sample as f64 / self.rate;
        self.origin_ns + ((own + self.offset(own)) * NANOS).round() as i64
    }
}
