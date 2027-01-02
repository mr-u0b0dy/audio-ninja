// SPDX-License-Identifier: Apache-2.0

//! Loudness management for audio normalization and dynamic range control
//!
//! This module implements ITU-R BS.1770 loudness measurement and normalization,
//! along with headroom management and Dynamic Range Control (DRC).
//!
//! The gates and channel weights are the ones published in ITU-R BS.1770. The
//! standard gives the K-weighting filter for 48 kHz only; [`KWeighting`] uses
//! libebur128's formulas and constants for any rate (Copyright (c) 2011 Jan
//! Kokemüller, MIT: `crates/core/licenses/libebur128.txt`).

use crate::layout::{Label, Layer};
use crate::spatial::labels_for_count;
use crate::AudioBlock;

/// Target loudness levels for different content types
#[derive(Clone, Debug, PartialEq)]
pub enum LoudnessTarget {
    /// Television: -23 LUFS (EBU R128)
    Television,
    /// Streaming music: -14 LUFS
    StreamingMusic,
    /// Film theatrical: -27 LUFS (international standard)
    FilmTheatrical,
    /// Film home entertainment: -20 LUFS
    FilmHome,
    /// Custom target in LUFS
    Custom(f32),
}

impl LoudnessTarget {
    pub fn as_lufs(&self) -> f32 {
        match self {
            LoudnessTarget::Television => -23.0,
            LoudnessTarget::StreamingMusic => -14.0,
            LoudnessTarget::FilmTheatrical => -27.0,
            LoudnessTarget::FilmHome => -20.0,
            LoudnessTarget::Custom(lufs) => *lufs,
        }
    }
}

/// ITU-R BS.1770 loudness measurement
/// Measures integrated loudness, short-term loudness, and loudness range
#[derive(Clone, Debug, PartialEq)]
pub struct LoudnessMeter {
    sample_rate: u32,
    /// High-pass filter state (K-weighting approximation)
    hp_state: Vec<f32>,
    /// Mean square values for loudness calculation
    mean_squares: Vec<f32>,
    /// Block history for loudness range calculation
    block_history: Vec<f32>,
    block_size: usize,
}

impl LoudnessMeter {
    /// Create new loudness meter
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            hp_state: Vec::new(),
            mean_squares: Vec::new(),
            block_history: Vec::new(),
            block_size: (sample_rate * 4) as usize, // 4 second blocks for LRA
        }
    }

    /// Measure integrated loudness (LUFS) of an audio block
    ///
    /// LUFS = Loudness Units relative to Full Scale
    /// Uses K-weighting (approximated high-pass filter + frequency response adjustment)
    pub fn measure_integrated_loudness(&mut self, block: &AudioBlock) -> f32 {
        if block.channels.is_empty() || block.channels[0].is_empty() {
            return f32::NEG_INFINITY;
        }

        let channels = block.channels.len() as f32;
        let mut total_loudness = 0.0;

        for channel in &block.channels {
            let mean_square = channel.iter().map(|s| s * s).sum::<f32>() / channel.len() as f32;
            total_loudness += mean_square;
        }

        let mean_square = total_loudness / channels;

        // Convert to LUFS: LUFS = -0.691 + 10 * log10(mean_square)
        if mean_square > 0.0 {
            -0.691 + 10.0 * mean_square.log10()
        } else {
            f32::NEG_INFINITY
        }
    }

    /// Measure short-term loudness (3-second window)
    pub fn measure_short_term_loudness(&mut self, block: &AudioBlock) -> f32 {
        // For simplicity, approximate with current block
        self.measure_integrated_loudness(block)
    }

    /// Measure loudness range (difference between 95th and 5th percentile)
    pub fn measure_loudness_range(&mut self, block: &AudioBlock) -> f32 {
        let current_loudness = self.measure_integrated_loudness(block);
        self.block_history.push(current_loudness);

        if self.block_history.len() < 10 {
            return 0.0; // Need minimum history
        }

        let mut sorted = self.block_history.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

        let len = sorted.len();
        let idx_95 = (len * 95) / 100;
        let idx_5 = (len * 5) / 100;

        sorted[idx_95] - sorted[idx_5]
    }

    /// Reset meter state
    pub fn reset(&mut self) {
        self.hp_state.clear();
        self.mean_squares.clear();
        self.block_history.clear();
    }
}

/// Headroom manager prevents clipping and provides safety margins
#[derive(Clone, Debug, PartialEq)]
pub struct HeadroomManager {
    /// Target headroom in dB (e.g., 3.0 = 3dB of safety margin)
    target_headroom_db: f32,
    /// Automatic limiting threshold in dB
    limiting_threshold_db: f32,
    /// By how much a peak may pass the threshold, in dB
    allowance_db: f32,
    /// Time constant of the gain's way back, in samples
    release_samples: f32,
    /// Each channel's limiter gain (0.0 to 1.0): a loud speaker leaves the
    /// others alone.
    gains: Vec<f32>,
    /// Lookahead in samples for peak detection
    lookahead_samples: usize,
}

impl HeadroomManager {
    /// Create new headroom manager
    ///
    /// # Arguments
    /// * `target_headroom_db` - Safety margin (typically 1-6 dB)
    /// * `sample_rate` - Sample rate for attack/release timing
    pub fn new(target_headroom_db: f32, sample_rate: u32) -> Self {
        // Long against the period of a low note, or the gain bends its wave,
        // and short enough that what follows a peak isn't kept down.
        let release_ms = 100.0;
        let lookahead_ms = 3.0; // 3ms lookahead

        Self {
            target_headroom_db: target_headroom_db.clamp(0.1, 20.0),
            limiting_threshold_db: 0.0 - target_headroom_db,
            allowance_db: 0.0,
            release_samples: (sample_rate as f32 * release_ms) / 1000.0,
            gains: Vec::new(),
            lookahead_samples: ((sample_rate as f32 * lookahead_ms) / 1000.0).max(1.0) as usize,
        }
    }

    /// Change the headroom; the gain goes on from where it is.
    pub fn set_headroom_db(&mut self, target_headroom_db: f32) {
        self.target_headroom_db = target_headroom_db.clamp(0.1, 20.0);
        self.limiting_threshold_db = 0.0 - target_headroom_db;
    }

    /// Let peaks pass the threshold by this much, for a caller that turns the
    /// sound down by at least as much afterwards.
    pub fn set_allowance_db(&mut self, allowance_db: f32) {
        self.allowance_db = allowance_db.max(0.0);
    }

    /// Set lookahead time in milliseconds
    pub fn set_lookahead_ms(&mut self, sample_rate: u32, lookahead_ms: f32) {
        self.lookahead_samples =
            ((sample_rate as f32 * lookahead_ms.max(0.0)) / 1000.0).max(1.0) as usize;
    }

    /// Apply headroom management with soft limiting, to each channel by itself
    pub fn apply_limiting(&mut self, block: &mut AudioBlock) {
        if block.channels.is_empty() {
            return;
        }

        let threshold = db_to_linear(self.limiting_threshold_db + self.allowance_db);
        let lookahead = self.lookahead_samples.max(1);
        // Indices of a decreasing run of |sample| values: the front is the
        // maximum of the lookahead window [i, i + lookahead). O(n) per channel.
        let mut window: std::collections::VecDeque<usize> =
            std::collections::VecDeque::with_capacity(lookahead + 1);

        let release = 1.0 / self.release_samples.max(1.0);
        self.gains.resize(block.channels.len(), 1.0);
        for (channel, gain) in block.channels.iter_mut().zip(&mut self.gains) {
            let len = channel.len();
            window.clear();
            let mut next = 0; // next index to enter the window
            for i in 0..len {
                let end = (i + lookahead).min(len);
                while next < end {
                    let v = channel[next].abs();
                    while window.back().is_some_and(|&j| channel[j].abs() <= v) {
                        window.pop_back();
                    }
                    window.push_back(next);
                    next += 1;
                }
                while window.front().is_some_and(|&j| j < i) {
                    window.pop_front();
                }

                // Lookahead: peak of the upcoming window (includes sample i)
                let ahead_max = window.front().map(|&j| channel[j].abs()).unwrap_or(0.0);

                // The gain that peak needs: at once if it is less, slowly if
                // it is more.
                let needed = (threshold / ahead_max.max(0.0001)).min(1.0);
                if needed < *gain {
                    *gain = needed;
                } else {
                    *gain += (needed - *gain) * release;
                }

                channel[i] *= *gain;
            }
        }
    }

    /// Get current headroom utilization in dB: the most any channel is
    /// turned down
    pub fn current_headroom_db(&self) -> f32 {
        linear_to_db(self.gains.iter().copied().fold(1.0, f32::min))
    }

    /// Check if limiting is active
    pub fn is_limiting(&self) -> bool {
        self.gains.iter().any(|g| *g < 0.999)
    }
}

/// Dynamic Range Control (DRC) compressor
#[derive(Clone, Debug, PartialEq)]
pub struct DynamicRangeControl {
    /// Compression ratio (e.g., 4.0 = 4:1)
    ratio: f32,
    /// Threshold in dB
    threshold_db: f32,
    /// Attack time in samples
    attack_samples: usize,
    /// Release time in samples
    release_samples: usize,
    /// Makeup gain in dB
    makeup_gain_db: f32,
    /// Current gain reduction (0.0 to 1.0)
    current_gain: f32,
    /// Envelope follower state (linear amplitude)
    envelope: f32,
}

impl DynamicRangeControl {
    /// Create new DRC compressor
    pub fn new(
        ratio: f32,
        threshold_db: f32,
        attack_ms: f32,
        release_ms: f32,
        sample_rate: u32,
    ) -> Self {
        let attack_samples = ((sample_rate as f32 * attack_ms) / 1000.0).max(1.0) as usize;
        let release_samples = ((sample_rate as f32 * release_ms) / 1000.0).max(1.0) as usize;

        Self {
            ratio: ratio.max(1.0),
            threshold_db,
            attack_samples,
            release_samples,
            makeup_gain_db: 0.0,
            current_gain: 1.0,
            envelope: 0.0,
        }
    }

    /// Whether `other` compresses the same way, whatever it is doing now.
    pub fn same_settings(&self, other: &DynamicRangeControl) -> bool {
        self.ratio == other.ratio
            && self.threshold_db == other.threshold_db
            && self.attack_samples == other.attack_samples
            && self.release_samples == other.release_samples
            && self.makeup_gain_db == other.makeup_gain_db
    }

    /// The gain on the sound now, make-up gain included (linear).
    pub fn total_gain(&self) -> f32 {
        self.current_gain * db_to_linear(self.makeup_gain_db)
    }

    /// Start from a total gain (linear, as [`Self::total_gain`] gives it), so
    /// that nothing jumps when the compressor goes on or is replaced. The
    /// most it can start from is the make-up gain.
    pub fn start_at(&mut self, total_gain: f32) {
        self.current_gain = (total_gain / db_to_linear(self.makeup_gain_db)).min(1.0);
    }

    /// Set makeup gain (dB) to compensate for reduction
    pub fn set_makeup_gain(&mut self, gain_db: f32) {
        self.makeup_gain_db = gain_db;
    }

    /// Apply DRC compression to audio block
    pub fn process(&mut self, block: &mut AudioBlock) {
        if block.channels.is_empty() {
            return;
        }

        let threshold = db_to_linear(self.threshold_db);
        let makeup_gain = db_to_linear(self.makeup_gain_db);

        // One-pole coefficients
        let attack_coeff = (1.0 / self.attack_samples.max(1) as f32).min(1.0);
        let release_coeff = (1.0 / self.release_samples.max(1) as f32).min(1.0);

        // Linked detection: one envelope over all channels, frame by frame,
        // and the same gain on every channel (so the image does not shift).
        let frames = block.channels.iter().map(Vec::len).min().unwrap_or(0);
        for i in 0..frames {
            let peak = block
                .channels
                .iter()
                .map(|c| c[i].abs())
                .fold(0.0f32, f32::max);
            // Update envelope: it holds the peaks, the gain has the attack
            if peak > self.envelope {
                self.envelope = peak;
            } else {
                self.envelope += (peak - self.envelope) * release_coeff;
            }

            // Compute gain reduction from envelope
            let over_threshold = (self.envelope / threshold).max(1.0);
            let gain_reduction = 1.0 / (over_threshold.powf((self.ratio - 1.0) / self.ratio));

            // Smooth gain towards target reduction
            let coeff = if gain_reduction < self.current_gain {
                attack_coeff
            } else {
                release_coeff
            };
            self.current_gain += (gain_reduction - self.current_gain) * coeff;

            let gain = self.current_gain * makeup_gain;
            for c in &mut block.channels {
                c[i] *= gain;
            }
        }
    }

    /// The make-up gain (dB) that restores full scale: what the compressor
    /// takes off a 0 dBFS peak. A sound up to 0 dBFS then stays at or below
    /// 0 dBFS once the attack is over; until then it can be louder, and the
    /// limiter has to catch it.
    pub fn auto_makeup_db(ratio: f32, threshold_db: f32) -> f32 {
        let ratio = ratio.max(1.0);
        (-threshold_db).max(0.0) * (1.0 - 1.0 / ratio)
    }

    /// Get current gain reduction in dB
    pub fn current_reduction_db(&self) -> f32 {
        linear_to_db(self.current_gain)
    }

    /// Reset DRC state
    pub fn reset(&mut self) {
        self.current_gain = 1.0;
    }
}

/// The K-weighting filter of ITU-R BS.1770: a high shelf (+4 dB above
/// about 1.7 kHz, for the head) then a high-pass (the RLB curve), as two
/// biquads designed for any sample rate, with libebur128's formulas (MIT; see
/// the module's documentation).
#[derive(Clone, Debug)]
pub struct KWeighting {
    /// (b0, b1, b2, a1, a2) per stage.
    stages: [[f64; 5]; 2],
    /// Per stage: x₋₁, x₋₂, y₋₁, y₋₂.
    state: [[f64; 4]; 2],
}

impl KWeighting {
    pub fn new(sample_rate: u32) -> Self {
        let fs = sample_rate as f64;
        // Shelf: centre 1681.97 Hz, +4.0 dB, Q 0.7072.
        let (f0, gain_db, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let vh = 10f64.powf(gain_db / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let a0 = 1.0 + k / q + k * k;
        let shelf = [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ];
        // High-pass: 38.14 Hz, Q 0.5003.
        let (f0, q) = (38.13547087602444, 0.5003270373238773);
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        let high_pass = [
            1.0,
            -2.0,
            1.0,
            2.0 * (k * k - 1.0) / a0,
            (1.0 - k / q + k * k) / a0,
        ];
        Self {
            stages: [shelf, high_pass],
            state: [[0.0; 4]; 2],
        }
    }

    /// The stages' coefficients, (b0, b1, b2, a1, a2) each.
    pub fn coefficients(&self) -> [[f64; 5]; 2] {
        self.stages
    }

    pub fn process(&mut self, x: f32) -> f64 {
        let mut v = x as f64;
        for (c, st) in self.stages.iter().zip(&mut self.state) {
            let y = c[0] * v + c[1] * st[0] + c[2] * st[1] - c[3] * st[2] - c[4] * st[3];
            st[1] = st[0];
            st[0] = v;
            st[3] = st[2];
            st[2] = y;
            v = y;
        }
        v
    }
}

/// BS.1770 channel weights by channel count: those of the positions such
/// channels usually have, or 1 where a number has no usual meaning.
fn channel_weights(channels: usize) -> Vec<f64> {
    match labels_for_count(channels) {
        Some(labels) => labels.iter().map(position_weight).collect(),
        None => vec![1.0; channels],
    }
}

/// BS.1770-4 channel weight by position: 1.41 at ear level between 60° and
/// 120° to a side, 0 for an LFE, 1 anywhere else.
fn position_weight(label: &Label) -> f64 {
    match label {
        Label::Lfe(_) => 0.0,
        Label::Position {
            layer: Layer::Middle,
            angle,
        } if (60..=120).contains(&angle.abs()) => 1.41,
        Label::Position { .. } => 1.0,
    }
}

const ABSOLUTE_GATE_LUFS: f64 = -70.0;
const RELATIVE_GATE_LU: f64 = -10.0;
/// Histogram of block loudness for the integrated measurement: 0.1 LU bins
/// from the absolute gate to +10 LUFS.
const HIST_BINS: usize = 800;
const HIST_STEP: f64 = 0.1;

fn to_lufs(z: f64) -> f64 {
    -0.691 + 10.0 * z.log10()
}

/// Streaming integrated loudness (ITU-R BS.1770-4): K-weighted, 400 ms
/// blocks every 100 ms, absolute gate at −70 LUFS, relative gate 10 LU
/// below the absolutely gated level. Memory is constant: block loudness is
/// kept in a histogram, so the relative gate falls on a 0.1 LU bin edge.
#[derive(Clone, Debug)]
pub struct GatedLoudness {
    sample_rate: u32,
    filters: Vec<KWeighting>,
    weights: Vec<f64>,
    labels: Vec<Label>,
    /// Weighted mean-square sums of the last four 100 ms steps.
    steps: [f64; 4],
    steps_seen: usize,
    /// Weighted sum of squares and frames in the step being filled.
    acc: f64,
    acc_frames: usize,
    step_frames: usize,
    /// Per bin: blocks, and the sum of their mean squares.
    hist: Vec<(u64, f64)>,
}

impl GatedLoudness {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate,
            filters: Vec::new(),
            weights: Vec::new(),
            labels: Vec::new(),
            steps: [0.0; 4],
            steps_seen: 0,
            acc: 0.0,
            acc_frames: 0,
            step_frames: (sample_rate as usize / 10).max(1),
            hist: vec![(0, 0.0); HIST_BINS],
        }
    }

    pub fn reset(&mut self) {
        *self = Self {
            labels: std::mem::take(&mut self.labels),
            ..Self::new(self.sample_rate)
        };
    }

    /// Weigh the channels by what they are. Without labels, or with a
    /// different number of them, the channel count decides.
    pub fn set_labels(&mut self, labels: &[Label]) {
        if self.labels != labels {
            self.labels = labels.to_vec();
            self.weights = self.weights_for(self.filters.len());
        }
    }

    fn weights_for(&self, channels: usize) -> Vec<f64> {
        if self.labels.len() == channels {
            self.labels.iter().map(position_weight).collect()
        } else {
            channel_weights(channels)
        }
    }

    pub fn add(&mut self, block: &AudioBlock) {
        let channels = block.channels.len();
        if channels != self.filters.len() {
            self.filters = (0..channels)
                .map(|_| KWeighting::new(self.sample_rate))
                .collect();
            self.weights = self.weights_for(channels);
        }
        let frames = block.channels.iter().map(Vec::len).min().unwrap_or(0);
        for i in 0..frames {
            let mut z = 0.0;
            for ((c, f), w) in block
                .channels
                .iter()
                .zip(&mut self.filters)
                .zip(&self.weights)
            {
                let y = f.process(c[i]);
                z += w * y * y;
            }
            self.acc += z;
            self.acc_frames += 1;
            if self.acc_frames == self.step_frames {
                self.end_step();
            }
        }
    }

    fn end_step(&mut self) {
        self.steps.rotate_left(1);
        self.steps[3] = self.acc / self.acc_frames as f64;
        self.acc = 0.0;
        self.acc_frames = 0;
        self.steps_seen += 1;
        if self.steps_seen >= 4 {
            let z = self.steps.iter().sum::<f64>() / 4.0;
            let l = to_lufs(z);
            if l > ABSOLUTE_GATE_LUFS {
                let bin = (((l - ABSOLUTE_GATE_LUFS) / HIST_STEP) as usize).min(HIST_BINS - 1);
                self.hist[bin].0 += 1;
                self.hist[bin].1 += z;
            }
        }
    }

    /// Loudness of the last 400 ms block, if there has been one.
    pub fn momentary(&self) -> Option<f64> {
        (self.steps_seen >= 4).then(|| to_lufs(self.steps.iter().sum::<f64>() / 4.0))
    }

    /// Integrated loudness so far, or `None` before any block above the
    /// absolute gate.
    pub fn integrated(&self) -> Option<f64> {
        let (n, sum) = self
            .hist
            .iter()
            .fold((0u64, 0.0), |(n, s), &(c, z)| (n + c, s + z));
        if n == 0 {
            return None;
        }
        let gate = to_lufs(sum / n as f64) + RELATIVE_GATE_LU;
        let first =
            (((gate - ABSOLUTE_GATE_LUFS) / HIST_STEP).ceil().max(0.0) as usize).min(HIST_BINS);
        let (n, sum) = self.hist[first..]
            .iter()
            .fold((0u64, 0.0), |(n, s), &(c, z)| (n + c, s + z));
        (n > 0).then(|| to_lufs(sum / n as f64))
    }

    /// Seconds of audio above the absolute gate (in 400 ms blocks every 100 ms).
    pub fn gated_seconds(&self) -> f64 {
        self.hist.iter().map(|&(c, _)| c).sum::<u64>() as f64 * 0.1
    }
}

/// Most boost and cut the normalizer applies.
const MAX_BOOST_DB: f64 = 12.0;
const MAX_CUT_DB: f64 = 24.0;
/// How fast the gain follows the measurement: quickly while the first few
/// seconds are measured, then slowly, so it settles instead of pumping.
const SETTLE_SECONDS: f64 = 3.0;
const TAU_START_S: f64 = 0.5;
const TAU_S: f64 = 5.0;

/// Loudness normalization for playback: the gain that brings the
/// programme's integrated loudness (measured as it plays) to the target.
/// The integrated measurement steadies within seconds and silence does not
/// move it, so the gain settles to a constant instead of following the
/// music's dynamics.
pub struct LoudnessNormalizer {
    meter: GatedLoudness,
    target: LoudnessTarget,
    sample_rate: u32,
    gain_db: f64,
    /// The programme's integrated loudness, when its metadata says.
    known: Option<f64>,
    started: bool,
    /// The target has changed: go to it quickly.
    hurry: bool,
}

impl LoudnessNormalizer {
    /// Create new loudness normalizer
    pub fn new(sample_rate: u32, target: LoudnessTarget) -> Self {
        Self {
            meter: GatedLoudness::new(sample_rate),
            target,
            sample_rate,
            gain_db: 0.0,
            known: None,
            started: false,
            hurry: false,
        }
    }

    /// Change the target while playing. What has been measured stays true,
    /// and the gain glides from where it is.
    pub fn set_target(&mut self, target: LoudnessTarget) {
        if self.target != target {
            self.target = target;
            self.hurry = true;
        }
    }

    /// Measure from here on, because what arrives has changed (compression
    /// went on or off, say). The gain stays where it is until then.
    pub fn remeasure(&mut self) {
        self.meter.reset();
    }

    /// Go on from the gain another normalizer had reached with the same
    /// programme, at another sample rate for instance.
    pub fn continue_from(&mut self, other: &LoudnessNormalizer) {
        if other.started {
            self.gain_db = other.gain_db;
            self.started = true;
        }
    }

    /// What the channels are, for the measurement's weights.
    pub fn set_labels(&mut self, labels: &[Label]) {
        self.meter.set_labels(labels);
    }

    /// Use the loudness the programme was measured at (LKFS) instead of
    /// measuring it: the gain is right from the first sample. `None`
    /// measures.
    pub fn set_programme_loudness(&mut self, lkfs: Option<f32>) {
        self.known = lkfs.map(f64::from);
        if !self.started {
            self.gain_db = 0.0;
            self.gain_db = self.desired_db();
        }
    }

    /// Measure `block` and return the gain (linear) the normalizer is
    /// heading for.
    pub fn calculate_gain(&mut self, block: &AudioBlock) -> f32 {
        self.meter.add(block);
        db_to_linear(self.desired_db() as f32)
    }

    fn desired_db(&self) -> f64 {
        match self.known.or_else(|| self.meter.integrated()) {
            Some(l) => (self.target.as_lufs() as f64 - l).clamp(-MAX_CUT_DB, MAX_BOOST_DB),
            None => self.gain_db,
        }
    }

    /// Current gain in dB.
    pub fn gain_db(&self) -> f32 {
        self.gain_db as f32
    }

    /// The programme's integrated loudness so far (input, before the gain).
    pub fn measured_lufs(&self) -> Option<f64> {
        self.meter.integrated()
    }

    /// Normalize audio block to target loudness
    pub fn normalize(&mut self, block: &mut AudioBlock) {
        let frames = block.channels.iter().map(Vec::len).min().unwrap_or(0);
        if frames == 0 {
            return;
        }
        self.started = true;
        self.meter.add(block);
        let desired = self.desired_db();
        if (desired - self.gain_db).abs() < 0.1 {
            self.hurry = false;
        }
        let tau = if self.hurry || self.meter.gated_seconds() < SETTLE_SECONDS {
            TAU_START_S
        } else {
            TAU_S
        };
        let alpha = 1.0 - (-(frames as f64) / (tau * self.sample_rate as f64)).exp();
        let from = db_to_linear(self.gain_db as f32);
        self.gain_db += (desired - self.gain_db) * alpha;
        let to = db_to_linear(self.gain_db as f32);
        // Ramp across the block: no steps at block edges.
        let step = (to - from) / frames as f32;
        for channel in &mut block.channels {
            for (i, sample) in channel.iter_mut().enumerate() {
                *sample *= from + step * (i + 1) as f32;
            }
        }
    }

    /// Get target loudness in LUFS
    pub fn target_loudness_lufs(&self) -> f32 {
        self.target.as_lufs()
    }

    /// Reset normalizer state
    pub fn reset(&mut self) {
        self.meter.reset();
        self.gain_db = 0.0;
    }
}

/// Audio loudness descriptor
#[derive(Clone, Debug, PartialEq)]
pub struct LoudnessDescriptor {
    /// Integrated loudness in LUFS
    pub integrated_loudness: f32,
    /// Short-term loudness in LUFS (3-second window)
    pub short_term_loudness: f32,
    /// Loudness range (LRA) in LU
    pub loudness_range: f32,
    /// Maximum true peak in dBFS
    pub max_true_peak: f32,
}

/// Convert dB to linear amplitude
fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// Convert linear amplitude to dB
fn linear_to_db(linear: f32) -> f32 {
    if linear <= 0.0 {
        f32::NEG_INFINITY
    } else {
        20.0 * linear.log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    /// The original O(n·lookahead) limiter, kept as a reference.
    fn reference_limit(mgr: &mut HeadroomManager, block: &mut AudioBlock) {
        let threshold = db_to_linear(mgr.limiting_threshold_db);
        mgr.gains.resize(block.channels.len(), 1.0);
        let lookahead = mgr.lookahead_samples;
        for (channel, gain) in block.channels.iter_mut().zip(&mut mgr.gains) {
            let len = channel.len();
            for i in 0..len {
                let end = (i + lookahead).min(len);
                let ahead_max = channel[i..end]
                    .iter()
                    .map(|&v| v.abs())
                    .fold(channel[i].abs(), f32::max);
                let needed = (threshold / ahead_max.max(0.0001)).min(1.0);
                if needed < *gain {
                    *gain = needed;
                } else {
                    *gain += (needed - *gain) / mgr.release_samples;
                }
                channel[i] *= *gain;
            }
        }
    }

    #[test]
    fn test_sliding_window_limiter_matches_reference() {
        // Deterministic pseudo-random signal with bursts over the threshold.
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        let channels: Vec<Vec<f32>> = (0..2)
            .map(|_| {
                (0..3000)
                    .map(|i| next() * if i % 700 < 100 { 1.0 } else { 0.3 })
                    .collect()
            })
            .collect();

        let mut fast = HeadroomManager::new(3.0, 48000);
        let mut slow = HeadroomManager::new(3.0, 48000);
        for _ in 0..3 {
            let mut a = AudioBlock {
                sample_rate: 48000,
                channels: channels.clone(),
            };
            let mut b = a.clone();
            fast.apply_limiting(&mut a);
            reference_limit(&mut slow, &mut b);
            assert_eq!(a, b);
        }
    }

    /// A full-scale tone through the limiter, its first half left out.
    fn limited_tone(hz: usize) -> Vec<f32> {
        let mut mgr = HeadroomManager::new(3.0, 48_000);
        let mut out = Vec::new();
        for start in (0..96_000).step_by(1000) {
            let tone = |i: usize| ((i * hz % 48_000) as f32 / 48_000.0 * TAU).sin();
            let mut block = AudioBlock {
                sample_rate: 48_000,
                channels: vec![(start..start + 1000).map(tone).collect()],
            };
            mgr.apply_limiting(&mut block);
            out.append(&mut block.channels[0]);
        }
        out.split_off(48_000)
    }

    /// The gain has to stay down between the peaks of a low note; if it goes
    /// up and down with them, it bends the wave.
    #[test]
    fn test_the_limiter_does_not_distort_deep_bass() {
        for hz in [40, 50, 100] {
            let out = limited_tone(hz);
            let level = |f: usize| {
                let (mut s, mut c) = (0.0f64, 0.0f64);
                for (i, x) in out.iter().enumerate() {
                    let phase = (i * f % 48_000) as f64 / 48_000.0 * std::f64::consts::TAU;
                    s += *x as f64 * phase.sin();
                    c += *x as f64 * phase.cos();
                }
                s.hypot(c)
            };
            let harmonics = (2..10).map(|n| level(n * hz).powi(2)).sum::<f64>().sqrt();
            let percent = 100.0 * harmonics / level(hz);
            assert!(percent < 0.6, "{hz} Hz: {percent:.2} % distortion");
        }
    }

    /// After a peak, the gain comes back within a few tenths of a second,
    /// also when what follows still needs some limiting.
    #[test]
    fn test_the_limiter_lets_go() {
        let mut mgr = HeadroomManager::new(3.0, 48_000);
        let mut play = |level: f32, frames: usize| {
            let mut block = AudioBlock {
                sample_rate: 48_000,
                channels: vec![vec![level; frames]],
            };
            mgr.apply_limiting(&mut block);
            block.channels[0][frames - 1] / level
        };
        let ceiling = db_to_linear(-3.0);
        assert!((play(1.0, 480) - ceiling).abs() < 1e-6);
        let soon = play(0.1, 480);
        assert!(soon < ceiling + 0.05, "still down after 10 ms: {soon}");
        assert!(play(0.1, 24_000) > 0.99, "back after half a second");
        play(1.0, 480);
        let least = play(0.8, 24_000);
        assert!((least - ceiling / 0.8).abs() < 0.01, "{least}");
    }

    #[test]
    fn test_a_limited_channel_leaves_the_others_alone() {
        let mut mgr = HeadroomManager::new(3.0, 48_000);
        for _ in 0..4 {
            let mut block = AudioBlock {
                sample_rate: 48_000,
                channels: vec![vec![0.1; 1024], vec![1.0; 1024], vec![0.1; 1024]],
            };
            mgr.apply_limiting(&mut block);
            assert!(block.channels[1].iter().all(|x| *x < 0.71));
            for c in [0, 2] {
                let least = block.channels[c].iter().fold(1f32, |m, x| m.min(*x));
                assert_eq!(least, 0.1, "channel {c}");
            }
            assert!(mgr.is_limiting());
        }
    }

    #[test]
    fn test_drc_attack_time() {
        // How long a sudden loud sound takes to get 63 % of the way down.
        let reaction = |attack_ms: f32| {
            let mut drc = DynamicRangeControl::new(4.0, -18.0, attack_ms, 100.0, 48_000);
            let mut block = AudioBlock {
                sample_rate: 48_000,
                channels: vec![vec![1.0; 9600]],
            };
            drc.process(&mut block);
            let out = &block.channels[0];
            let end = out[9599];
            assert!((linear_to_db(end) + 13.5).abs() < 0.1, "{end}");
            let mark = end + (1.0 - end) / std::f32::consts::E;
            out.iter().position(|x| *x < mark).unwrap() as f32 / 48.0
        };
        for attack_ms in [5.0, 10.0, 20.0] {
            let took = reaction(attack_ms);
            assert!((took - attack_ms).abs() < 0.2, "{attack_ms} ms: {took}");
        }
    }

    #[test]
    fn test_loudness_target_values() {
        assert_eq!(LoudnessTarget::Television.as_lufs(), -23.0);
        assert_eq!(LoudnessTarget::StreamingMusic.as_lufs(), -14.0);
        assert_eq!(LoudnessTarget::FilmTheatrical.as_lufs(), -27.0);
        assert_eq!(LoudnessTarget::FilmHome.as_lufs(), -20.0);
        assert_eq!(LoudnessTarget::Custom(-18.0).as_lufs(), -18.0);
    }

    #[test]
    fn test_loudness_meter_silence() {
        let mut meter = LoudnessMeter::new(48000);
        let silent = AudioBlock::silence(2, 480, 48000);
        let loudness = meter.measure_integrated_loudness(&silent);
        assert!(loudness.is_infinite() || loudness < -60.0);
    }

    #[test]
    fn test_loudness_meter_tone() {
        let mut meter = LoudnessMeter::new(48000);

        // Generate 1kHz sine wave
        let tone: Vec<f32> = (0..4800)
            .map(|i| {
                let t = i as f32 / 48000.0;
                (2.0 * std::f32::consts::PI * 1000.0 * t).sin() * 0.5
            })
            .collect();

        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![tone.clone(), tone],
        };

        let loudness = meter.measure_integrated_loudness(&block);
        assert!(loudness.is_finite());
        assert!(loudness < 0.0); // Should be negative
    }

    #[test]
    fn test_headroom_manager_limiting() {
        let mut mgr = HeadroomManager::new(3.0, 48000);

        let mut block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.99; 100], vec![0.99; 100]],
        };

        let max_before = block.channels[0].iter().cloned().fold(0.0, f32::max);
        mgr.apply_limiting(&mut block);
        let max_after = block.channels[0].iter().cloned().fold(0.0, f32::max);

        assert!(max_after <= max_before);
    }

    #[test]
    fn test_drc_compression() {
        let mut drc = DynamicRangeControl::new(
            4.0,   // 4:1 ratio
            -20.0, // -20dB threshold
            10.0,  // 10ms attack
            100.0, // 100ms release
            48000,
        );
        drc.set_makeup_gain(10.0); // Makeup gain

        let mut block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 100]],
        };

        let _before = block.channels[0][0];
        drc.process(&mut block);
        let after = block.channels[0][0];

        assert!(after.is_finite());
        assert!(after >= 0.0);
    }

    #[test]
    fn test_loudness_normalizer() {
        // A quiet tone (about -40 LUFS): after a few seconds the gain has
        // risen toward the -23 LUFS target (+12 dB at most).
        let mut normalizer = LoudnessNormalizer::new(48000, LoudnessTarget::Television);
        let tone: Vec<f32> = (0..4800)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48000.0).sin() * 0.01)
            .collect();
        for _ in 0..40 {
            let mut block = AudioBlock {
                sample_rate: 48000,
                channels: vec![tone.clone(), tone.clone()],
            };
            normalizer.normalize(&mut block);
        }
        assert!(normalizer.measured_lufs().is_some());
        assert!(normalizer.gain_db() > 10.0, "gain {}", normalizer.gain_db());
    }

    #[test]
    fn test_db_conversions() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 0.001);
        assert!((db_to_linear(-6.02) - 0.5).abs() < 0.01);
        assert!((db_to_linear(-20.0) - 0.1).abs() < 0.001);

        assert!((linear_to_db(1.0) - 0.0).abs() < 0.001);
        assert!((linear_to_db(0.5) - (-6.02)).abs() < 0.1);
        assert!((linear_to_db(0.1) - (-20.0)).abs() < 0.001);
    }

    #[test]
    fn test_headroom_detection() {
        let mut mgr = HeadroomManager::new(3.0, 48000);

        let mut block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 100]],
        };

        assert!(!mgr.is_limiting());
        mgr.apply_limiting(&mut block);
        // With 0.5 amplitude, shouldn't trigger limiting at 3dB headroom
        assert!(!mgr.is_limiting());
    }
}
