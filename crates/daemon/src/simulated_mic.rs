// SPDX-License-Identifier: Apache-2.0

//! A microphone that isn't there: it hears what the engine writes to its
//! outputs, each channel a little later and quieter than the one before. The
//! app's end-to-end tests (`crates/gui/ui/e2e/`) calibrate with it.

use std::sync::{Arc, Mutex};

use audio_ninja::input::{InputError, Recorder};

use crate::audio_engine::{AudioEngineHandle, OutputTap};
use crate::calibrate::RecorderFactory;

/// The first speaker is about this far away, in time.
const NEAREST_MS: usize = 5;
/// Each further channel arrives this much later, and `STEP_GAIN` as loud.
const STEP_MS: usize = 2;
const STEP_GAIN: f32 = 0.8;

struct SimulatedMic {
    audio: AudioEngineHandle,
    tap: OutputTap,
    rate: u32,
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
        Ok(hear(channels.map(Vec::as_slice), from, self.rate))
    }
}

/// What the channels sound like together at the seat, from sample `from` to
/// the end of what they have played.
fn hear<'a>(channels: impl Iterator<Item = &'a [f32]>, from: usize, rate: u32) -> Vec<f32> {
    let mut mic = Vec::new();
    for (i, samples) in channels.enumerate() {
        let delay = (NEAREST_MS + i * STEP_MS) * rate as usize / 1000;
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
    Arc::new(move |_device, rate| {
        let tap: OutputTap = Arc::new(Mutex::new(Default::default()));
        audio.set_tap(Some(tap.clone()));
        Ok(Box::new(SimulatedMic {
            audio: audio.clone(),
            tap,
            rate,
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
            hear([&click[..], &click[..]].into_iter(), from, 48_000)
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
}
