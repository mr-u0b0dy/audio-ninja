// SPDX-License-Identifier: Apache-2.0

//! Acoustic sync measurement.
//!
//! Play a click track through the speakers, record it with one microphone,
//! and compare when each channel's click arrives with when it was due. Every
//! channel clicks in turn, so one recording covers all speakers:
//!
//! ```text
//! round 0: ch0 ... ch1 ... ch2 ... (gap)   round 1: ch0 ... ch1 ...
//! ```
//!
//! Clicks are short chirps. A matched filter finds them in the recording and
//! parabolic interpolation places each one to a fraction of a sample.
//! Offsets are reported relative to channel 0 in the same round, so a
//! recorder whose clock runs slightly fast or slow does not skew them.
//!
//! The offsets include each speaker's distance to the microphone (about
//! 2.9 ms per metre); put the microphone at the listening position.

use serde::Serialize;

/// Length of one click.
pub const CLICK_SECONDS: f64 = 0.002;
const CHIRP_START_HZ: f64 = 1_000.0;
const CHIRP_END_HZ: f64 = 8_000.0;
const CLICK_AMPLITUDE: f64 = 0.5;
const NOISE_FACTOR: f32 = 8.0;
/// Blocks with this much more energy than the median are searched.
const SCREEN_FACTOR: f32 = 4.0;
const NOISE_STRIDE: usize = 61;
/// Weakest click, relative to the strongest, that analysis looks for.
const MIN_RELATIVE_LEVEL: f32 = 0.03;

/// Layout of a click track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickTrack {
    pub sample_rate: u32,
    pub channels: usize,
    /// Time between one channel's click and the next one's. Offsets must be
    /// under half of this to be assigned to the right channel.
    pub spacing_s: f64,
    /// How many times every channel clicks.
    pub rounds: usize,
    /// Silence before the first click.
    pub lead_s: f64,
}

impl ClickTrack {
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        Self {
            sample_rate,
            channels,
            spacing_s: 0.5,
            rounds: 8,
            lead_s: 1.0,
        }
    }

    /// Each round has one empty slot after the last channel, so rounds are
    /// easy to tell apart by ear.
    fn slots_per_round(&self) -> usize {
        self.channels + 1
    }

    /// When `channel` clicks in `round`, from the start of the track.
    pub fn click_time(&self, round: usize, channel: usize) -> f64 {
        self.lead_s + (round * self.slots_per_round() + channel) as f64 * self.spacing_s
    }

    pub fn duration_s(&self) -> f64 {
        // One more second for the room to quieten after the last click.
        self.click_time(self.rounds, 0) + 1.0
    }

    /// The track as interleaved samples.
    pub fn render(&self) -> Vec<f32> {
        let frames = (self.duration_s() * self.sample_rate as f64).ceil() as usize;
        let mut out = vec![0.0f32; frames * self.channels];
        for round in 0..self.rounds {
            for channel in 0..self.channels {
                add_click(
                    &mut out,
                    self.channels,
                    channel,
                    self.sample_rate,
                    self.click_time(round, channel),
                    1.0,
                );
            }
        }
        out
    }
}

/// The click waveform at `t` seconds after it starts: a Hann-windowed
/// linear chirp.
pub fn click_value(t: f64) -> f64 {
    if !(0.0..CLICK_SECONDS).contains(&t) {
        return 0.0;
    }
    let sweep = (CHIRP_END_HZ - CHIRP_START_HZ) / CLICK_SECONDS;
    let phase = 2.0 * std::f64::consts::PI * (CHIRP_START_HZ * t + 0.5 * sweep * t * t);
    let window = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * t / CLICK_SECONDS).cos();
    CLICK_AMPLITUDE * window * phase.sin()
}

/// Mix a click starting at `start_s` (any fraction of a sample) into one
/// channel of an interleaved buffer.
pub fn add_click(
    buf: &mut [f32],
    channels: usize,
    channel: usize,
    sample_rate: u32,
    start_s: f64,
    gain: f64,
) {
    let rate = sample_rate as f64;
    let first = (start_s * rate).floor().max(0.0) as usize;
    let last = ((start_s + CLICK_SECONDS) * rate).ceil() as usize;
    let frames = buf.len() / channels;
    for frame in first..=last.min(frames.saturating_sub(1)) {
        let v = click_value(frame as f64 / rate - start_s);
        buf[frame * channels + channel] += (gain * v) as f32;
    }
}

fn template(sample_rate: u32) -> Vec<f32> {
    let n = (CLICK_SECONDS * sample_rate as f64).ceil() as usize;
    (0..n)
        .map(|i| click_value(i as f64 / sample_rate as f64) as f32)
        .collect()
}

/// Find clicks in a mono recording. Returns their start times in seconds,
/// in order.
///
/// `min_separation_s` is the shortest time between two clicks; within it,
/// only the strongest match counts, so reflections are ignored.
/// A click must stand well clear of the noise (eight times the median
/// match) and reach `threshold` of the strongest match, so quiet speakers
/// are still found in a quiet room.
pub fn detect_clicks(
    recording: &[f32],
    sample_rate: u32,
    min_separation_s: f64,
    threshold: f32,
) -> Vec<f64> {
    let tpl = template(sample_rate);
    if recording.len() < tpl.len() {
        return Vec::new();
    }
    let len = tpl.len();
    let positions = recording.len() - len + 1;
    // Matched filter. Its magnitude is used, so a speaker wired with
    // reversed polarity is still found.
    let at = |i: usize| -> f32 {
        recording[i..i + len]
            .iter()
            .zip(&tpl)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs()
    };

    // The filter is only worth running where there is sound: screen
    // template-length blocks by energy first, which costs one pass.
    let energy: Vec<f32> = recording
        .chunks(len)
        .map(|b| b.iter().map(|x| x * x).sum())
        .collect();
    let quiet = median(&energy);
    let mut corr = vec![0.0f32; positions];
    for (b, &e) in energy.iter().enumerate() {
        if e > quiet * SCREEN_FACTOR {
            // A click overlapping this block starts within a block of it.
            let from = (b * len).saturating_sub(len);
            let to = ((b + 1) * len).min(positions);
            for (i, c) in corr.iter_mut().enumerate().take(to).skip(from) {
                *c = at(i);
            }
        }
    }
    let peak = corr.iter().cloned().fold(0.0f32, f32::max);
    if peak <= 0.0 {
        return Vec::new();
    }
    // The filter's noise floor, from a sample of positions everywhere.
    let sampled: Vec<f32> = (0..positions).step_by(NOISE_STRIDE).map(at).collect();
    let level = (median(&sampled) * NOISE_FACTOR).max(peak * threshold);
    let window = ((min_separation_s * sample_rate as f64) as usize).max(1);

    let mut onsets = Vec::new();
    let mut i = 0;
    while i < corr.len() {
        if corr[i] < level {
            i += 1;
            continue;
        }
        let end = (i + window).min(corr.len());
        let best = (i..end)
            .max_by(|&a, &b| corr[a].total_cmp(&corr[b]))
            .unwrap();
        onsets.push((best as f64 + refine(&corr, best)) / sample_rate as f64);
        i = best + window;
    }
    onsets
}

fn median(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    let mid = v.len() / 2;
    *v.select_nth_unstable_by(mid, f32::total_cmp).1
}

/// Sub-sample position of the peak at `i`, from the parabola through it and
/// its neighbours, in samples (−0.5…0.5).
fn refine(corr: &[f32], i: usize) -> f64 {
    if i == 0 || i + 1 >= corr.len() {
        return 0.0;
    }
    let (a, b, c) = (corr[i - 1] as f64, corr[i] as f64, corr[i + 1] as f64);
    let denom = a - 2.0 * b + c;
    if denom.abs() < f64::EPSILON {
        0.0
    } else {
        (0.5 * (a - c) / denom).clamp(-0.5, 0.5)
    }
}

/// How far one channel was from channel 0.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelOffset {
    pub channel: usize,
    /// Mean arrival time relative to channel 0, in ms: positive is late.
    pub offset_ms: f64,
    /// Standard deviation over the rounds, in ms.
    pub spread_ms: f64,
    /// Rounds in which this channel and channel 0 were both heard.
    pub rounds: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SyncReport {
    pub channels: Vec<ChannelOffset>,
    pub clicks_found: usize,
    pub clicks_expected: usize,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum MeasureError {
    #[error("no clicks found in the recording")]
    NoClicks,
}

/// Measure per-channel offsets from a mono recording of `track`.
///
/// The recording must start before the first click and be quiet enough
/// that the first click found is channel 0's.
pub fn analyze(
    recording: &[f32],
    sample_rate: u32,
    track: &ClickTrack,
) -> Result<SyncReport, MeasureError> {
    // Scale the grid to the recording's rate; the track's own rate does not
    // matter once it has been played.
    let onsets = detect_clicks(
        recording,
        sample_rate,
        track.spacing_s / 2.0,
        MIN_RELATIVE_LEVEL,
    );
    let Some(&first) = onsets.first() else {
        return Err(MeasureError::NoClicks);
    };

    let slots = track.slots_per_round();
    // offset[round][channel], relative to the slot's due time.
    let mut offsets = vec![vec![None; track.channels]; track.rounds];
    for &t in &onsets {
        let slot = ((t - first) / track.spacing_s).round();
        if slot < 0.0 {
            continue;
        }
        let slot = slot as usize;
        let (round, channel) = (slot / slots, slot % slots);
        if round >= track.rounds || channel >= track.channels {
            continue; // the empty slot, or noise after the track
        }
        offsets[round][channel] = Some(t - (first + slot as f64 * track.spacing_s));
    }

    let channels = (0..track.channels)
        .map(|channel| {
            let diffs: Vec<f64> = offsets
                .iter()
                .filter_map(|r| Some((r[channel]? - r[0]?) * 1000.0))
                .collect();
            let n = diffs.len();
            let mean = if n == 0 {
                0.0
            } else {
                diffs.iter().sum::<f64>() / n as f64
            };
            let spread = if n < 2 {
                0.0
            } else {
                (diffs.iter().map(|d| (d - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt()
            };
            ChannelOffset {
                channel,
                offset_ms: mean,
                spread_ms: spread,
                rounds: n,
            }
        })
        .collect();

    Ok(SyncReport {
        channels,
        clicks_found: onsets.len(),
        clicks_expected: track.rounds * track.channels,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_click_shape() {
        assert_eq!(click_value(-0.001), 0.0);
        assert_eq!(click_value(CLICK_SECONDS), 0.0);
        let peak = (0..1000)
            .map(|i| click_value(i as f64 * CLICK_SECONDS / 1000.0).abs())
            .fold(0.0, f64::max);
        assert!(peak > 0.4 && peak <= CLICK_AMPLITUDE);
    }

    #[test]
    fn test_track_layout() {
        let t = ClickTrack::new(48_000, 3);
        assert_eq!(t.click_time(0, 0), 1.0);
        assert_eq!(t.click_time(0, 2), 2.0);
        assert_eq!(t.click_time(1, 0), 3.0); // after the empty slot
        let samples = t.render();
        assert_eq!(samples.len() % 3, 0);
        assert!((samples.len() / 3) as f64 >= t.duration_s() * 48_000.0);
    }
}
