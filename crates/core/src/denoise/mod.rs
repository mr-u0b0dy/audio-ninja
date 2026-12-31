// SPDX-License-Identifier: Apache-2.0

//! Takes background noise out of a live input: a fan, a hum, hiss, traffic.
//!
//! Both strengths are networks that learnt what speech sounds like, and keep
//! that. [`NoiseReduction::Light`] leaves most music alone;
//! [`NoiseReduction::Strong`] takes music out like any other noise.
//!
//! They work on 48 kHz in steps of 10 ms. A [`Cleaner`] fits them to the
//! blocks and the rate of an input, at the cost of a constant delay.

#[cfg(feature = "denoise")]
mod light;
#[cfg(feature = "denoise")]
mod strong;

use std::collections::VecDeque;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::resample::Resampler;
use crate::AudioBlock;

/// The rate the networks work at.
const RATE: u32 = 48_000;
/// Frames they take at a time.
const HOP: usize = 480;
/// Steps for which a sound echoes in what they make of the next ones.
const MEMORY_STEPS: usize = 5;
/// Weight of a new block in the processor time shown.
const LOAD_SMOOTHING: f64 = 0.05;

/// How much noise is taken out of a live input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoiseReduction {
    #[default]
    Off,
    /// RNNoise: next to no work for the processor, and 20 ms.
    Light,
    /// DeepFilterNet 3: only voices are left; 40 ms.
    Strong,
}

/// What a [`Cleaner`] costs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CleaningStatus {
    pub level: NoiseReduction,
    /// Added to the input's own latency.
    pub added_ms: f64,
    /// Share of one processor core.
    pub processor_percent: f64,
}

trait Network: Send {
    /// Frames from a sample going in to it coming out.
    fn delay(&self) -> usize;
    /// Replace [`HOP`] frames per channel by cleaned ones.
    fn process(&mut self, frame: &mut [Vec<f32>]);
}

#[cfg(feature = "denoise")]
fn network(level: NoiseReduction, channels: usize) -> Result<Option<Box<dyn Network>>, String> {
    Ok(match level {
        NoiseReduction::Off => None,
        NoiseReduction::Light => Some(Box::new(light::Light::new(channels))),
        NoiseReduction::Strong => Some(Box::new(strong::Strong::new(channels)?)),
    })
}

#[cfg(not(feature = "denoise"))]
fn network(level: NoiseReduction, _channels: usize) -> Result<Option<Box<dyn Network>>, String> {
    match level {
        NoiseReduction::Off => Ok(None),
        _ => Err("this build has no noise reduction".into()),
    }
}

/// Cleans the blocks of one input, each as long as it came.
pub struct Cleaner {
    level: NoiseReduction,
    network: Box<dyn Network>,
    rate: u32,
    /// To the networks' rate and back.
    resamplers: Option<(Resampler, Resampler)>,
    /// What waits for a whole step, and what is ready, by channel.
    waiting: Vec<Vec<f32>>,
    ready: Vec<VecDeque<f32>>,
    /// Frames from a sample going in to it coming out.
    delay: usize,
    /// Frames still to be silenced: they were heard before a pause.
    stale: usize,
    load: Option<f64>,
}

impl Cleaner {
    /// `None` for [`NoiseReduction::Off`]. The strong network takes about a
    /// tenth of a second to load: not for the audio thread.
    pub fn new(level: NoiseReduction, rate: u32, channels: usize) -> Result<Option<Self>, String> {
        let channels = channels.max(1);
        let Some(network) = network(level, channels)? else {
            return Ok(None);
        };
        let resamplers = (rate != RATE).then(|| {
            (
                Resampler::new(rate, RATE, channels),
                Resampler::new(RATE, rate, channels),
            )
        });
        // With this much in hand, any block that goes in comes out as long:
        // at most a step less one frame is waiting, and a little is held back
        // by each resampler.
        let scaled = |frames: usize| (frames as u64 * rate as u64).div_ceil(RATE as u64) as usize;
        let held = resamplers.as_ref().map_or(0, |(up, down)| {
            up.half_width() + scaled(down.half_width()) + 2
        });
        let in_hand = scaled(HOP - 1) + held;
        // The resamplers hold frames back but do not shift them.
        let delay = scaled(network.delay()) + in_hand;
        Ok(Some(Self {
            level,
            network,
            rate,
            resamplers,
            waiting: vec![Vec::with_capacity(2 * HOP); channels],
            ready: vec![VecDeque::from(vec![0.0; in_hand]); channels],
            delay,
            stale: 0,
            load: None,
        }))
    }

    pub fn level(&self) -> NoiseReduction {
        self.level
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.waiting.len()
    }

    /// Frames from a sample going in to it coming out.
    pub fn delay(&self) -> usize {
        self.delay
    }

    pub fn status(&self) -> CleaningStatus {
        CleaningStatus {
            level: self.level,
            added_ms: self.delay as f64 * 1000.0 / self.rate as f64,
            processor_percent: self.load.unwrap_or(0.0) * 100.0,
        }
    }

    /// The input starts again after a pause: what is still inside is not to
    /// be heard any more.
    pub fn restart(&mut self) {
        let memory = MEMORY_STEPS * HOP * self.rate as usize / RATE as usize;
        self.stale = self.delay + memory;
    }

    /// Clean `block`, in the rate and channels this was made for. What comes
    /// out went in [`Self::delay`] frames before.
    pub fn process(&mut self, block: &mut AudioBlock) {
        let frames = block.frame_len();
        if frames == 0 || block.channels.len() != self.channels() {
            return;
        }
        let started = Instant::now();
        let resampled;
        let input = match &mut self.resamplers {
            Some((up, _)) => {
                resampled = up.process(block);
                &resampled
            }
            None => &*block,
        };
        for (waiting, ch) in self.waiting.iter_mut().zip(&input.channels) {
            waiting.extend_from_slice(ch);
        }
        let steps = self.waiting[0].len() / HOP;
        for step in 0..steps {
            let mut frame: Vec<Vec<f32>> = self
                .waiting
                .iter()
                .map(|w| w[step * HOP..(step + 1) * HOP].to_vec())
                .collect();
            self.network.process(&mut frame);
            if let Some((_, down)) = &mut self.resamplers {
                let cleaned = AudioBlock {
                    sample_rate: RATE,
                    channels: frame,
                };
                frame = down.process(&cleaned).channels;
            }
            for (ready, ch) in self.ready.iter_mut().zip(&frame) {
                ready.extend(ch);
            }
        }
        for waiting in &mut self.waiting {
            waiting.drain(..steps * HOP);
        }
        for (ready, ch) in self.ready.iter_mut().zip(&mut block.channels) {
            debug_assert!(ready.len() >= frames, "{} < {frames}", ready.len());
            for x in ch.iter_mut() {
                *x = ready.pop_front().unwrap_or(0.0);
            }
        }
        if self.stale > 0 {
            let silent = self.stale.min(frames);
            for ch in &mut block.channels {
                ch[..silent].fill(0.0);
            }
            self.stale -= silent;
        }
        let load = started.elapsed().as_secs_f64() * self.rate as f64 / frames as f64;
        let before = self.load.unwrap_or(load);
        self.load = Some(before + LOAD_SMOOTHING * (load - before));
    }
}
