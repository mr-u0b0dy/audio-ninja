// SPDX-License-Identifier: Apache-2.0

//! The listener's tone controls: bass, treble and a ten-band equalizer.
//!
//! They are about taste and work on everything that plays. What calibration
//! corrects for the room is a [`crate::router::Route`]'s EQ, for one speaker.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};

use crate::dsp::{biquad_response_db, high_shelf, low_shelf, Biquad, PeqBand};
use crate::AudioBlock;

/// Allowed gain of each control, in dB.
pub const TONE_RANGE_DB: RangeInclusive<f32> = -12.0..=12.0;
/// What the equalizer's sliders stand for, an octave apart.
pub const EQUALIZER_HZ: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];
/// Where bass and treble have half of their gain.
pub const BASS_HZ: f32 = 150.0;
pub const TREBLE_HZ: f32 = 5_000.0;

/// What the listener has set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToneSettings {
    /// Off leaves the sound alone and keeps the other settings.
    pub enabled: bool,
    pub bass_db: f32,
    pub treble_db: f32,
    /// Gain at each of [`EQUALIZER_HZ`], in dB.
    pub equalizer_db: [f32; EQUALIZER_HZ.len()],
}

impl Default for ToneSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            bass_db: 0.0,
            treble_db: 0.0,
            equalizer_db: [0.0; EQUALIZER_HZ.len()],
        }
    }
}

impl ToneSettings {
    pub fn validate(&self) -> Result<(), String> {
        let (least, most) = (TONE_RANGE_DB.start(), TONE_RANGE_DB.end());
        for (name, db) in [("bass_db", self.bass_db), ("treble_db", self.treble_db)] {
            if !TONE_RANGE_DB.contains(&db) {
                return Err(format!("{name} must be between {least} and {most}"));
            }
        }
        match self
            .equalizer_db
            .iter()
            .zip(EQUALIZER_HZ)
            .find(|(db, _)| !TONE_RANGE_DB.contains(db))
        {
            Some((_, hz)) => Err(format!(
                "equalizer_db at {hz} Hz must be between {least} and {most}"
            )),
            None => Ok(()),
        }
    }
}

/// Bass, treble, then the equalizer's bands.
const FILTERS: usize = 2 + EQUALIZER_HZ.len();
type Gains = [f32; FILTERS];

/// Width of an equalizer band: an octave between the frequencies where it has
/// half of its gain.
const BAND_Q: f32 = std::f32::consts::SQRT_2;
/// Bands above this share of the sample rate are left out.
const HIGHEST: f32 = 0.45;
/// A change goes at this speed, in dB per second, and in steps of so many
/// frames: too small to hear.
const GLIDE_DB_PER_S: f32 = 60.0;
const STEP_FRAMES: usize = 16;
/// A filter without gain is done when what rings on in it is below this.
const SILENT: f64 = 1e-9;

fn coefficients(filter: usize, gain_db: f32, rate: u32) -> [f64; 5] {
    let highest = HIGHEST * rate as f32;
    match filter {
        0 => low_shelf(BASS_HZ.min(highest), gain_db, rate),
        1 => high_shelf(TREBLE_HZ.min(highest), gain_db, rate),
        band => PeqBand {
            freq_hz: EQUALIZER_HZ[band - 2].min(highest),
            gain_db,
            q: BAND_Q,
        }
        .coefficients(rate),
    }
}

/// What the filters in `range` do together at `hz`, in dB.
fn response_db(gains: &Gains, filters: std::ops::Range<usize>, hz: f64, rate: u32) -> f64 {
    filters
        .filter(|&f| gains[f] != 0.0)
        .map(|f| biquad_response_db(&coefficients(f, gains[f], rate), hz, rate))
        .sum()
}

/// The gains of the filters for `settings`.
///
/// Neighbouring bands of an equalizer overlap, so ten sliders at 6 dB would
/// make more than 6 dB. Each band therefore gets what its neighbours leave
/// over, and the sound has at each slider's frequency what the slider says.
fn filter_gains(settings: &ToneSettings, rate: u32) -> Gains {
    let mut gains = [0.0; FILTERS];
    if !settings.enabled {
        return gains;
    }
    gains[0] = settings.bass_db;
    gains[1] = settings.treble_db;
    let wanted = settings.equalizer_db;
    if wanted == [0.0; EQUALIZER_HZ.len()] {
        return gains;
    }
    let bands = EQUALIZER_HZ
        .iter()
        .filter(|hz| **hz <= HIGHEST * rate as f32)
        .count();
    for _ in 0..40 {
        let off: Vec<f32> = (0..bands)
            .map(|b| {
                let now = response_db(&gains, 2..FILTERS, f64::from(EQUALIZER_HZ[b]), rate);
                wanted[b] - now as f32
            })
            .collect();
        if off.iter().all(|db| db.abs() < 0.01) {
            break;
        }
        for (gain, off) in gains[2..].iter_mut().zip(off) {
            *gain += off;
        }
    }
    gains
}

/// The most that `gains` turn any frequency up, in dB; 0 if they only turn down.
fn most_db(gains: &Gains, rate: u32) -> f32 {
    // Six to an octave: the bands are wider than that.
    (0..60)
        .map(|i| 20.0 * 2f64.powf(f64::from(i) / 6.0))
        .filter(|hz| *hz < 0.5 * f64::from(rate))
        .map(|hz| response_db(gains, 0..FILTERS, hz, rate) as f32)
        .fold(0.0, f32::max)
}

/// Puts [`ToneSettings`] on the sound, the same on every channel.
#[derive(Clone, Debug)]
pub struct ToneControl {
    rate: u32,
    settings: ToneSettings,
    now: Gains,
    to: Gains,
    boost_db: f32,
    /// The same after the change under way.
    boost_to: f32,
    /// Nothing has played yet, so there is nothing to glide from.
    fresh: bool,
    /// Of each channel.
    filters: Vec<[Biquad; FILTERS]>,
}

impl ToneControl {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            rate: sample_rate,
            settings: ToneSettings::default(),
            now: [0.0; FILTERS],
            to: [0.0; FILTERS],
            boost_db: 0.0,
            boost_to: 0.0,
            fresh: true,
            filters: Vec::new(),
        }
    }

    pub fn set(&mut self, settings: &ToneSettings) {
        if *settings == self.settings {
            return;
        }
        self.settings = settings.clone();
        self.to = filter_gains(settings, self.rate);
        self.boost_to = most_db(&self.to, self.rate);
        self.boost_db = self.boost_db.max(self.boost_to);
        if self.fresh {
            self.arrive();
        }
    }

    fn arrive(&mut self) {
        self.now = self.to;
        self.boost_db = self.boost_to;
    }

    /// The most that any frequency is turned up now, in dB.
    pub fn boost_db(&self) -> f32 {
        self.boost_db
    }

    pub fn process(&mut self, block: &mut AudioBlock) {
        self.fresh = false;
        if self.filters.len() != block.channels.len() {
            self.filters = vec![self.filters_now(); block.channels.len()];
        }
        let frames = block.frame_len();
        let mut from = 0;
        while from < frames {
            let gliding = self.now != self.to;
            // All the rest at once, if nothing changes on the way.
            let end = if gliding {
                frames.min(from + STEP_FRAMES)
            } else {
                frames
            };
            if gliding {
                self.step((end - from) as f32 / self.rate as f32);
            }
            for (filters, channel) in self.filters.iter_mut().zip(&mut block.channels) {
                for (filter, gain) in filters.iter_mut().zip(self.now) {
                    if gain == 0.0 && filter.is_below(SILENT) {
                        filter.reset();
                        continue;
                    }
                    for x in &mut channel[from..end] {
                        *x = filter.process(*x);
                    }
                    filter.flush_tiny();
                }
            }
            from = end;
        }
    }

    fn filters_now(&self) -> [Biquad; FILTERS] {
        std::array::from_fn(|f| Biquad::new(coefficients(f, self.now[f], self.rate)))
    }

    /// Go on towards the settings for `seconds`.
    fn step(&mut self, seconds: f32) {
        let most = GLIDE_DB_PER_S * seconds;
        for f in 0..FILTERS {
            if self.now[f] == self.to[f] {
                continue;
            }
            self.now[f] += (self.to[f] - self.now[f]).clamp(-most, most);
            let c = coefficients(f, self.now[f], self.rate);
            self.filters
                .iter_mut()
                .for_each(|ch| ch[f].set_coefficients(c));
        }
        if self.now == self.to {
            self.arrive();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn tone(bass_db: f32, treble_db: f32) -> ToneSettings {
        ToneSettings {
            bass_db,
            treble_db,
            ..Default::default()
        }
    }

    fn equalizer(equalizer_db: [f32; 10]) -> ToneSettings {
        ToneSettings {
            equalizer_db,
            ..Default::default()
        }
    }

    fn sine(hz: f32, frames: usize) -> AudioBlock {
        let step = std::f64::consts::TAU * f64::from(hz) / f64::from(RATE);
        let x = (0..frames).map(|i| (step * i as f64).sin() as f32);
        AudioBlock {
            sample_rate: RATE,
            channels: vec![x.collect()],
        }
    }

    /// How much louder a sine gets, in dB, once the filters have settled.
    fn heard_db(settings: &ToneSettings, hz: f32) -> f32 {
        let mut control = ToneControl::new(RATE);
        control.set(settings);
        let input = sine(hz, 2 * RATE as usize);
        let mut out = input.clone();
        control.process(&mut out);
        let power = |b: &AudioBlock| -> f64 {
            let x = &b.channels[0][RATE as usize..];
            x.iter().map(|x| f64::from(x * x)).sum()
        };
        (10.0 * (power(&out) / power(&input)).log10()) as f32
    }

    #[test]
    fn test_flat_and_off_leave_every_sample_alone() {
        let off = ToneSettings {
            enabled: false,
            ..tone(9.0, -9.0)
        };
        for settings in [ToneSettings::default(), off] {
            let mut control = ToneControl::new(RATE);
            control.set(&settings);
            let mut block = sine(100.0, 1024);
            control.process(&mut block);
            assert_eq!(block, sine(100.0, 1024));
            assert_eq!(control.boost_db(), 0.0);
        }
    }

    #[test]
    fn test_bass_and_treble_turn_up_their_end() {
        for (hz, bass, treble) in [(40.0, 6.0, 0.0), (700.0, 0.0, 0.0), (15_000.0, 0.0, 6.0)] {
            let db = heard_db(&tone(6.0, 0.0), hz);
            assert!((db - bass).abs() < 0.2, "bass at {hz} Hz: {db}");
            let db = heard_db(&tone(0.0, 6.0), hz);
            assert!((db - treble).abs() < 0.2, "treble at {hz} Hz: {db}");
        }
    }

    #[test]
    fn test_the_equalizer_does_what_its_sliders_say() {
        let mut one = [0.0; 10];
        one[5] = 12.0;
        for wanted in [
            [6.0; 10],
            [-12.0; 10],
            [6.0, 5.0, 3.0, 0.0, -2.0, -2.0, 0.0, 2.0, 4.0, 5.0],
            [
                12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0,
            ],
            one,
        ] {
            for rate in [44_100, 48_000, 96_000] {
                let gains = filter_gains(&equalizer(wanted), rate);
                for (hz, wanted) in EQUALIZER_HZ.into_iter().zip(wanted) {
                    let db = response_db(&gains, 0..FILTERS, f64::from(hz), rate) as f32;
                    assert!(
                        (db - wanted).abs() < 0.1,
                        "{rate} {hz} Hz: {db}, not {wanted}"
                    );
                }
            }
            for (hz, wanted) in EQUALIZER_HZ.into_iter().zip(wanted) {
                let db = heard_db(&equalizer(wanted_at(hz, wanted)), hz);
                assert!((db - wanted).abs() < 0.1, "alone, {hz} Hz: {db}");
            }
        }
    }

    /// Only the slider at `hz`.
    fn wanted_at(hz: f32, db: f32) -> [f32; 10] {
        EQUALIZER_HZ.map(|f| if f == hz { db } else { 0.0 })
    }

    #[test]
    fn test_bands_that_a_low_rate_cannot_carry_are_left_out() {
        let gains = filter_gains(&equalizer([6.0; 10]), 16_000);
        assert_eq!(gains[2 + 8..], [0.0, 0.0]);
        for hz in &EQUALIZER_HZ[..8] {
            let db = response_db(&gains, 0..FILTERS, f64::from(*hz), 16_000);
            assert!((db - 6.0).abs() < 0.1, "{hz} Hz: {db}");
        }
    }

    #[test]
    fn test_boost_is_the_highest_point_of_the_curve() {
        let boost = |settings: &ToneSettings| {
            let mut control = ToneControl::new(RATE);
            control.set(settings);
            control.boost_db()
        };
        assert!((boost(&tone(6.0, -3.0)) - 6.0).abs() < 0.1);
        assert_eq!(boost(&tone(-6.0, -3.0)), 0.0);
        // The bass control and the equalizer's bass add up.
        let both = ToneSettings {
            equalizer_db: [6.0, 6.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ..tone(6.0, 0.0)
        };
        assert!((11.0..13.0).contains(&boost(&both)), "{}", boost(&both));
    }

    #[test]
    fn test_a_change_glides() {
        let mut control = ToneControl::new(RATE);
        let input = sine(50.0, 2 * RATE as usize);
        let mut out = Vec::new();
        for (i, x) in input.channels[0].chunks(1024).enumerate() {
            match i {
                20 => control.set(&tone(12.0, 0.0)),
                50 => control.set(&ToneSettings {
                    enabled: false,
                    ..tone(12.0, 0.0)
                }),
                _ => {}
            }
            let mut block = AudioBlock {
                sample_rate: RATE,
                channels: vec![x.to_vec()],
            };
            control.process(&mut block);
            out.append(&mut block.channels[0]);
        }
        // A click is a bend that the sine doesn't have at its loudest.
        let bend = |x: &[f32]| {
            x.windows(3)
                .map(|w| (w[0] - 2.0 * w[1] + w[2]).abs())
                .fold(0.0f32, f32::max)
        };
        let loudest = bend(&out[40 * 1024..50 * 1024]);
        assert!(bend(&out) < 1.5 * loudest, "{} {loudest}", bend(&out));
        // And off again is the sound as it was, to the bit.
        let end = out.len() - 4096;
        assert_eq!(out[end..], input.channels[0][end..]);
    }

    #[test]
    fn test_out_of_range() {
        assert!(tone(12.0, -12.0).validate().is_ok());
        assert!(tone(12.5, 0.0).validate().is_err());
        assert!(tone(0.0, f32::NAN).validate().is_err());
        let error = equalizer(wanted_at(1_000.0, 20.0)).validate().unwrap_err();
        assert!(error.contains("1000 Hz"), "{error}");
    }

    #[test]
    fn test_settings_as_text() {
        let all: ToneSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(all, ToneSettings::default());
        let some: ToneSettings = serde_json::from_str(r#"{"bass_db": 3}"#).unwrap();
        assert_eq!(some, tone(3.0, 0.0));
        assert!(serde_json::from_str::<ToneSettings>(r#"{"equalizer_db": [1, 2]}"#).is_err());
    }
}
