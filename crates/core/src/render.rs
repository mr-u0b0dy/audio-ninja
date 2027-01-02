// SPDX-License-Identifier: Apache-2.0

//! The engine's renderer: volume processing, loudness, limiter, and the step
//! from decoded channels to the room's speakers or headphones.

use crate::hrtf::{Head, HeadphoneProfile, Virtualizer};
use crate::layout::Label;
use crate::loudness::{DynamicRangeControl, HeadroomManager, LoudnessNormalizer, LoudnessTarget};
use crate::spatial::{labels_for_count, speaker_at, PositionMap};
use crate::tone::{ToneControl, ToneSettings};
use crate::{AudioBlock, SpeakerLayout};
use std::time::Duration;

/// DRC compression presets for common use cases
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DRCPreset {
    /// Speech: 3:1 ratio, -16dB threshold, 5ms attack, 80ms release
    Speech,
    /// Music: 4:1 ratio, -18dB threshold, 10ms attack, 100ms release
    Music,
    /// Cinema: 2:1 ratio, -14dB threshold, 20ms attack, 150ms release
    Cinema,
}

impl DRCPreset {
    /// Get DRC parameters for this preset: (ratio, threshold_db, attack_ms, release_ms)
    pub fn params(&self) -> (f32, f32, f32, f32) {
        match self {
            DRCPreset::Speech => (3.0, -16.0, 5.0, 80.0),
            DRCPreset::Music => (4.0, -18.0, 10.0, 100.0),
            DRCPreset::Cinema => (2.0, -14.0, 20.0, 150.0),
        }
    }
}

/// Options for audio rendering
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    /// Target speaker layout
    pub target_layout: SpeakerLayout,
    /// Headroom in dB (safety margin for clipping prevention)
    pub headroom_db: f32,
    /// Maximum allowed latency
    pub max_latency: Duration,
    /// Target loudness for normalization
    pub target_loudness: Option<LoudnessTarget>,
    /// Enable dynamic range compression
    pub enable_drc: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            target_layout: SpeakerLayout {
                name: "stereo".into(),
                based_on: None,
                speakers: Vec::new(),
            },
            headroom_db: 3.0,
            max_latency: Duration::from_millis(100),
            target_loudness: Some(LoudnessTarget::StreamingMusic),
            enable_drc: false,
        }
    }
}

/// Trait for audio rendering engines
pub trait Renderer {
    /// Render audio block with specified options
    fn render(&mut self, input: AudioBlock, opts: &RenderOptions) -> AudioBlock;
}

/// Reference renderer with loudness management, headroom protection, and optional binaural downmix
pub struct ReferenceRenderer {
    loudness_normalizer: Option<LoudnessNormalizer>,
    headroom_manager: HeadroomManager,
    drc: Option<DynamicRangeControl>,
    tone: ToneControl,
    /// The gain the sound gets after this.
    volume_after: f32,
    binaural: Option<Virtualizer>,
    head: Head,
    /// What played for another head until the last block, and its gain: it
    /// fades out over the next.
    leaving: Option<(Virtualizer, f32)>,
    /// Brings the ears of `binaural` to the level of its usual layouts.
    binaural_gain: f32,
    binaural_rotation: f32,
    content: Content,
    placement: Option<Placement>,
    sample_rate: u32,
}

/// What is played: see [`ReferenceRenderer::set_content`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Content {
    /// What each channel is; empty if unknown.
    pub labels: Vec<Label>,
    /// Integrated loudness from the programme's metadata (LKFS).
    pub loudness_lkfs: Option<f32>,
    /// The two channels are made for headphones.
    pub binaural: bool,
}

/// Where the rendered channels go: see [`ReferenceRenderer::set_placement`].
struct Placement {
    content: PositionMap,
    headphones: PositionMap,
    /// The maps used until the last change, to glide from.
    before: Option<(PositionMap, PositionMap)>,
    placed: AudioBlock,
}

impl ReferenceRenderer {
    /// Create new reference renderer
    pub fn new(sample_rate: u32) -> Self {
        Self {
            loudness_normalizer: None,
            headroom_manager: HeadroomManager::new(3.0, sample_rate),
            drc: None,
            tone: ToneControl::new(sample_rate),
            volume_after: 1.0,
            binaural: None,
            head: Head::default(),
            leaving: None,
            binaural_gain: 1.0,
            binaural_rotation: 0.0,
            content: Content::default(),
            placement: None,
            sample_rate,
        }
    }

    /// Enable loudness normalization, or change its target. A normalizer that
    /// is at work keeps its measurement and its gain, so calling this again
    /// while playing never makes the sound jump.
    pub fn set_loudness_target(&mut self, target: LoudnessTarget) {
        match &mut self.loudness_normalizer {
            Some(n) => n.set_target(target),
            None => {
                self.loudness_normalizer = Some(LoudnessNormalizer::new(self.sample_rate, target));
            }
        }
        self.apply_loudness();
    }

    /// Take over the loudness gain of the renderer that has played this
    /// programme so far (at another sample rate, say).
    pub fn continue_loudness_from(&mut self, other: &ReferenceRenderer) {
        if let (Some(n), Some(o)) = (&mut self.loudness_normalizer, &other.loudness_normalizer) {
            n.continue_from(o);
        }
    }

    /// Another title follows without a pause: its loudness is measured from
    /// its start. The gain goes on from where it is, and the filters go on
    /// with what they still hold of the title before.
    pub fn begin_title(&mut self) {
        if let Some(n) = &mut self.loudness_normalizer {
            n.remeasure();
        }
    }

    /// Say what is played, so that loudness and headphones go by it instead
    /// of by the channel count.
    pub fn set_content(&mut self, content: Content) {
        if self.content.labels != content.labels {
            self.content = content;
            self.build_binaural();
        } else {
            self.content = content;
        }
        self.apply_loudness();
    }

    /// The metadata's loudness is that of the programme as it was made, so
    /// compressed audio is measured instead.
    fn apply_loudness(&mut self) {
        if let Some(n) = &mut self.loudness_normalizer {
            n.set_labels(&self.content.labels);
            n.set_programme_loudness(self.content.loudness_lkfs.filter(|_| self.drc.is_none()));
        }
    }

    /// One virtual speaker per channel, at its label's place. The usual
    /// channel orders keep the directions `hrtf::virtual_speakers` gives
    /// them.
    fn build_binaural(&mut self) {
        if self.binaural.is_none() {
            return;
        }
        let labels = &self.content.labels;
        let n = labels.len();
        let usual = n <= 8 && labels_for_count(n).is_some_and(|l| l == *labels);
        self.binaural_gain = 1.0;
        let mut v = if n == 0 || usual {
            Virtualizer::new(&self.head, self.sample_rate)
        } else {
            // `for_speakers` gives each speaker the level it has in a stereo
            // pair; more of them share it, as in the usual layouts.
            let mains = labels.iter().filter(|l| !l.is_lfe()).count().max(1);
            self.binaural_gain = (2.0 / mains as f32).sqrt();
            let speakers: Vec<_> = labels.iter().copied().map(speaker_at).collect();
            Virtualizer::for_speakers(&self.head, self.sample_rate, &speakers)
        };
        v.set_rotation(self.binaural_rotation);
        self.binaural = Some(v);
    }

    /// Disable loudness normalization
    pub fn disable_loudness_normalization(&mut self) {
        self.loudness_normalizer = None;
    }

    /// Enable DRC compression with default attack/release
    pub fn enable_drc(&mut self, ratio: f32, threshold_db: f32) {
        self.enable_drc_with_params(ratio, threshold_db, 10.0, 100.0);
    }

    /// Enable DRC compression with custom attack/release in milliseconds
    pub fn enable_drc_with_params(
        &mut self,
        ratio: f32,
        threshold_db: f32,
        attack_ms: f32,
        release_ms: f32,
    ) {
        let mut drc =
            DynamicRangeControl::new(ratio, threshold_db, attack_ms, release_ms, self.sample_rate);
        // Make up what the compression takes off full scale.
        drc.set_makeup_gain(DynamicRangeControl::auto_makeup_db(ratio, threshold_db));
        // The same settings again: the compressor at work goes on.
        if self.drc.as_ref().is_some_and(|d| d.same_settings(&drc)) {
            return;
        }
        drc.start_at(self.drc.as_ref().map_or(1.0, |d| d.total_gain()));
        self.drc = Some(drc);
        self.compression_changed();
    }

    /// Disable DRC
    pub fn disable_drc(&mut self) {
        if self.drc.take().is_some() {
            self.compression_changed();
        }
    }

    /// Compression comes before the loudness measurement, so what was
    /// measured before a change says nothing about what comes after it.
    fn compression_changed(&mut self) {
        if let Some(n) = &mut self.loudness_normalizer {
            n.remeasure();
        }
        self.apply_loudness();
    }

    /// Apply DRC preset (Speech, Music, Cinema)
    pub fn apply_drc_preset(&mut self, preset: DRCPreset) {
        let (ratio, threshold_db, attack_ms, release_ms) = preset.params();
        self.enable_drc_with_params(ratio, threshold_db, attack_ms, release_ms);
    }

    /// The listener's bass, treble and equalizer. A change while something
    /// plays takes a moment, so that it doesn't click.
    pub fn set_tone(&mut self, tone: &ToneSettings) {
        self.tone.set(tone);
    }

    /// Say which gain (up to 1) the sound gets after this. Where the tone is
    /// turned up, the limiter leaves it the room that this makes, so a boost
    /// is heard in full until it would be too loud for the speakers.
    pub fn set_volume_after(&mut self, gain: f32) {
        self.volume_after = gain;
    }

    /// Set headroom target. The limiter keeps the gain it has.
    pub fn set_headroom_db(&mut self, headroom_db: f32) {
        self.headroom_manager.set_headroom_db(headroom_db);
    }

    /// Set limiter lookahead time in milliseconds
    pub fn set_headroom_lookahead_ms(&mut self, lookahead_ms: f32) {
        self.headroom_manager
            .set_lookahead_ms(self.sample_rate, lookahead_ms);
    }

    /// Enable binaural rendering for headphone playback: each channel
    /// plays from its virtual loudspeaker to the ears of [`Self::set_head`].
    /// Headphone EQ profiles are accepted but not applied yet.
    pub fn enable_binaural(&mut self, _headphone_profile: HeadphoneProfile) -> anyhow::Result<()> {
        self.binaural = Some(Virtualizer::new(&self.head, self.sample_rate));
        self.build_binaural();
        Ok(())
    }

    /// Whose head hears what headphones play; the formula for a ball unless
    /// this was called. The same head again changes nothing; another one
    /// fades in.
    pub fn set_head(&mut self, head: Head) {
        if self.head != head {
            self.head = head;
            let gain = self.binaural_gain;
            self.leaving = self.binaural.clone().map(|v| (v, gain));
            self.build_binaural();
        }
    }

    /// Disable binaural rendering
    pub fn disable_binaural(&mut self) {
        self.binaural = None;
        self.leaving = None;
    }

    /// Turn the virtual loudspeakers: `azimuth_deg` positive to the left.
    /// Elevation and distance are not used.
    pub fn set_binaural_position(
        &mut self,
        azimuth_deg: f32,
        _elevation_deg: f32,
        _distance_m: f32,
    ) {
        self.binaural_rotation = azimuth_deg;
        if let Some(b) = &mut self.binaural {
            b.set_rotation(azimuth_deg);
        }
    }

    /// Place the rendered channels onto the speakers: `content` maps the
    /// content's channels, `headphones` the two ears when binaural rendering
    /// is on. The limiter then works on what each speaker gets. Without a
    /// placement the channels come out as they went in.
    ///
    /// A change for the same number of channels and speakers glides over the
    /// next block, unless [`Self::settle_placement`] is called first.
    pub fn set_placement(&mut self, content: PositionMap, headphones: PositionMap) {
        let before = match self.placement.take() {
            Some(p) if p.content == content && p.headphones == headphones => {
                self.placement = Some(p);
                return;
            }
            Some(p)
                if p.content.outputs() == content.outputs()
                    && p.content.inputs() == content.inputs() =>
            {
                Some((p.content, p.headphones))
            }
            _ => None,
        };
        self.placement = Some(Placement {
            content,
            headphones,
            before,
            placed: AudioBlock::silence(0, 0, self.sample_rate),
        });
    }

    /// Start the next block at the current placement, without a glide.
    pub fn settle_placement(&mut self) {
        if let Some(p) = &mut self.placement {
            p.before = None;
        }
    }

    /// Check if binaural rendering is enabled
    pub fn has_binaural(&self) -> bool {
        self.binaural.is_some()
    }
}

impl Renderer for ReferenceRenderer {
    fn render(&mut self, mut input: AudioBlock, opts: &RenderOptions) -> AudioBlock {
        let frames = input.frame_len();

        // Apply DRC if enabled
        if let Some(drc) = &mut self.drc {
            drc.process(&mut input);
        }

        // Loudness normalization: the configured target, else the option's.
        // The normalizer measures the programme as it plays, so it is kept.
        if self.loudness_normalizer.is_none() {
            if let Some(target) = &opts.target_loudness {
                self.loudness_normalizer =
                    Some(LoudnessNormalizer::new(self.sample_rate, target.clone()));
                self.apply_loudness();
            }
        }
        if let Some(loudness) = &mut self.loudness_normalizer {
            loudness.normalize(&mut input);
        }

        // The listener's taste: the same on every channel, the LFE too, so
        // that what several of them play together stays together. After the
        // loudness, which goes by the title as it was made.
        self.tone.process(&mut input);

        // Binaural: every channel to its virtual speaker, then the two ears.
        // A mix made for headphones has been through that already.
        if let (Some(binaural), false) = (&mut self.binaural, self.content.binaural) {
            let (mut left, mut right) = binaural.process(&input.channels);
            if self.binaural_gain != 1.0 {
                for x in left.iter_mut().chain(&mut right) {
                    *x *= self.binaural_gain;
                }
            }
            if let Some((mut before, gain)) = self.leaving.take() {
                let (l, r) = before.process(&input.channels);
                // The new head's filters start empty, so let them fill up
                // for a third of the block before they're heard.
                let fill = frames / 3;
                for (new, old) in [(&mut left, l), (&mut right, r)] {
                    for (i, (new, old)) in new.iter_mut().zip(old).enumerate() {
                        let heard = (i + 1).saturating_sub(fill);
                        let t = heard as f32 / (frames - fill) as f32;
                        let t = t * t * (3.0 - 2.0 * t); // without a kink at either end
                        *new = *new * t + old * gain * (1.0 - t);
                    }
                }
            }
            input.channels = vec![left, right];
        }

        // Each channel to the speakers at (or around) its position.
        if let Some(p) = &mut self.placement {
            let binaural = self.binaural.is_some();
            let map = if binaural { &p.headphones } else { &p.content };
            match p.before.take() {
                Some((content, headphones)) => {
                    let from = if binaural { &headphones } else { &content };
                    map.process_from(from, &input, &mut p.placed);
                    std::mem::swap(&mut input, &mut p.placed);
                }
                None if map.is_identity() && map.inputs() == input.channels.len() => {}
                None => {
                    map.process(&input, &mut p.placed);
                    std::mem::swap(&mut input, &mut p.placed);
                }
            }
        }

        // Apply headroom protection (always enabled), on the final channels.
        let room_db = -20.0 * self.volume_after.max(1e-6).log10();
        self.headroom_manager
            .set_allowance_db(self.tone.boost_db().min(room_db));
        self.headroom_manager.apply_limiting(&mut input);
        debug_assert_eq!(input.frame_len(), frames);

        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_binaural_keeps_block_length() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer
            .enable_binaural(HeadphoneProfile::Flat)
            .expect("binaural");
        let input = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.1; 1024], vec![0.1; 1024]],
        };
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let out = renderer.render(input, &opts);
        assert_eq!(out.channels.len(), 2);
        assert_eq!(out.frame_len(), 1024);
    }

    #[test]
    fn test_render_options_default() {
        let opts = RenderOptions::default();
        assert_eq!(opts.headroom_db, 3.0);
        assert!(opts.target_loudness.is_some());
        assert!(!opts.enable_drc);
    }

    #[test]
    fn test_reference_renderer_creation() {
        let renderer = ReferenceRenderer::new(48000);
        assert!(renderer.loudness_normalizer.is_none());
        assert!(renderer.drc.is_none());
    }

    #[test]
    fn test_renderer_with_loudness() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.set_loudness_target(LoudnessTarget::Television);

        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.1; 480], vec![0.1; 480]],
        };

        let opts = RenderOptions::default();
        let output = renderer.render(block, &opts);

        assert_eq!(output.channels.len(), 2);
        assert_eq!(output.sample_rate, 48000);
    }

    #[test]
    fn test_renderer_with_drc() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.enable_drc(4.0, -20.0);

        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 480]],
        };

        let opts = RenderOptions::default();
        let output = renderer.render(block, &opts);

        assert_eq!(output.sample_rate, 48000);
    }

    #[test]
    fn test_renderer_with_drc_params() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.enable_drc_with_params(3.0, -18.0, 5.0, 80.0);

        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 480]],
        };

        let opts = RenderOptions::default();
        let output = renderer.render(block, &opts);

        assert_eq!(output.sample_rate, 48000);
    }

    #[test]
    fn test_renderer_headroom_protection() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.set_headroom_db(3.0);

        let loud_block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.99; 100], vec![0.99; 100]],
        };

        let max_before = loud_block.channels[0].iter().cloned().fold(0.0, f32::max);

        let opts = RenderOptions::default();
        let output = renderer.render(loud_block, &opts);

        let max_after = output.channels[0].iter().cloned().fold(0.0, f32::max);

        assert!(max_after <= max_before);
    }

    fn tone(from: usize, frames: usize, level: f32) -> AudioBlock {
        let ch: Vec<f32> = (from..from + frames)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin() * level)
            .collect();
        AudioBlock {
            sample_rate: 48_000,
            channels: vec![ch.clone(), ch],
        }
    }

    fn peak_db(b: &AudioBlock) -> f32 {
        20.0 * b.channels[0]
            .iter()
            .fold(0f32, |m, x| m.max(x.abs()))
            .log10()
    }

    fn play_blocks(r: &mut ReferenceRenderer, at: &mut usize, blocks: usize) -> Vec<f32> {
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        (0..blocks)
            .map(|_| {
                let out = r.render(tone(*at, 1024, 0.4), &opts);
                *at += 1024;
                peak_db(&out)
            })
            .collect()
    }

    /// What the daemon does on every processing change, the volume included:
    /// apply all the settings again.
    #[test]
    fn test_setting_the_same_loudness_again_keeps_the_level() {
        for drc in [None, Some(DRCPreset::Cinema)] {
            let mut r = ReferenceRenderer::new(48_000);
            let apply = |r: &mut ReferenceRenderer| {
                r.set_loudness_target(LoudnessTarget::Television);
                match drc {
                    Some(p) => r.apply_drc_preset(p),
                    None => r.disable_drc(),
                }
                r.set_headroom_db(3.0);
            };
            apply(&mut r);
            let mut at = 0;
            let before = *play_blocks(&mut r, &mut at, 600).last().unwrap();
            assert!(before < -15.0, "turned down: {before} dB");
            apply(&mut r);
            for (i, db) in play_blocks(&mut r, &mut at, 100).into_iter().enumerate() {
                assert!((db - before).abs() < 0.2, "block {i}: {before} -> {db} dB");
            }
        }
    }

    #[test]
    fn test_a_new_loudness_target_glides_from_the_old_gain() {
        let mut r = ReferenceRenderer::new(48_000);
        r.set_loudness_target(LoudnessTarget::Television);
        let mut at = 0;
        let before = *play_blocks(&mut r, &mut at, 600).last().unwrap();
        r.set_loudness_target(LoudnessTarget::Custom(-28.0));
        let after = play_blocks(&mut r, &mut at, 300);
        assert!(after.iter().all(|db| *db <= before + 0.1), "never louder");
        let last = *after.last().unwrap();
        assert!((last - (before - 5.0)).abs() < 0.3, "{before} -> {last} dB");
    }

    #[test]
    fn test_loudness_goes_on_in_a_new_renderer() {
        let mut old = ReferenceRenderer::new(44_100);
        old.set_loudness_target(LoudnessTarget::Television);
        let mut at = 0;
        let before = *play_blocks(&mut old, &mut at, 600).last().unwrap();
        let mut new = ReferenceRenderer::new(48_000);
        new.set_loudness_target(LoudnessTarget::Television);
        new.continue_loudness_from(&old);
        for db in play_blocks(&mut new, &mut at, 100) {
            assert!((db - before).abs() < 0.5, "{before} -> {db} dB");
        }
    }

    #[test]
    fn test_drc_preset_speech_params() {
        let (ratio, threshold_db, attack_ms, release_ms) = DRCPreset::Speech.params();
        assert_eq!(ratio, 3.0);
        assert_eq!(threshold_db, -16.0);
        assert_eq!(attack_ms, 5.0);
        assert_eq!(release_ms, 80.0);
    }

    #[test]
    fn test_drc_preset_music_params() {
        let (ratio, threshold_db, attack_ms, release_ms) = DRCPreset::Music.params();
        assert_eq!(ratio, 4.0);
        assert_eq!(threshold_db, -18.0);
        assert_eq!(attack_ms, 10.0);
        assert_eq!(release_ms, 100.0);
    }

    #[test]
    fn test_drc_preset_cinema_params() {
        let (ratio, threshold_db, attack_ms, release_ms) = DRCPreset::Cinema.params();
        assert_eq!(ratio, 2.0);
        assert_eq!(threshold_db, -14.0);
        assert_eq!(attack_ms, 20.0);
        assert_eq!(release_ms, 150.0);
    }

    #[test]
    fn test_renderer_apply_drc_preset() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.apply_drc_preset(DRCPreset::Speech);
        renderer.set_headroom_db(0.1); // keep the limiter out of the way

        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 48_000]],
        };

        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let output = renderer.render(block, &opts);

        assert_eq!(output.sample_rate, 48000);
        // -6 dBFS is 10 dB over the -16 dB threshold: 3:1 takes 6.7 dB off
        // and the make-up adds 10.7 dB back, so it plays at about -2 dBFS.
        let db = 20.0 * output.channels[0][47_999].abs().log10();
        assert!((db - (-2.0)).abs() < 0.1, "{db} dBFS");
    }

    /// Turning compression on starts from the level that is playing, not from
    /// the make-up gain.
    #[test]
    fn test_drc_goes_on_without_a_jump() {
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let mut r = ReferenceRenderer::new(48_000);
        r.set_headroom_db(0.1); // keep the limiter out of the way
        r.render(tone(0, 1024, 0.4), &opts);
        for preset in [DRCPreset::Cinema, DRCPreset::Music] {
            let before = r.drc.as_ref().map_or(1.0, |d| d.total_gain());
            r.apply_drc_preset(preset);
            let after = r.drc.as_ref().unwrap().total_gain();
            assert!((after / before - 1.0).abs() < 1e-4, "{before} {after}");
            for at in 1..40 {
                r.render(tone(at * 1024, 1024, 0.4), &opts);
            }
            assert!(r.drc.as_ref().unwrap().total_gain() > 1.1);
        }
    }

    #[test]
    fn test_renderer_binaural_enable() {
        let mut renderer = ReferenceRenderer::new(48000);
        assert!(!renderer.has_binaural());

        renderer.enable_binaural(HeadphoneProfile::Flat).unwrap();
        assert!(renderer.has_binaural());

        renderer.disable_binaural();
        assert!(!renderer.has_binaural());
    }

    #[test]
    fn test_renderer_binaural_rotation_moves_a_centre_source() {
        let block = || AudioBlock {
            sample_rate: 48000,
            channels: vec![(0..4800)
                .map(|i| 0.3 * (i as f32 * 2.0 * std::f32::consts::PI * 4000.0 / 48000.0).sin())
                .collect()],
        };
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let energy = |x: &[f32]| x[1000..].iter().map(|v| v * v).sum::<f32>();
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.enable_binaural(HeadphoneProfile::Flat).unwrap();
        let out = renderer.render(block(), &opts);
        let (l, r) = (energy(&out.channels[0]), energy(&out.channels[1]));
        assert!(
            (l / r - 1.0).abs() < 1e-3,
            "a centre source is equal in both ears"
        );

        renderer.set_binaural_position(60.0, 0.0, 1.0); // turn it to the left
        let out = renderer.render(block(), &opts);
        let (l, r) = (energy(&out.channels[0]), energy(&out.channels[1]));
        assert!(l > 4.0 * r, "turned left: left {l}, right {r}");
    }

    #[test]
    fn test_another_head_fades_in() {
        let tone = |block: usize| AudioBlock {
            sample_rate: 48000,
            channels: vec![(0..1024)
                .map(|i| (block * 1024 + i) as f32 * std::f32::consts::TAU * 300.0 / 48000.0)
                .map(|phase| 0.3 * phase.sin())
                .collect()],
        };
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.enable_binaural(HeadphoneProfile::Flat).unwrap();
        let mut heard = Vec::new();
        for block in 0..9 {
            match block {
                3 => renderer.set_head(Head::standard()),
                6 => renderer.set_head(Head::Sphere),
                _ => renderer.set_head(renderer.head.clone()),
            }
            heard.extend(renderer.render(tone(block), &opts).channels.swap_remove(0));
        }
        assert!(matches!(renderer.binaural, Some(Virtualizer::Sphere(_))));
        // A step would bend the tone far more than it bends itself.
        let bends = |x: &[f32]| {
            let bend = x.windows(3).map(|w| (w[0] - 2.0 * w[1] + w[2]).abs());
            bend.fold(0.0, f32::max)
        };
        assert!(bends(&heard[1024..]) < 1.5 * bends(&heard[1024..3 * 1024]));
    }

    #[test]
    fn test_renderer_binaural_stereo_downmix() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer.enable_binaural(HeadphoneProfile::Flat).unwrap();
        renderer.set_binaural_position(0.0, 0.0, 1.0);

        // 2-channel stereo input
        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.2; 480], vec![0.3; 480]],
        };

        let opts = RenderOptions::default();
        let output = renderer.render(block, &opts);

        // Should output 2 channels (binaural stereo)
        assert_eq!(output.channels.len(), 2);
        assert_eq!(output.sample_rate, 48000);
    }

    #[test]
    fn test_renderer_binaural_mono_upconvert() {
        let mut renderer = ReferenceRenderer::new(48000);
        renderer
            .enable_binaural(HeadphoneProfile::OpenBack)
            .unwrap();
        // Set position before rendering
        renderer.set_binaural_position(45.0, 0.0, 1.0);

        // Mono input
        let block = AudioBlock {
            sample_rate: 48000,
            channels: vec![vec![0.5; 480]],
        };

        let opts = RenderOptions::default();
        let output = renderer.render(block, &opts);

        // Should output stereo from mono due to binaural processing
        // The output is processed through headroom and loudness first,
        // then binaural converts mono to stereo
        assert!(
            !output.channels.is_empty(),
            "Should have at least 1 channel"
        );
    }

    fn tuned(bass_db: f32) -> ToneSettings {
        ToneSettings {
            bass_db,
            ..Default::default()
        }
    }

    /// The loudest sample of a low note at `level`, turned up by 12 dB and
    /// then down to `volume`.
    fn boosted_peak(level: f32, volume: f32) -> f32 {
        let mut r = ReferenceRenderer::new(48_000);
        r.set_tone(&tuned(12.0));
        r.set_volume_after(volume);
        let opts = RenderOptions {
            target_loudness: None,
            ..Default::default()
        };
        let note = (0..48_000).map(|i| (i as f32 * std::f32::consts::TAU / 1200.0).sin() * level);
        let out = r.render(
            AudioBlock {
                sample_rate: 48_000,
                channels: vec![note.collect()],
            },
            &opts,
        );
        let played = out.channels[0][24_000..].iter().map(|x| x.abs() * volume);
        played.fold(0.0, f32::max)
    }

    #[test]
    fn test_a_boost_is_limited_only_where_the_speakers_would_be() {
        let ceiling = 10f32.powf(-3.0 / 20.0);
        let full = 0.7 * 10f32.powf(12.0 / 20.0);
        // At a low volume there is room for all of it.
        let quiet = boosted_peak(0.7, 0.1);
        assert!((quiet / (full * 0.1) - 1.0).abs() < 0.02, "{quiet}");
        // Above that it is limited, to the same ceiling as without a boost.
        for volume in [0.5, 1.0] {
            let loud = boosted_peak(0.7, volume);
            assert!(loud <= ceiling * 1.001 && loud > 0.9 * ceiling, "{loud}");
        }
        // Without a boost the volume makes no difference to the limiter.
        let mut r = ReferenceRenderer::new(48_000);
        r.set_volume_after(0.01);
        let out = r.render(tone(0, 48_000, 0.99), &RenderOptions::default());
        let peak = out.channels[0].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak <= ceiling * 1.001, "{peak}");
    }

    #[test]
    fn test_the_tone_does_not_move_the_loudness() {
        let level = |settings: &ToneSettings| {
            let mut r = ReferenceRenderer::new(48_000);
            r.set_loudness_target(LoudnessTarget::Television);
            r.set_tone(settings);
            let mut out = AudioBlock::silence(0, 0, 48_000);
            for i in 0..200 {
                out = r.render(tone(i * 1024, 1024, 0.5), &RenderOptions::default());
            }
            out.channels[0].iter().fold(0.0f32, |m, x| m.max(x.abs()))
        };
        // A 1 kHz tone keeps its level when only the bass goes up.
        let (flat, bass) = (level(&ToneSettings::default()), level(&tuned(12.0)));
        assert!((bass / flat - 1.0).abs() < 0.03, "{flat} {bass}");
    }
}
