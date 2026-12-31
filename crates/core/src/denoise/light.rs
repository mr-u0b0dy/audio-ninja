// SPDX-License-Identifier: Apache-2.0

//! RNNoise through `nnnoiseless`, its port to Rust: a small network that sets
//! a level for each of 22 bands, and a filter for what lies between the
//! harmonics of a voice.

use nnnoiseless::DenoiseState;

use super::{Network, HOP};

/// Frames from a sample going in to it coming out.
const DELAY: usize = HOP;
/// It wants samples the size of 16-bit ones.
const SCALE: f32 = 32_768.0;

pub struct Light {
    channels: Vec<Box<DenoiseState<'static>>>,
}

impl Light {
    pub fn new(channels: usize) -> Self {
        Self {
            channels: (0..channels.max(1)).map(|_| DenoiseState::new()).collect(),
        }
    }
}

impl Network for Light {
    fn delay(&self) -> usize {
        DELAY
    }

    fn process(&mut self, frame: &mut [Vec<f32>]) {
        let mut input = [0.0f32; HOP];
        let mut output = [0.0f32; HOP];
        for (state, ch) in self.channels.iter_mut().zip(frame) {
            for (i, x) in input.iter_mut().zip(ch.iter()) {
                *i = x * SCALE;
            }
            state.process_frame(&mut output, &input);
            for (x, o) in ch.iter_mut().zip(&output) {
                *x = o / SCALE;
            }
        }
    }
}
