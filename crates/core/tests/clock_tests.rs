// SPDX-License-Identifier: Apache-2.0

//! Clock estimation against simulated remote clocks: injected offset and
//! drift, random asymmetric network delays, outliers.

use audio_ninja::clock::{ClockEstimator, SyncSample};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

const MS: i64 = 1_000_000;

/// A remote clock: `remote(local) = local·(1 + drift) + offset`.
#[derive(Clone, Copy)]
struct Remote {
    offset_ns: i64,
    drift_ppm: f64,
}

impl Remote {
    fn at(&self, local: i64) -> i64 {
        local + self.offset_ns + (local as f64 * self.drift_ppm / 1e6) as i64
    }
}

/// Simulate one exchange starting at local time `t1`, with the given leg
/// delays (ns) and 50 µs of server processing.
fn exchange(remote: Remote, t1: i64, forward: i64, back: i64) -> SyncSample {
    let processing = 50_000;
    SyncSample {
        t1,
        t2: remote.at(t1 + forward),
        t3: remote.at(t1 + forward + processing),
        t4: t1 + forward + processing + back,
    }
}

/// Run `rounds` exchanges every `interval`, legs uniform in 0.2–5 ms, and
/// return the estimator and the local time of the last exchange.
fn simulate(
    remote: Remote,
    rounds: usize,
    interval: i64,
    seed: u64,
    outlier_every: Option<usize>,
) -> (ClockEstimator, i64) {
    let mut rng = StdRng::seed_from_u64(seed);
    let mut est = ClockEstimator::default();
    let mut t = 10_000 * MS; // the local clock has been running a while
    for i in 0..rounds {
        let mut forward = rng.random_range(200_000..5 * MS);
        let back = rng.random_range(200_000..5 * MS);
        if outlier_every.is_some_and(|k| i % k == k - 1) {
            forward += 80 * MS; // a stalled packet on one leg
        }
        assert!(est.add(exchange(remote, t, forward, back)));
        t += interval;
    }
    (est, t - interval)
}

fn max_error_ns(est: &ClockEstimator, remote: Remote, from: i64, to: i64) -> i64 {
    (0..=10)
        .map(|k| from + (to - from) * k / 10)
        .map(|local| (est.to_remote(local).unwrap() - remote.at(local)).abs())
        .max()
        .unwrap()
}

#[test]
fn test_converges_within_1ms_with_offset_and_drift() {
    // 64 exchanges, 100 ms apart (quick start) or 1 s apart (steady state).
    // Legs are uniform in 0.2–5 ms: worse than a wired LAN.
    for (interval, drift_tolerance_ppm) in [(100 * MS, 250.0), (1_000 * MS, 25.0)] {
        for (offset_ns, drift_ppm) in [
            (250 * MS, 100.0),
            (-3_000 * MS, -100.0),
            (42 * MS, 0.0),
            (7 * MS, 35.5),
        ] {
            for seed in 0..20 {
                let remote = Remote {
                    offset_ns,
                    drift_ppm,
                };
                let (est, last) = simulate(remote, 64, interval, seed, None);
                // Accurate across the window and a tenth of it beyond.
                let err = max_error_ns(&est, remote, last - 63 * interval, last + 6 * interval);
                assert!(
                    err < MS,
                    "interval {interval} offset {offset_ns} drift {drift_ppm} seed {seed}: \
                     error {err} ns"
                );
                let drift = est.drift_ppm().unwrap();
                assert!(
                    (drift - drift_ppm).abs() < drift_tolerance_ppm,
                    "interval {interval} seed {seed}: drift {drift} vs {drift_ppm}"
                );
            }
        }
    }
}

#[test]
fn test_outliers_are_ignored() {
    let remote = Remote {
        offset_ns: 500 * MS,
        drift_ppm: -50.0,
    };
    let (est, last) = simulate(remote, 64, 100 * MS, 99, Some(5));
    let err = max_error_ns(&est, remote, last - 3_000 * MS, last + 500 * MS);
    assert!(err < MS, "error {err} ns");
}

#[test]
fn test_first_sample_gives_a_usable_estimate() {
    let remote = Remote {
        offset_ns: 123 * MS,
        drift_ppm: 0.0,
    };
    let mut est = ClockEstimator::default();
    assert!(!est.is_synced());
    est.add(exchange(remote, 0, MS, MS));
    // Symmetric legs: exact.
    assert_eq!(est.offset_ns(0), Some(123 * MS));
    assert_eq!(est.drift_ppm(), Some(0.0));
}

#[test]
fn test_to_local_inverts_to_remote() {
    let remote = Remote {
        offset_ns: -77 * MS,
        drift_ppm: 80.0,
    };
    let (est, last) = simulate(remote, 32, 200 * MS, 3, None);
    for local in [0, last, last + 10_000 * MS] {
        let back = est.to_local(est.to_remote(local).unwrap()).unwrap();
        assert!((back - local).abs() <= 1, "{local} -> {back}");
    }
}

#[test]
fn test_window_tracks_a_changed_clock() {
    // The remote is stepped (e.g. it restarted); old samples age out.
    let mut est = ClockEstimator::new(16);
    let before = Remote {
        offset_ns: 0,
        drift_ppm: 0.0,
    };
    let after = Remote {
        offset_ns: 40 * MS,
        drift_ppm: 0.0,
    };
    let mut t = 0;
    for _ in 0..16 {
        est.add(exchange(before, t, MS, MS));
        t += 100 * MS;
    }
    for _ in 0..16 {
        est.add(exchange(after, t, MS, MS));
        t += 100 * MS;
    }
    assert!((est.offset_ns(t).unwrap() - 40 * MS).abs() < 100_000);
}
