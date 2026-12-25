// SPDX-License-Identifier: Apache-2.0

//! Per-channel level metering.
//!
//! Levels are dBFS relative to a full-scale sample (|x| = 1.0). Peak is the
//! largest absolute sample; RMS of a full-scale sine is therefore −3.01 dBFS.

use crate::AudioBlock;
use serde::Serialize;

/// Lowest level reported; silence reads exactly this.
pub const DBFS_FLOOR: f32 = -120.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ChannelLevels {
    pub peak_db: f32,
    pub rms_db: f32,
    /// True when any sample reached full scale.
    pub clipped: bool,
}

impl Default for ChannelLevels {
    fn default() -> Self {
        Self {
            peak_db: DBFS_FLOOR,
            rms_db: DBFS_FLOOR,
            clipped: false,
        }
    }
}

pub fn linear_to_dbfs(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        DBFS_FLOOR
    } else {
        (20.0 * x.log10()).max(DBFS_FLOOR)
    }
}

fn measure_channel(samples: &[f32]) -> ChannelLevels {
    if samples.is_empty() {
        return ChannelLevels::default();
    }
    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f64;
    for &s in samples {
        let a = s.abs();
        if a > peak {
            peak = a;
        }
        sum_sq += (s as f64) * (s as f64);
    }
    let rms = (sum_sq / samples.len() as f64).sqrt() as f32;
    ChannelLevels {
        peak_db: linear_to_dbfs(peak),
        rms_db: linear_to_dbfs(rms),
        clipped: peak >= 1.0,
    }
}

/// Levels for every channel of `block`.
pub fn measure_block(block: &AudioBlock) -> Vec<ChannelLevels> {
    let mut out = Vec::with_capacity(block.channels.len());
    measure_into(block, &mut out);
    out
}

/// Like [`measure_block`] but reuses `out` to avoid allocating per block.
pub fn measure_into(block: &AudioBlock, out: &mut Vec<ChannelLevels>) {
    out.clear();
    out.extend(block.channels.iter().map(|ch| measure_channel(ch)));
}
