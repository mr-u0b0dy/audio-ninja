// SPDX-License-Identifier: Apache-2.0

//! The Sendspin time filter: a two-dimensional Kalman filter that follows
//! the server's clock, its offset and its drift. Written from the
//! specification's "Time filter" section, with the parameters it gives.
//! Times are µs.

/// Offset and drift random walk, in µs per √µs and 1 per √µs.
const PROCESS_STD_DEV: f64 = 0.0;
const DRIFT_PROCESS_STD_DEV: f64 = 1e-11;
const FORGET_FACTOR: f64 = 2.0;
const ADAPTIVE_CUTOFF: f64 = 3.0;
const MIN_SAMPLES: u32 = 100;
const DRIFT_SIGNIFICANCE: f64 = 2.0;
const MAX_ERROR_SCALE: f64 = 0.5;

/// One time exchange: when it was asked and answered here (`t1`, `t4`) and
/// there (`t2`, `t3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exchange {
    pub t1: i64,
    pub t2: i64,
    pub t3: i64,
    pub t4: i64,
}

impl Exchange {
    /// The offset seen and the most it can be wrong by. `None` if the
    /// numbers make no sense.
    pub fn measure(&self) -> Option<Measurement> {
        let [t1, t2, t3, t4] = [self.t1, self.t2, self.t3, self.t4].map(i128::from);
        Some(Measurement {
            offset: i64::try_from(((t2 - t1) + (t3 - t4)) / 2).ok()?,
            max_error: i64::try_from(((t4 - t1) - (t3 - t2)) / 2).ok()?,
            at: self.t4,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Measurement {
    pub offset: i64,
    pub max_error: i64,
    /// Our time.
    pub at: i64,
}

/// Follows the server's clock.
#[derive(Clone, Debug)]
pub struct TimeFilter {
    offset: f64,
    drift: f64,
    p_oo: f64,
    p_od: f64,
    p_dd: f64,
    last_update: i64,
    count: u32,
    use_drift: bool,
}

impl Default for TimeFilter {
    fn default() -> Self {
        Self {
            offset: 0.0,
            drift: 0.0,
            p_oo: f64::INFINITY,
            p_od: 0.0,
            p_dd: 0.0,
            last_update: 0,
            count: 0,
            use_drift: false,
        }
    }
}

impl TimeFilter {
    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn update(&mut self, m: Measurement) {
        if m.at <= self.last_update || m.max_error <= 0 {
            return;
        }
        let dt = (m.at - self.last_update) as f64;
        self.last_update = m.at;
        let (seen, max_error) = (m.offset as f64, m.max_error as f64);
        let r = (MAX_ERROR_SCALE * max_error).powi(2);
        match self.count {
            0 => {
                self.offset = seen;
                self.p_oo = r;
                self.drift = 0.0;
                self.count = 1;
                return;
            }
            1 => {
                self.drift = (seen - self.offset) / dt;
                self.p_dd = (self.p_oo + r) / dt.powi(2);
                self.offset = seen;
                self.p_oo = r;
                self.count = 2;
                return;
            }
            _ => {}
        }
        // Predict.
        let offset = self.offset + self.drift * dt;
        let mut p_oo = self.p_oo
            + 2.0 * self.p_od * dt
            + self.p_dd * dt.powi(2)
            + PROCESS_STD_DEV.powi(2) * dt;
        let mut p_od = self.p_od + self.p_dd * dt;
        let mut p_dd = self.p_dd + DRIFT_PROCESS_STD_DEV.powi(2) * dt;
        let y = seen - offset;
        if self.count < MIN_SAMPLES {
            self.count += 1;
        } else if y.abs() > ADAPTIVE_CUTOFF * max_error {
            // The clocks moved: trust the past less.
            for p in [&mut p_oo, &mut p_od, &mut p_dd] {
                *p *= FORGET_FACTOR.powi(2);
            }
        }
        // Correct.
        let s = p_oo + r;
        let (k_o, k_d) = (p_oo / s, p_od / s);
        self.offset = offset + k_o * y;
        self.drift += k_d * y;
        self.p_dd = p_dd - k_d * p_od;
        self.p_od = p_od - k_d * p_oo;
        self.p_oo = p_oo - k_o * p_oo;
        self.use_drift = self.drift.powi(2) > DRIFT_SIGNIFICANCE.powi(2) * self.p_dd;
    }

    /// Our time when the server's clock reads `server`. `None` before the
    /// first measurement.
    pub fn to_client(&self, server: i64) -> Option<i64> {
        if self.count == 0 {
            return None;
        }
        let d = if self.use_drift { self.drift } else { 0.0 };
        let last = self.last_update as f64;
        // Differences first: f64 has no room for µs of a whole epoch and
        // their fractions.
        let since = (i128::from(server) - i128::from(self.last_update)) as f64 - self.offset;
        let t = last + since / (1.0 + d);
        Some(t.round() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server clock `offset` µs ahead that runs `ppm` fast, asked every
    /// `every` µs with a jittery network.
    fn follow(offset: i64, ppm: f64, every: i64, n: i64) -> (TimeFilter, impl Fn(i64) -> i64) {
        let theirs = move |t: i64| t + offset + (t as f64 * ppm / 1e6) as i64;
        let mut f = TimeFilter::default();
        for i in 0..n {
            let t1 = 1_000_000 + i * every;
            let (there, back) = (300 + i * 7 % 90, 300 + i * 13 % 110);
            let t2 = theirs(t1 + there);
            let e = Exchange {
                t1,
                t2,
                t3: t2 + 20,
                t4: t1 + there + 20 + back,
            };
            f.update(e.measure().unwrap());
        }
        (f, theirs)
    }

    #[test]
    fn test_follows_offset_and_drift() {
        for ppm in [0.0, 80.0, -120.0] {
            let (f, theirs) = follow(3_600_000_000, ppm, 1_000_000, 120);
            // Ten seconds after the last exchange.
            let t = 131_000_000;
            let got = f.to_client(theirs(t)).unwrap();
            assert!((got - t).abs() < 100, "{ppm} ppm: {} µs off", got - t);
        }
    }

    #[test]
    fn test_first_measurement_is_enough_to_start() {
        let mut f = TimeFilter::default();
        assert_eq!((f.count(), f.to_client(5)), (0, None));
        f.update(Measurement {
            offset: -400,
            max_error: 10,
            at: 1000,
        });
        assert_eq!((f.count(), f.to_client(600)), (1, Some(1000)));
    }

    #[test]
    fn test_nonsense_is_left_out() {
        let (mut f, _) = follow(1000, 0.0, 1_000_000, 5);
        let before = f.to_client(9_000_000);
        for (max_error, at) in [(0, 99_000_000), (-5, 99_000_000), (10, 1)] {
            f.update(Measurement {
                offset: 77_777,
                max_error,
                at,
            });
        }
        assert_eq!(f.to_client(9_000_000), before);
        let far = Exchange {
            t1: i64::MIN,
            t2: i64::MAX,
            t3: i64::MAX,
            t4: i64::MIN,
        };
        assert_eq!(far.measure(), None);
    }

    #[test]
    fn test_catches_up_when_the_clock_jumps() {
        let (mut f, _) = follow(1000, 0.0, 1_000_000, 150);
        for i in 0..60 {
            let at = 200_000_000 + i * 1_000_000;
            f.update(Measurement {
                offset: 51_000,
                max_error: 300,
                at,
            });
        }
        let got = f.to_client(260_051_000).unwrap();
        assert!((got - 260_000_000).abs() < 300, "{got}");
    }
}
