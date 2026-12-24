// SPDX-License-Identifier: Apache-2.0

//! Per-channel level metering and output channel fitting.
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

const MINUS_3DB: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Which source channels, at what gain, make each output channel; `None`
/// where nothing better than copying by position is known.
///
/// Channel orders are the WAVE/SMPTE ones: 5.1 is L R C LFE Ls Rs; 7.1 is
/// L R C LFE Lb Rb Ls Rs; quad is L R Lb Rb. The LFE is dropped from
/// fold-downs, as ITU-R BS.775 does.
fn mix_matrix(src: usize, dst: usize) -> Option<Vec<Vec<(usize, f32)>>> {
    let h = MINUS_3DB;
    let stereo: Vec<Vec<(usize, f32)>> = match src {
        2 => vec![vec![(0, 1.0)], vec![(1, 1.0)]],
        4 => vec![vec![(0, 1.0), (2, h)], vec![(1, 1.0), (3, h)]],
        6 => vec![
            vec![(0, 1.0), (2, h), (4, h)],
            vec![(1, 1.0), (2, h), (5, h)],
        ],
        8 => vec![
            vec![(0, 1.0), (2, h), (4, h), (6, h)],
            vec![(1, 1.0), (2, h), (5, h), (7, h)],
        ],
        _ => Vec::new(),
    };
    match (src, dst) {
        // Mono on both front speakers.
        (1, d) if d >= 2 => {
            let mut m = vec![Vec::new(); d];
            m[0] = vec![(0, 1.0)];
            m[1] = vec![(0, 1.0)];
            Some(m)
        }
        // Down to stereo, then the average of left and right.
        (_, 1) if !stereo.is_empty() => {
            let mono = stereo
                .iter()
                .flatten()
                .map(|&(c, g)| (c, 0.5 * g))
                .collect();
            Some(vec![mono])
        }
        (4 | 6 | 8, 2) => Some(stereo),
        // 7.1 to 5.1: each side's two surrounds share its surround speaker.
        (8, 6) => Some(vec![
            vec![(0, 1.0)],
            vec![(1, 1.0)],
            vec![(2, 1.0)],
            vec![(3, 1.0)],
            vec![(4, h), (6, h)],
            vec![(5, h), (7, h)],
        ]),
        _ => None,
    }
}

/// Map `block` onto `dst_channels` output channels.
///
/// - equal counts: copied unchanged
/// - mono → 2 or more: on the first two (front left and right)
/// - quad, 5.1 or 7.1 → stereo: ITU-R BS.775 fold-down (centre and
///   surrounds at −3 dB, LFE dropped); → mono: that, averaged
/// - 7.1 → 5.1: side and back surrounds combined at −3 dB each
/// - otherwise: the first `min(src, dst)` channels are copied, the rest are
///   silent
pub fn fit_channels(block: &AudioBlock, dst_channels: usize) -> AudioBlock {
    let src = block.channels.len();
    let frames = block.frame_len();

    if src == dst_channels {
        return block.clone();
    }

    if let Some(matrix) = mix_matrix(src, dst_channels) {
        let channels = matrix
            .iter()
            .map(|inputs| {
                let mut out = vec![0.0f32; frames];
                for &(c, g) in inputs {
                    for (o, &x) in out.iter_mut().zip(&block.channels[c]) {
                        *o += g * x;
                    }
                }
                out
            })
            .collect();
        return AudioBlock {
            sample_rate: block.sample_rate,
            channels,
        };
    }

    let channels = (0..dst_channels)
        .map(|i| {
            block
                .channels
                .get(i)
                .cloned()
                .unwrap_or_else(|| vec![0.0; frames])
        })
        .collect();
    AudioBlock {
        sample_rate: block.sample_rate,
        channels,
    }
}
