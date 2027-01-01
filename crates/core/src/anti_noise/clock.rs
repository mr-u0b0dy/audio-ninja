// SPDX-License-Identifier: Apache-2.0

//! When each sample of a device is heard or was played, close enough to tell
//! the phase of a 200 Hz tone: 0.1 ms is 7°.
//!
//! [`crate::room_noise::ArrivalClock`] leaves an error of 2 ms as it is,
//! which doesn't matter to its model of a room. Here it would.

use std::collections::VecDeque;

const WINDOW_SECONDS: f64 = 1.0;
/// The line goes through this many windows, and has a slope from
/// [`FOR_A_SLOPE`] on.
const WINDOWS: usize = 24;
const FOR_A_SLOPE: usize = 6;
/// Windows until the time holds still.
pub const SETTLED: usize = 3;
/// How fast a time that is off is put right, in seconds per second. At
/// 200 Hz that turns the phase by 14° in a second, which can be followed.
const REPAIR: f64 = 200e-6;
/// Clocks are at most this far apart.
const MOST_DRIFT: f64 = 500e-6;
/// Off by this much at once, sound was lost, or the device plays later now.
const JUMP_SECONDS: f64 = 0.005;

/// The time of each sample by its number, from when stretches of them arrived
/// or were due. Like [`ArrivalClock`], it goes by the earliest of each window.
#[derive(Debug)]
pub struct SampleClock {
    rate: f64,
    /// The first sample's number, and its time in seconds.
    first: Option<(u64, f64)>,
    earliest: f64,
    window_end: f64,
    /// Of each window: the middle on the device's own clock, and the earliest.
    windows: VecDeque<(f64, f64)>,
    /// From which second on, what is added to the device's own time, and by
    /// how much that changes in a second.
    offset: (f64, f64, f64),
}

impl SampleClock {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            first: None,
            earliest: f64::INFINITY,
            window_end: WINDOW_SECONDS,
            windows: VecDeque::new(),
            offset: (0.0, 0.0, 0.0),
        }
    }

    /// Sample `number` is heard at `seconds`, or a little before. False if the
    /// device has jumped: what was learnt about it is void.
    pub fn at(&mut self, number: u64, seconds: f64) -> bool {
        let (first, start) = *self.first.get_or_insert((number, seconds));
        let own = (number as f64 - first as f64) / self.rate;
        let late = seconds - start - own;
        self.earliest = self.earliest.min(late);
        if self.windows.is_empty() {
            self.offset = (own, self.earliest, 0.0);
        }
        if own < self.window_end {
            return true;
        }
        let earliest = std::mem::replace(&mut self.earliest, f64::INFINITY);
        let middle = self.window_end - WINDOW_SECONDS / 2.0;
        self.window_end = own + WINDOW_SECONDS;
        if self.settled() && (earliest - self.line(middle).0).abs() > JUMP_SECONDS {
            return false;
        }
        if self.windows.len() == WINDOWS {
            self.windows.pop_front();
        }
        self.windows.push_back((middle, earliest));
        let (there, slope) = self.line(own);
        if self.windows.len() <= SETTLED {
            self.offset = (own, there, slope);
            return true;
        }
        let now = self.offset.1 + self.offset.2 * (own - self.offset.0);
        // All of what is off within the next window, but gently.
        let repair = ((there - now) / WINDOW_SECONDS).clamp(-REPAIR, REPAIR);
        self.offset = (own, now, slope + repair);
        true
    }

    /// The times are good, and don't jump any more.
    pub fn settled(&self) -> bool {
        self.windows.len() >= SETTLED
    }

    /// Where the windows say that the offset is at `own`, and its slope.
    fn line(&self, own: f64) -> (f64, f64) {
        let n = self.windows.len() as f64;
        let x = self.windows.iter().map(|w| w.0).sum::<f64>() / n;
        let y = self.windows.iter().map(|w| w.1).sum::<f64>() / n;
        let xy: f64 = self.windows.iter().map(|w| (w.0 - x) * (w.1 - y)).sum();
        let xx: f64 = self.windows.iter().map(|w| (w.0 - x).powi(2)).sum();
        let slope = if self.windows.len() >= FOR_A_SLOPE {
            (xy / xx).clamp(-MOST_DRIFT, MOST_DRIFT)
        } else {
            0.0
        };
        (y + slope * (own - x), slope)
    }

    /// When sample `number` is heard, in the seconds that [`Self::at`] has.
    pub fn time(&self, number: f64) -> Option<f64> {
        let (first, start) = self.first?;
        let own = (number - first as f64) / self.rate;
        let (from, offset, slope) = self.offset;
        Some(start + own + offset + slope * (own - from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A device 80 ppm fast whose samples arrive up to 8 ms late, looked at
    /// every 5 ms.
    fn run(seconds: usize, jump_at: f64) -> (SampleClock, f64, bool) {
        let mut clock = SampleClock::new(48_000);
        let (mut worst, mut fine) = (0.0f64, true);
        let mut reference = None;
        for i in 0..seconds * 100 {
            let number = i as u64 * 480;
            let true_time = 7.0 + number as f64 / (48_000.0 * (1.0 + 80e-6));
            let jump = if true_time - 7.0 > jump_at { 0.02 } else { 0.0 };
            let late = (i * 37 % 41) as f64 / 41.0 * 0.008;
            fine &= clock.at(number, true_time + late + jump);
            if clock.settled() && fine {
                let off = clock.time(number as f64).unwrap() - true_time;
                let reference = *reference.get_or_insert(off);
                worst = worst.max((off - reference).abs());
            }
        }
        (clock, worst, fine)
    }

    #[test]
    fn test_it_follows_a_fast_clock_through_late_arrivals() {
        let (clock, worst, fine) = run(90, f64::INFINITY);
        assert!(fine && clock.settled());
        assert!(worst < 0.0006, "{worst}");
    }

    #[test]
    fn test_it_says_when_sound_was_lost() {
        assert!(!run(20, 12.0).2);
    }
}
