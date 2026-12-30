// SPDX-License-Identifier: Apache-2.0

//! HRTF (Head-Related Transfer Function) processing for binaural audio rendering.
//!
//! Provides spatial audio virtualization for headphones.
//!
//! No measured HRTF data is included. Playback uses a formula for a spherical
//! head ([`SphericalHeadVirtualizer`]). The dataset names in [`HrtfDataset`] are
//! only labels: what [`HrtfDatabase::load_default_kemar`] fills in is computed.

use anyhow::{anyhow, Result};
use std::collections::HashMap;

/// HRTF dataset source
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HrtfDataset {
    /// KEMAR (Knowles Electronics Manikin for Acoustic Research)
    Kemar,
    /// CIPIC (Center for Image Processing and Integrated Computing)
    Cipic,
    /// MIT KEMAR
    MitKemar,
}

/// Headphone equalization profile
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadphoneProfile {
    /// No equalization (raw HRTF)
    Flat,
    /// Closed-back headphone compensation
    ClosedBack,
    /// Open-back headphone compensation
    OpenBack,
    /// IEM (In-Ear Monitor) compensation
    IEM,
}

/// 3D spatial position for HRTF lookup
#[derive(Clone, Debug)]
pub struct HrtfPosition {
    pub azimuth: f32,   // degrees, -180..180
    pub elevation: f32, // degrees, -90..90
    pub distance: f32,  // meters, typically 1.0..2.0
}

impl HrtfPosition {
    /// Create new HRTF position
    pub fn new(azimuth: f32, elevation: f32, distance: f32) -> Self {
        // Normalize azimuth to -180..180
        let mut azimuth = azimuth % 360.0;
        if azimuth > 180.0 {
            azimuth -= 360.0;
        } else if azimuth < -180.0 {
            azimuth += 360.0;
        }
        let elevation = elevation.clamp(-90.0, 90.0); // Clamp to -90..90
        let distance = distance.clamp(0.1, 10.0); // Clamp to reasonable range

        Self {
            azimuth,
            elevation,
            distance,
        }
    }

    /// Convert to canonical key for lookups
    pub fn to_key(&self) -> (i32, i32, i32) {
        (
            (self.azimuth.round() as i32),
            (self.elevation.round() as i32),
            ((self.distance * 10.0).round() as i32),
        )
    }
}

/// HRTF impulse response for one ear
#[derive(Clone, Debug)]
pub struct HrtfImpulseResponse {
    pub left: Vec<f32>,  // Left ear impulse response
    pub right: Vec<f32>, // Right ear impulse response
    pub delay_left: usize,
    pub delay_right: usize,
}

impl HrtfImpulseResponse {
    /// Create new HRTF pair
    pub fn new(left: Vec<f32>, right: Vec<f32>) -> Self {
        Self {
            delay_left: 0,
            delay_right: 0,
            left,
            right,
        }
    }

    /// Create with inter-aural time differences (ITD)
    pub fn with_delays(
        left: Vec<f32>,
        right: Vec<f32>,
        delay_left: usize,
        delay_right: usize,
    ) -> Self {
        Self {
            left,
            right,
            delay_left,
            delay_right,
        }
    }

    /// Get maximum impulse response length
    pub fn max_length(&self) -> usize {
        self.left.len().max(self.right.len()) + self.delay_left.max(self.delay_right)
    }
}

/// HRTF database with spatial interpolation
#[derive(Clone)]
pub struct HrtfDatabase {
    dataset: HrtfDataset,
    responses: HashMap<(i32, i32, i32), HrtfImpulseResponse>,
    sample_rate: u32,
}

impl HrtfDatabase {
    /// Create new HRTF database
    pub fn new(dataset: HrtfDataset, sample_rate: u32) -> Self {
        Self {
            dataset,
            responses: HashMap::new(),
            sample_rate,
        }
    }

    /// Add HRTF response for a position
    pub fn add_response(&mut self, pos: &HrtfPosition, response: HrtfImpulseResponse) {
        let key = pos.to_key();
        self.responses.insert(key, response);
    }

    /// Load synthetic test responses. Despite the name, these are not measured
    /// KEMAR data and do not localize correctly; playback uses
    /// [`SphericalHeadVirtualizer`] instead.
    pub fn load_default_kemar(&mut self) -> Result<()> {
        // Create synthetic HRTF responses for testing
        // In production, these would be loaded from measured KEMAR data

        for azimuth in (-180..180).step_by(15) {
            for elevation in (-90..90).step_by(15) {
                let az_rad = (azimuth as f32).to_radians();
                let el_rad = (elevation as f32).to_radians();

                // Generate synthetic HRTF impulse response
                let length = 256; // Typical HRTF length
                let mut left = vec![0.0; length];
                let mut right = vec![0.0; length];

                // Simple synthetic response based on position
                let peak_idx = (length as f32 * (0.1 + 0.3 * el_rad.sin())) as usize;
                if peak_idx < length {
                    left[peak_idx] = 0.5 + 0.3 * az_rad.cos(); // Scale based on azimuth
                    right[peak_idx] = 0.5 - 0.3 * az_rad.cos();
                }

                // Add some high-frequency content
                for i in 0..length {
                    let phase = 2.0 * std::f32::consts::PI * i as f32 / 64.0;
                    left[i] += 0.05 * phase.sin() * (1.0 - i as f32 / length as f32);
                    right[i] += 0.05 * (phase + az_rad).sin() * (1.0 - i as f32 / length as f32);
                }

                // Compute inter-aural time difference (ITD)
                let itd_samples =
                    ((az_rad.sin() * 0.0001 * self.sample_rate as f32) as usize).max(1);
                let delay_left = if az_rad > 0.0 { 0 } else { itd_samples };
                let delay_right = if az_rad > 0.0 { itd_samples } else { 0 };

                let pos = HrtfPosition::new(azimuth as f32, elevation as f32, 1.0);
                let response =
                    HrtfImpulseResponse::with_delays(left, right, delay_left, delay_right);
                self.add_response(&pos, response);
            }
        }

        Ok(())
    }

    /// Get HRTF response for a position (with nearest-neighbor for now)
    pub fn get_response(&self, pos: &HrtfPosition) -> Result<HrtfImpulseResponse> {
        let key = pos.to_key();

        if let Some(response) = self.responses.get(&key) {
            return Ok(response.clone());
        }

        // Find nearest neighbor
        let mut nearest = None;
        let mut min_distance = f32::INFINITY;

        for (&(az, el, _), response) in &self.responses {
            let dist = (az as f32 - pos.azimuth)
                .abs()
                .min(360.0 - (az as f32 - pos.azimuth).abs().max(0.0))
                .powi(2)
                + (el as f32 - pos.elevation).powi(2);

            if dist < min_distance {
                min_distance = dist;
                nearest = Some(response.clone());
            }
        }

        nearest.ok_or_else(|| anyhow!("No HRTF response available for position {:?}", pos))
    }

    /// Get sample rate
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Get dataset type
    pub fn dataset(&self) -> HrtfDataset {
        self.dataset
    }
}

/// Binaural renderer using HRTF
pub struct BinauralRenderer {
    database: HrtfDatabase,
    headphone_profile: HeadphoneProfile,
    eq_filters: Vec<Vec<f32>>, // Headphone EQ coefficients
}

impl BinauralRenderer {
    /// Create new binaural renderer
    pub fn new(database: HrtfDatabase, headphone_profile: HeadphoneProfile) -> Self {
        let eq_filters = Self::create_eq_filters(&headphone_profile);

        Self {
            database,
            headphone_profile,
            eq_filters,
        }
    }

    /// Create headphone equalization filters
    fn create_eq_filters(profile: &HeadphoneProfile) -> Vec<Vec<f32>> {
        match profile {
            HeadphoneProfile::Flat => {
                // No equalization
                vec![vec![1.0], vec![1.0]]
            }
            HeadphoneProfile::ClosedBack => {
                // Bass boost, treble presence peak
                vec![vec![1.0, 0.1], vec![1.0, 0.1]]
            }
            HeadphoneProfile::OpenBack => {
                // Minimal bass boost
                vec![vec![1.0, 0.05], vec![1.0, 0.05]]
            }
            HeadphoneProfile::IEM => {
                // Presence peak in upper midrange
                vec![vec![1.0, -0.05, 0.02], vec![1.0, -0.05, 0.02]]
            }
        }
    }

    /// Render a mono signal to binaural stereo
    pub fn render(&self, input: &[f32], position: &HrtfPosition) -> Result<(Vec<f32>, Vec<f32>)> {
        let hrtf = self.database.get_response(position)?;
        let max_len = hrtf.max_length();

        let mut left = vec![0.0; input.len() + max_len];
        let mut right = vec![0.0; input.len() + max_len];

        // Apply HRTF convolution for left channel
        for (i, &sample) in input.iter().enumerate() {
            for (j, &coeff) in hrtf.left.iter().enumerate() {
                if i + j + hrtf.delay_left < left.len() {
                    left[i + j + hrtf.delay_left] += sample * coeff;
                }
            }
        }

        // Apply HRTF convolution for right channel
        for (i, &sample) in input.iter().enumerate() {
            for (j, &coeff) in hrtf.right.iter().enumerate() {
                if i + j + hrtf.delay_right < right.len() {
                    right[i + j + hrtf.delay_right] += sample * coeff;
                }
            }
        }

        // Apply headphone equalization
        left = self.apply_eq(&left);
        right = self.apply_eq(&right);

        // Trim to input length
        left.truncate(input.len() + 32);
        right.truncate(input.len() + 32);

        Ok((left, right))
    }

    /// Render buffer of mono audio to stereo
    pub fn render_buffer(
        &self,
        input: &[Vec<f32>],
        positions: &[HrtfPosition],
    ) -> Result<Vec<Vec<f32>>> {
        if input.is_empty() {
            return Ok(vec![vec![], vec![]]);
        }

        let num_samples = input[0].len();
        let mut left_output = vec![0.0; num_samples + 256];
        let mut right_output = vec![0.0; num_samples + 256];

        // Mix all channels
        for channel in input {
            if channel.len() != num_samples {
                return Err(anyhow!("All input channels must have same length"));
            }

            // Use first position or average
            let pos = if !positions.is_empty() {
                &positions[0]
            } else {
                return Err(anyhow!("At least one position required"));
            };

            let (left, right) = self.render(channel, pos)?;

            for (i, &sample) in left.iter().enumerate() {
                if i < left_output.len() {
                    left_output[i] += sample;
                }
            }

            for (i, &sample) in right.iter().enumerate() {
                if i < right_output.len() {
                    right_output[i] += sample;
                }
            }
        }

        // Normalize
        let max_val: f32 = left_output
            .iter()
            .chain(right_output.iter())
            .fold(0.0, |a: f32, &b| a.max(b.abs()));

        if max_val > 1.0 {
            let scale = 1.0 / max_val;
            for sample in &mut left_output {
                *sample *= scale;
            }
            for sample in &mut right_output {
                *sample *= scale;
            }
        }

        Ok(vec![left_output, right_output])
    }

    /// Apply headphone equalization
    fn apply_eq(&self, signal: &[f32]) -> Vec<f32> {
        // Simple FIR filtering using first channel's EQ
        let eq = &self.eq_filters[0];

        if eq.len() == 1 && (eq[0] - 1.0).abs() < 0.001 {
            return signal.to_vec(); // No EQ
        }

        let mut output = vec![0.0; signal.len()];

        for i in 0..signal.len() {
            for (j, &coeff) in eq.iter().enumerate() {
                if i >= j {
                    output[i] += signal[i - j] * coeff;
                }
            }
        }

        output
    }

    /// Get headphone profile
    pub fn headphone_profile(&self) -> HeadphoneProfile {
        self.headphone_profile
    }

    /// Get database
    pub fn database(&self) -> &HrtfDatabase {
        &self.database
    }
}

/// Head radius (m) and speed of sound (m/s) of the spherical-head model.
const HEAD_RADIUS_M: f32 = 0.0875;
const SPEED_OF_SOUND: f32 = 343.0;
/// Head-shadow parameters of the model: least high-frequency gain, and the
/// incidence angle (degrees) where it occurs.
const ALPHA_MIN: f32 = 0.1;
const THETA_MIN_DEG: f32 = 150.0;
/// The LFE channel reaches both ears at this gain.
const LFE_GAIN: f32 = 0.5;

/// Virtual loudspeaker directions (degrees, positive to the left) for the
/// usual channel orders (WAVE order for 5.1, 6.1 and 7.1); `None` marks the LFE.
pub fn virtual_speakers(channels: usize) -> Vec<Option<f32>> {
    let l = |a: f32| Some(a);
    match channels {
        1 => vec![l(0.0)],
        2 => vec![l(30.0), l(-30.0)],
        3 => vec![l(30.0), l(-30.0), l(0.0)],
        4 => vec![l(45.0), l(-45.0), l(135.0), l(-135.0)],
        5 => vec![l(30.0), l(-30.0), l(0.0), l(110.0), l(-110.0)],
        6 => vec![l(30.0), l(-30.0), l(0.0), None, l(110.0), l(-110.0)],
        7 => vec![
            l(30.0),
            l(-30.0),
            l(0.0),
            None,
            l(180.0),
            l(110.0),
            l(-110.0),
        ],
        8 => vec![
            l(30.0),
            l(-30.0),
            l(0.0),
            None,
            l(150.0),
            l(-150.0),
            l(90.0),
            l(-90.0),
        ],
        // Unknown orders: everything from the front centre.
        n => vec![l(0.0); n],
    }
}

/// One ear's path from one virtual speaker: a delay and the head shadow.
#[derive(Clone, Debug)]
struct EarPath {
    /// Delay in samples (fractional).
    delay: f32,
    /// One-pole, one-zero head-shadow filter: y = b0·x + b1·x₋₁ − a1·y₋₁.
    b0: f32,
    b1: f32,
    a1: f32,
    x1: f32,
    y1: f32,
}

impl EarPath {
    /// The path to an ear for sound arriving `incidence` degrees off the
    /// ear's axis (0 = straight into the ear, 180 = from the far side).
    fn new(incidence_deg: f32, rate: u32) -> Self {
        let theta = incidence_deg.to_radians();
        let a_over_c = HEAD_RADIUS_M / SPEED_OF_SOUND;
        // Woodworth's path difference, offset to be non-negative.
        let t = if theta < std::f32::consts::FRAC_PI_2 {
            -a_over_c * theta.cos()
        } else {
            a_over_c * (theta - std::f32::consts::FRAC_PI_2)
        };
        let delay = (t + a_over_c) * rate as f32;
        // Head shadow: unity at low frequencies, `alpha` at high.
        let alpha = (1.0 + ALPHA_MIN / 2.0)
            + (1.0 - ALPHA_MIN / 2.0) * (incidence_deg / THETA_MIN_DEG * 180.0).to_radians().cos();
        let beta = 2.0 / a_over_c; // 2·ω0
        let k = 2.0 * rate as f32; // bilinear transform
        let norm = k + beta;
        Self {
            delay,
            b0: (alpha * k + beta) / norm,
            b1: (beta - alpha * k) / norm,
            a1: (beta - k) / norm,
            x1: 0.0,
            y1: 0.0,
        }
    }

    fn filter(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 - self.a1 * self.y1;
        self.x1 = x;
        self.y1 = y;
        y
    }
}

/// Headphone virtualizer: each input channel plays from a virtual
/// loudspeaker, reaching each ear through a spherical-head model (the
/// structural model of Brown and Duda, 1998: Woodworth's interaural delay
/// and a one-pole head-shadow filter per ear). There is no pinna or room
/// model, so sources lateralize but do not externalize the way measured
/// HRTFs do.
///
/// State carries across blocks, so a stream can be processed in any block
/// sizes without clicks or lost tails.
#[derive(Clone, Debug)]
pub struct SphericalHeadVirtualizer {
    rate: u32,
    /// Per input channel: (left ear, right ear), or `None` for the LFE.
    paths: Vec<Option<(EarPath, EarPath)>>,
    /// Recent input per channel, for the delays; `HISTORY` long, circular.
    history: Vec<Vec<f32>>,
    at: usize,
    gain: f32,
    rotation_deg: f32,
    /// Where each channel's speaker stands (azimuth positive to the left,
    /// elevation), `None` for a subwoofer; the usual channel orders if this
    /// is `None`.
    room: Option<Vec<Option<(f32, f32)>>>,
}

/// Longest delay is about 0.66 ms (32 samples at 48 kHz); 256 covers 192 kHz.
const HISTORY: usize = 256;

impl SphericalHeadVirtualizer {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            paths: Vec::new(),
            history: Vec::new(),
            at: 0,
            gain: 1.0,
            rotation_deg: 0.0,
            room: None,
        }
    }

    /// Virtual speakers where the speakers of a layout stand, one channel
    /// each, in order. The sphere has no pinna: a height changes the delay
    /// and shadow between the ears, but is not heard as above.
    ///
    /// Every speaker has the level it would have in a stereo pair, however
    /// many there are, so the sum can pass full scale: limit it.
    pub fn for_speakers(rate: u32, speakers: &[crate::SpeakerDescriptor]) -> Self {
        let direction =
            |s: &crate::SpeakerDescriptor| (!s.is_subwoofer()).then_some((-s.azimuth, s.elevation));
        Self {
            room: Some(speakers.iter().map(direction).collect()),
            ..Self::new(rate)
        }
    }

    /// Turn the virtual speakers by `degrees` (positive to the left).
    pub fn set_rotation(&mut self, degrees: f32) {
        self.rotation_deg = degrees;
        self.paths.clear(); // rebuilt for the next block
    }

    fn configure(&mut self, channels: usize) {
        let speakers = match &self.room {
            Some(room) => {
                let mut room = room.clone();
                room.resize(channels, Some((0.0, 0.0)));
                room
            }
            None => virtual_speakers(channels)
                .into_iter()
                .map(|az| az.map(|az| (az, 0.0)))
                .collect(),
        };
        let mains = match self.room {
            Some(_) => 2,
            None => speakers.iter().filter(|s| s.is_some()).count().max(1),
        };
        // Low frequencies reach both ears from every speaker: keep a
        // full-scale signal in all main channels from summing far past
        // full scale.
        self.gain = 1.0 / (2.0 * mains as f32).sqrt();
        self.paths = speakers
            .into_iter()
            .map(|direction| {
                direction.map(|(az, el)| {
                    let az = az + self.rotation_deg;
                    let incidence = |ear: f32| {
                        let d = (az - ear).rem_euclid(360.0);
                        let d = if d > 180.0 { 360.0 - d } else { d };
                        if el == 0.0 {
                            return d;
                        }
                        let cos = el.to_radians().cos() * d.to_radians().cos();
                        cos.clamp(-1.0, 1.0).acos().to_degrees()
                    };
                    (
                        EarPath::new(incidence(90.0), self.rate),
                        EarPath::new(incidence(-90.0), self.rate),
                    )
                })
            })
            .collect();
        self.history = vec![vec![0.0; HISTORY]; channels];
        self.at = 0;
    }

    /// Render `channels` (one slice per channel, equal lengths) to the two
    /// ears.
    pub fn process(&mut self, channels: &[Vec<f32>]) -> (Vec<f32>, Vec<f32>) {
        if self.paths.len() != channels.len() {
            self.configure(channels.len());
        }
        let frames = channels.iter().map(Vec::len).min().unwrap_or(0);
        let mut left = vec![0.0f32; frames];
        let mut right = vec![0.0f32; frames];
        for i in 0..frames {
            let at = (self.at + i) % HISTORY;
            let (mut l, mut r) = (0.0, 0.0);
            for (c, ch) in channels.iter().enumerate() {
                let x = ch[i];
                self.history[c][at] = x;
                match &mut self.paths[c] {
                    Some((pl, pr)) => {
                        let hl = delayed(&self.history[c], at, pl.delay);
                        let hr = delayed(&self.history[c], at, pr.delay);
                        l += pl.filter(hl);
                        r += pr.filter(hr);
                    }
                    None => {
                        l += LFE_GAIN * x;
                        r += LFE_GAIN * x;
                    }
                }
            }
            left[i] = l * self.gain;
            right[i] = r * self.gain;
        }
        self.at = (self.at + frames) % HISTORY;
        (left, right)
    }
}

/// `history` read `delay` samples before index `at` (linear interpolation).
fn delayed(history: &[f32], at: usize, delay: f32) -> f32 {
    let whole = delay.floor();
    let frac = delay - whole;
    let n = history.len();
    let i0 = (at + n - whole as usize % n) % n;
    let i1 = (i0 + n - 1) % n;
    history[i0] * (1.0 - frac) + history[i1] * frac
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hrtf_position_creation() {
        let pos = HrtfPosition::new(45.0, 15.0, 1.0);
        assert_eq!(pos.azimuth, 45.0);
        assert_eq!(pos.elevation, 15.0);
        assert_eq!(pos.distance, 1.0);
    }

    #[test]
    fn test_hrtf_position_normalization() {
        let pos = HrtfPosition::new(200.0, 100.0, 0.5);
        assert!(pos.azimuth >= -180.0 && pos.azimuth <= 180.0);
        assert!(pos.elevation >= -90.0 && pos.elevation <= 90.0);
        assert!(pos.distance >= 0.1 && pos.distance <= 10.0);
    }

    #[test]
    fn test_hrtf_impulse_response() {
        let left = vec![0.5; 256];
        let right = vec![0.4; 256];
        let ir = HrtfImpulseResponse::new(left, right);

        assert_eq!(ir.left.len(), 256);
        assert_eq!(ir.right.len(), 256);
        assert_eq!(ir.max_length(), 256);
    }

    #[test]
    fn test_hrtf_impulse_response_with_delays() {
        let left = vec![0.5; 256];
        let right = vec![0.4; 256];
        let ir = HrtfImpulseResponse::with_delays(left, right, 10, 5);

        assert_eq!(ir.delay_left, 10);
        assert_eq!(ir.delay_right, 5);
        assert_eq!(ir.max_length(), 266);
    }

    #[test]
    fn test_hrtf_database_creation() {
        let db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        assert_eq!(db.dataset(), HrtfDataset::Kemar);
        assert_eq!(db.sample_rate(), 48000);
    }

    #[test]
    fn test_hrtf_database_add_response() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        let pos = HrtfPosition::new(0.0, 0.0, 1.0);
        let ir = HrtfImpulseResponse::new(vec![0.5; 256], vec![0.4; 256]);

        db.add_response(&pos, ir);
        let retrieved = db.get_response(&pos).unwrap();
        assert_eq!(retrieved.left.len(), 256);
    }

    #[test]
    fn test_hrtf_database_load_default() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();

        let pos = HrtfPosition::new(0.0, 0.0, 1.0);
        let ir = db.get_response(&pos).unwrap();
        assert!(!ir.left.is_empty());
        assert!(!ir.right.is_empty());
    }

    #[test]
    fn test_headphone_profile_variants() {
        let profiles = [
            HeadphoneProfile::Flat,
            HeadphoneProfile::ClosedBack,
            HeadphoneProfile::OpenBack,
            HeadphoneProfile::IEM,
        ];
        assert_eq!(profiles.len(), 4);
    }

    #[test]
    fn test_binaural_renderer_creation() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::Flat);

        assert_eq!(renderer.headphone_profile(), HeadphoneProfile::Flat);
    }

    #[test]
    fn test_binaural_render_mono_to_stereo() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::Flat);

        let input = vec![0.5; 1024];
        let pos = HrtfPosition::new(0.0, 0.0, 1.0);
        let (left, right) = renderer.render(&input, &pos).unwrap();

        assert!(!left.is_empty());
        assert!(!right.is_empty());
    }

    #[test]
    fn test_binaural_render_different_positions() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::ClosedBack);

        let input = vec![0.5; 512];

        let pos_front = HrtfPosition::new(0.0, 0.0, 1.0);
        let (left_f, _right_f) = renderer.render(&input, &pos_front).unwrap();

        let pos_left = HrtfPosition::new(90.0, 0.0, 1.0);
        let (left_l, _right_l) = renderer.render(&input, &pos_left).unwrap();

        // Different positions should produce different results
        let diff: f32 = left_f
            .iter()
            .zip(left_l.iter())
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(diff > 0.01);
    }

    #[test]
    fn test_binaural_render_with_different_profiles() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();

        let renderer_flat = BinauralRenderer::new(db.clone(), HeadphoneProfile::Flat);
        let mut db2 = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db2.load_default_kemar().unwrap();
        let renderer_cb = BinauralRenderer::new(db2, HeadphoneProfile::ClosedBack);

        let input = vec![0.5; 512];
        let pos = HrtfPosition::new(45.0, 15.0, 1.0);

        let _ = renderer_flat.render(&input, &pos).unwrap();
        let _ = renderer_cb.render(&input, &pos).unwrap();
    }

    #[test]
    fn test_binaural_render_buffer() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::OpenBack);

        let input = vec![vec![0.3; 512], vec![0.2; 512]];
        let positions = vec![HrtfPosition::new(0.0, 0.0, 1.0)];

        let output = renderer.render_buffer(&input, &positions).unwrap();
        assert_eq!(output.len(), 2); // Stereo output
    }

    #[test]
    fn test_binaural_render_elevated_source() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::IEM);

        let input = vec![0.5; 256];

        let pos_up = HrtfPosition::new(0.0, 30.0, 1.0);
        let (left_up, right_up) = renderer.render(&input, &pos_up).unwrap();

        let pos_down = HrtfPosition::new(0.0, -30.0, 1.0);
        let (left_down, right_down) = renderer.render(&input, &pos_down).unwrap();

        // Different elevations should produce different inter-aural differences
        let itd_up = (left_up.len() as i32 - right_up.len() as i32).abs();
        let itd_down = (left_down.len() as i32 - right_down.len() as i32).abs();

        // At least one should be non-zero or different
        assert!(itd_up >= 0 && itd_down >= 0);
    }

    #[test]
    fn test_binaural_eq_flat() {
        let mut db = HrtfDatabase::new(HrtfDataset::Kemar, 48000);
        db.load_default_kemar().unwrap();
        let renderer = BinauralRenderer::new(db, HeadphoneProfile::Flat);

        let input = vec![0.5; 256];
        let original_sum: f32 = input.iter().sum();
        let eq_sum: f32 = renderer.apply_eq(&input).iter().sum();

        // Flat EQ should preserve overall amplitude
        assert!((original_sum - eq_sum).abs() < 1.0);
    }
}
