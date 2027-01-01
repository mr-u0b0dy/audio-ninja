// SPDX-License-Identifier: Apache-2.0

//! What a microphone does to the sound it hears, and how to take that out of
//! a calibration.

use crate::calibration::{level_band, Response, SpeakerMeasurement};

/// The most that is made up for, either way. Beyond that there is more noise
/// than sound.
const MOST_DB: f64 = 20.0;
/// A curve must say something about this range to be used at all.
const NEEDED_HZ: (f64, f64) = (200.0, 5_000.0);
/// Below this it knows how a subwoofer is heard.
const BASS_HZ: f64 = 50.0;

/// How loud a microphone hears each frequency, beside its middle range.
#[derive(Clone, Debug, PartialEq)]
pub struct MicCurve {
    /// Hz and dB, from the lowest frequency up.
    points: Vec<(f64, f64)>,
}

impl MicCurve {
    /// `None` for a list that can't be one: too few points, values that no
    /// microphone has, or the same value everywhere, which is how a phone
    /// says that it doesn't know.
    pub fn new(mut points: Vec<(f64, f64)>) -> Option<Self> {
        points.retain(|(hz, db)| hz.is_finite() && db.is_finite() && *hz > 0.0);
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.dedup_by(|a, b| a.0 == b.0);
        let (first, last) = (points.first()?, points.last()?);
        if first.0 > NEEDED_HZ.0 || last.0 < NEEDED_HZ.1 {
            return None;
        }
        if points.iter().all(|p| p.1 == first.1) {
            return None;
        }
        let mut curve = Self { points };
        let middle = curve.at(1_000.0);
        curve.points.iter_mut().for_each(|p| p.1 -= middle);
        let sane = curve.points.iter().all(|p| p.1.abs() <= 60.0);
        sane.then_some(curve)
    }

    /// dB at `hz`: between two points along a line, outside them as at the
    /// nearest.
    pub fn at(&self, hz: f64) -> f64 {
        let after = self.points.partition_point(|p| p.0 < hz);
        match (
            after.checked_sub(1).map(|i| self.points[i]),
            self.points.get(after),
        ) {
            (Some((lo, a)), Some(&(hi, b))) => a + (b - a) * (hz / lo).ln() / (hi / lo).ln(),
            (Some((_, a)), None) => a,
            (None, Some(&(_, b))) => b,
            (None, None) => 0.0,
        }
    }

    /// Whether it says how a subwoofer is heard.
    pub fn knows_bass(&self) -> bool {
        self.points[0].0 <= BASS_HZ
    }

    fn take_out_of(&self, response: &mut Response) {
        for (hz, db) in response.freqs.iter().zip(&mut response.db) {
            *db -= self.at(*hz).clamp(-MOST_DB, MOST_DB);
        }
    }

    /// `measured` as a microphone would have heard it that hears everything
    /// equally loud.
    pub fn correct(&self, measured: &mut SpeakerMeasurement) {
        let analysis = &mut measured.analysis;
        self.take_out_of(&mut analysis.response);
        analysis.level_db = analysis.response.band_level(level_band(measured.is_lfe));
    }
}

/// What is known about the microphone of a recording.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Hearing {
    /// A microphone of the computer. The person knows what it is good for.
    #[default]
    Unknown,
    /// The one in a phone.
    Phone {
        /// From the phone's maker.
        curve: Option<MicCurve>,
        /// The phone may still change the sound, such as its level.
        processed: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_curve_is_read_between_its_points() {
        let curve = MicCurve::new(vec![
            (10_000.0, 7.0),
            (100.0, -3.0),
            (1_000.0, 1.0),
            (50.0, -9.0),
        ])
        .unwrap();
        // 0 dB is at 1 kHz.
        assert_eq!(curve.at(1_000.0), 0.0);
        assert_eq!((curve.at(20.0), curve.at(50.0)), (-10.0, -10.0));
        assert_eq!((curve.at(100.0), curve.at(20_000.0)), (-4.0, 6.0));
        assert!((curve.at(316.228) + 2.0).abs() < 1e-3);
        assert!(curve.knows_bass());
    }

    #[test]
    fn test_what_says_nothing_is_no_curve() {
        let over = |db: [f64; 3]| {
            let hz = [100.0, 1_000.0, 10_000.0];
            MicCurve::new(hz.into_iter().zip(db).collect())
        };
        assert!(over([-1.0, 0.0, 2.0]).is_some());
        assert!(over([0.0; 3]).is_none(), "a phone that doesn't know");
        assert!(over([-90.0, 0.0, 0.0]).is_none());
        assert!(over([f64::NAN, 0.0, 2.0]).is_none(), "no bass is left");
        assert!(MicCurve::new(vec![]).is_none());
        assert!(MicCurve::new(vec![(1_000.0, 0.0), (2_000.0, 1.0)]).is_none());
    }
}
