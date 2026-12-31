// SPDX-License-Identifier: Apache-2.0

//! A microphone that isn't there: it hears what the engine writes to its
//! outputs, each channel a little later and quieter than the one before, as
//! if speakers stood around the seat. It goes where it is asked to, and hears
//! them from there. The app's end-to-end tests (`crates/gui/ui/e2e/`)
//! calibrate with it.

use std::sync::{Arc, Mutex};

use audio_ninja::input::{InputError, Recorder};
use audio_ninja::placement::SPEED_OF_SOUND_M_S;

use crate::audio_engine::{AudioEngineHandle, OutputTap};
use crate::calibrate::RecorderFactory;

/// The first speaker is about this far away, in time: 1.7 m.
const NEAREST_MS: f64 = 5.0;
/// Each further channel arrives this much later, and `STEP_GAIN` as loud.
const STEP_MS: f64 = 2.0;
const STEP_GAIN: f32 = 0.8;
/// Where the channels' speakers stand, in degrees to the right of the front.
/// About where a 5.1 or 7.1 layout wants them, but not quite.
const AZIMUTHS: [f64; 8] = [-37.0, 26.0, 3.0, 45.0, -118.0, 101.0, -146.0, 139.0];

/// Samples until channel `i` is heard, from the seat's right and front.
fn delay(i: usize, (right, front): (f64, f64), rate: u32) -> usize {
    let metres = SPEED_OF_SOUND_M_S / 1000.0;
    let distance = (NEAREST_MS + i as f64 * STEP_MS) * metres;
    let azimuth = AZIMUTHS[i % AZIMUTHS.len()].to_radians();
    let (x, y) = (distance * azimuth.sin(), distance * azimuth.cos());
    ((x - right).hypot(y - front) / metres * rate as f64 / 1000.0).round() as usize
}

struct SimulatedMic {
    audio: AudioEngineHandle,
    tap: OutputTap,
    rate: u32,
    at: (f64, f64),
}

impl Recorder for SimulatedMic {
    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError> {
        self.audio.set_tap(None);
        self.read_from(0)
    }

    fn read_from(&self, from: usize) -> Result<Vec<f32>, InputError> {
        let data = self.tap.lock().unwrap_or_else(|e| e.into_inner());
        let channels = data.sinks.iter().flat_map(|(_, channels)| channels);
        Ok(hear(channels.map(Vec::as_slice), from, self.at, self.rate))
    }
}

/// What the channels sound like together `at` some place, from sample `from` to
/// the end of what they have played.
fn hear<'a>(
    channels: impl Iterator<Item = &'a [f32]>,
    from: usize,
    at: (f64, f64),
    rate: u32,
) -> Vec<f32> {
    let mut mic = Vec::new();
    for (i, samples) in channels.enumerate() {
        let delay = delay(i, at, rate);
        let gain = 0.5 * STEP_GAIN.powi(i as i32);
        if mic.len() < samples.len().saturating_sub(from) {
            mic.resize(samples.len() - from, 0.0);
        }
        let silent = delay.saturating_sub(from);
        let heard = samples.get((from + silent) - delay..).unwrap_or_default();
        for (m, s) in mic.iter_mut().skip(silent).zip(heard) {
            *m += s * gain;
        }
    }
    mic
}

/// Records from the engine's own outputs instead of an input device.
pub fn recorder(audio: AudioEngineHandle) -> RecorderFactory {
    Arc::new(move |_device, rate, at| {
        let tap: OutputTap = Arc::new(Mutex::new(Default::default()));
        audio.set_tap(Some(tap.clone()));
        Ok(Box::new(SimulatedMic {
            audio: audio.clone(),
            tap,
            rate,
            at,
        }) as Box<dyn Recorder>)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hears_each_channel_later_and_quieter() {
        let mut click = vec![0.0f32; 400];
        click[0] = 1.0;
        let hear_from = |from| {
            hear(
                [&click[..], &click[..]].into_iter(),
                from,
                (0.0, 0.0),
                48_000,
            )
            .into_iter()
            .enumerate()
            .filter(|(_, s)| *s != 0.0)
            .collect::<Vec<_>>()
        };
        assert_eq!(hear_from(0), [(240, 0.5), (336, 0.4)]);
        assert_eq!(hear_from(240), [(0, 0.5), (96, 0.4)]);
        assert_eq!(hear_from(300), [(36, 0.4)]);
        assert_eq!(hear_from(500), []);
    }

    #[test]
    fn hears_the_right_speaker_earlier_on_the_right() {
        let at = |channel, right| delay(channel, (right, 0.0), 48_000);
        assert_eq!((at(0, 0.0), at(1, 0.0)), (240, 336));
        assert!(at(0, 0.5) > 240 + 30);
        assert!(at(1, 0.5) < 336 - 20);
    }
}
