// SPDX-License-Identifier: Apache-2.0

//! The codec a network sink sends, and the encoders behind it.
//!
//! Audio Ninja speakers ([`super::rtp`]) take PCM or Opus; Snapcast clients
//! ([`super::snapcast`]) take PCM, FLAC or Opus. Every coded piece of audio
//! still carries the exact time its first frame must be heard:
//!
//! - Opus codes whole 20 ms frames at 48 kHz, so the engine's blocks are
//!   resampled when needed and cut to size here. Decoded audio trails the
//!   encoder's input by its look-ahead (6.5 ms); each packet is stamped that
//!   much earlier, so a coded speaker stays in step with every other one.
//! - FLAC frames are at least 16 samples long; shorter pieces wait for the
//!   next block.
//!
//! What is held back at the end of a track goes out padded with silence
//! when the engine says the stream ends.

use opus_pure::{Application, OpusEncoder};
use serde::{Deserialize, Serialize};
use tracing::debug;

use super::net::frames_to_ns;
use crate::flac::{self, FlacEncoder};
use crate::resample::Resampler;
use crate::AudioBlock;

/// Opus is always coded and played at this rate.
pub const OPUS_RATE: u32 = 48_000;
/// 20 ms, the usual Opus frame.
pub const OPUS_FRAME: usize = 960;
/// Bits per second of one channel: about an eighth of 16-bit PCM.
pub const OPUS_BITRATE: i32 = 96_000;
/// Bytes one Opus packet may take, so it fits a network packet with headers.
const OPUS_MAX_BYTES: usize = 1_200;
/// Largest FLAC block, the limit of the FLAC subset at 48 kHz being 4608.
const FLAC_MAX_BLOCK: usize = 4_096;
/// A write this far from where the last one ended starts a new run.
const GAP_NS: i64 = 20_000_000;

/// How audio is coded on its way to a network speaker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SinkCodec {
    /// 16-bit PCM, uncompressed.
    #[default]
    Pcm,
    /// FLAC, lossless.
    Flac,
    /// Opus, lossy.
    Opus,
}

impl SinkCodec {
    pub const ALL: [SinkCodec; 3] = [SinkCodec::Pcm, SinkCodec::Flac, SinkCodec::Opus];

    pub fn name(self) -> &'static str {
        match self {
            SinkCodec::Pcm => "pcm",
            SinkCodec::Flac => "flac",
            SinkCodec::Opus => "opus",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|c| c.name().eq_ignore_ascii_case(name.trim()))
    }
}

impl std::fmt::Display for SinkCodec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// A sink's codec: what was chosen, what is sent, what could be chosen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CodecStatus {
    pub selected: SinkCodec,
    /// PCM instead of `selected` when the speaker cannot decode that.
    pub active: SinkCodec,
    /// What the speaker takes.
    pub available: Vec<SinkCodec>,
}

/// Codes one or two channels as Opus packets with exact presentation times.
pub(crate) struct OpusStream {
    encoder: OpusEncoder,
    rate: u32,
    channels: usize,
    /// Present when the engine does not run at [`OPUS_RATE`].
    resampler: Option<Resampler>,
    /// Frames written since the last reset, at `rate`...
    fed: u64,
    /// ...and frames coded since then, at [`OPUS_RATE`].
    coded: u64,
    /// Samples waiting for a whole packet, interleaved, at [`OPUS_RATE`].
    pending: Vec<f32>,
    /// When the last write ended.
    end_ns: i64,
    packet: Vec<u8>,
}

impl OpusStream {
    /// One channel.
    pub(crate) fn new(rate: u32) -> Self {
        Self::with_channels(rate, 1)
    }

    /// `channels` is 1, or 2 for left and right interleaved.
    pub(crate) fn with_channels(rate: u32, channels: usize) -> Self {
        let mut encoder = OpusEncoder::new(OPUS_RATE as i32, channels, Application::Audio)
            .expect("48 kHz mono and stereo are valid");
        encoder.bitrate_bps = OPUS_BITRATE * channels as i32;
        Self {
            encoder,
            rate,
            channels,
            resampler: (rate != OPUS_RATE).then(|| Resampler::new(rate, OPUS_RATE, channels)),
            fed: 0,
            coded: 0,
            pending: Vec::with_capacity(4 * OPUS_FRAME * channels),
            end_ns: 0,
            packet: vec![0; OPUS_MAX_BYTES],
        }
    }

    /// Forget everything: the next write starts a stream.
    pub(crate) fn reset(&mut self) {
        if self.fed == 0 {
            return;
        }
        let _ = self.encoder.reset_state();
        if let Some(r) = &mut self.resampler {
            r.reset();
        }
        self.pending.clear();
        self.fed = 0;
        self.coded = 0;
    }

    /// Take frames due from `pts_ns` on and pass every finished packet to
    /// `emit`, with the time its first decoded frame is due. Each packet
    /// holds [`OPUS_FRAME`] frames.
    pub(crate) fn push(&mut self, pts_ns: i64, samples: &[f32], emit: &mut dyn FnMut(i64, &[u8])) {
        if self.fed > 0 && (pts_ns - self.end_ns).abs() > GAP_NS {
            self.finish(emit);
        }
        let frames = (samples.len() / self.channels) as u64;
        // Times follow the newest write, so a timeline that is moved a
        // little (drift) moves the packets with it.
        let start_ns = pts_ns - frames_to_ns(self.fed, self.rate);
        let clamped = samples.iter().map(|s| s.clamp(-1.0, 1.0));
        match &mut self.resampler {
            Some(r) => {
                let n = self.channels;
                let out = r.process(&AudioBlock {
                    sample_rate: self.rate,
                    channels: (0..n)
                        .map(|c| clamped.clone().skip(c).step_by(n).collect())
                        .collect(),
                });
                interleave(&out, &mut self.pending);
            }
            None => self.pending.extend(clamped),
        }
        self.fed += frames;
        self.end_ns = pts_ns + frames_to_ns(frames, self.rate);
        self.code(start_ns, emit);
    }

    /// Send what is held back, padded with silence, and reset.
    pub(crate) fn finish(&mut self, emit: &mut dyn FnMut(i64, &[u8])) {
        if self.fed == 0 {
            return;
        }
        let start_ns = self.end_ns - frames_to_ns(self.fed, self.rate);
        if let Some(r) = &mut self.resampler {
            interleave(&r.flush(), &mut self.pending);
        }
        // The last input frames come out one look-ahead later.
        let frames = self.pending.len() / self.channels + self.encoder.lookahead();
        let len = frames.next_multiple_of(OPUS_FRAME) * self.channels;
        self.pending.resize(len, 0.0);
        self.code(start_ns, emit);
        self.reset();
    }

    /// Code every whole frame in `pending`; the stream began at `start_ns`.
    fn code(&mut self, start_ns: i64, emit: &mut dyn FnMut(i64, &[u8])) {
        let early = frames_to_ns(self.encoder.lookahead() as u64, OPUS_RATE);
        let mut used = 0;
        for frame in self.pending.chunks_exact(OPUS_FRAME * self.channels) {
            let pts = start_ns + frames_to_ns(self.coded, OPUS_RATE) - early;
            match self.encoder.encode(frame, OPUS_FRAME, &mut self.packet) {
                Ok(n) => emit(pts, &self.packet[..n]),
                Err(e) => debug!("Opus encoder: {e}"),
            }
            self.coded += OPUS_FRAME as u64;
            used += frame.len();
        }
        self.pending.drain(..used);
    }
}

fn interleave(block: &AudioBlock, out: &mut Vec<f32>) {
    for i in 0..block.frame_len() {
        out.extend(block.channels.iter().map(|ch| ch[i]));
    }
}

/// The header of a mono 16-bit FLAC stream from [`FlacStream`].
pub(crate) fn flac_header(rate: u32) -> [u8; 42] {
    flac::stream_header(rate, 1, 16, flac::MIN_BLOCK as u16, FLAC_MAX_BLOCK as u16)
}

/// Codes one channel as 16-bit FLAC frames with presentation times.
pub(crate) struct FlacStream {
    encoder: FlacEncoder,
    rate: u32,
    pending: Vec<i32>,
    /// When the last write ended.
    end_ns: i64,
}

impl FlacStream {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            encoder: FlacEncoder::new(rate, 1, 16),
            rate,
            pending: Vec::new(),
            end_ns: 0,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new(self.rate);
    }

    /// Take frames due from `pts_ns` on; `emit` gets each FLAC frame and
    /// when it is due.
    pub(crate) fn push(&mut self, pts_ns: i64, samples: &[f32], emit: &mut dyn FnMut(i64, &[u8])) {
        if !self.pending.is_empty() && (pts_ns - self.end_ns).abs() > GAP_NS {
            self.finish(emit);
        }
        let mut pts = pts_ns - frames_to_ns(self.pending.len() as u64, self.rate);
        self.pending.extend(
            samples
                .iter()
                .map(|&s| i32::from(crate::speaker_proto::to_l16(s))),
        );
        self.end_ns = pts_ns + frames_to_ns(samples.len() as u64, self.rate);
        while self.pending.len() >= flac::MIN_BLOCK {
            let n = self.pending.len().min(FLAC_MAX_BLOCK);
            emit(pts, &self.encoder.encode_frame(&self.pending[..n]));
            pts += frames_to_ns(n as u64, self.rate);
            self.pending.drain(..n);
        }
    }

    /// Send what is held back, padded with silence.
    pub(crate) fn finish(&mut self, emit: &mut dyn FnMut(i64, &[u8])) {
        if self.pending.is_empty() {
            return;
        }
        let pts = self.end_ns - frames_to_ns(self.pending.len() as u64, self.rate);
        self.pending.resize(flac::MIN_BLOCK, 0);
        emit(pts, &self.encoder.encode_frame(&self.pending));
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus_pure::OpusDecoder;

    fn tone(rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| 0.5 * (std::f32::consts::TAU * 440.0 * i as f32 / rate as f32).sin())
            .collect()
    }

    /// Code `input` in blocks of `block` from time `t0`, then decode: the
    /// audio on a 48 kHz grid whose first frame is due at the first
    /// packet's time.
    fn round_trip(rate: u32, block: usize, t0: i64, input: &[f32]) -> (i64, Vec<f32>) {
        let mut s = OpusStream::new(rate);
        let mut packets: Vec<(i64, Vec<u8>)> = Vec::new();
        let mut emit = |pts: i64, p: &[u8]| packets.push((pts, p.to_vec()));
        for (i, b) in input.chunks(block).enumerate() {
            s.push(t0 + frames_to_ns((i * block) as u64, rate), b, &mut emit);
        }
        s.finish(&mut emit);
        let mut d = OpusDecoder::new(OPUS_RATE as i32, 1).unwrap();
        let mut out = Vec::new();
        let first = packets[0].0;
        for (i, (pts, p)) in packets.iter().enumerate() {
            let due = first + frames_to_ns((i * OPUS_FRAME) as u64, OPUS_RATE);
            assert!((pts - due).abs() <= 2, "packet {i} at {pts}, not {due}");
            let mut pcm = vec![0.0; OPUS_FRAME];
            assert_eq!(d.decode(p, OPUS_FRAME, &mut pcm).unwrap(), OPUS_FRAME);
            out.extend(pcm);
        }
        (first, out)
    }

    #[test]
    fn test_opus_audio_is_due_when_the_input_was() {
        // Odd block sizes, 48 kHz and a rate that needs resampling.
        for (rate, block) in [(48_000, 1024), (44_100, 1024), (96_000, 333)] {
            let input = tone(rate, rate as usize / 2);
            let t0 = 7_000_000_000;
            let (first, out) = round_trip(rate, block, t0, &input);
            // Where the input's first frame is in the output.
            let skip = ((t0 - first) as f64 * 48e3 / 1e9).round() as usize;
            assert_eq!(skip, 312, "look-ahead");
            let reference = tone(OPUS_RATE, OPUS_RATE as usize / 2);
            assert!(out.len() >= skip + reference.len(), "the end is there");
            let (mut err, mut sig) = (0.0f64, 0.0f64);
            for (i, r) in reference.iter().enumerate().skip(4_800) {
                if i + 480 > reference.len() {
                    break; // the resampler rings where the tone stops
                }
                err += f64::from(out[skip + i] - r).powi(2);
                sig += f64::from(*r).powi(2);
            }
            let snr = 10.0 * (sig / err).log10();
            // One 48 kHz sample of delay alone would leave 25 dB.
            assert!(snr > 30.0, "{rate} Hz: {snr:.1} dB");
        }
    }

    #[test]
    fn test_stereo_opus_keeps_the_sides_apart() {
        for rate in [48_000, 44_100] {
            let input: Vec<f32> = tone(rate, rate as usize / 4)
                .into_iter()
                .flat_map(|x| [x, 0.0])
                .collect();
            let mut s = OpusStream::with_channels(rate, 2);
            let mut packets: Vec<(i64, Vec<u8>)> = Vec::new();
            let mut emit = |pts: i64, p: &[u8]| packets.push((pts, p.to_vec()));
            for (i, b) in input.chunks(2 * 1024).enumerate() {
                s.push(frames_to_ns(i as u64 * 1024, rate), b, &mut emit);
            }
            s.finish(&mut emit);
            assert!((packets[0].0 + 6_500_000).abs() <= 1, "look-ahead");
            assert_eq!(packets.len(), 13, "250 ms and the look-ahead");
            let mut d = OpusDecoder::new(OPUS_RATE as i32, 2).unwrap();
            let (mut left, mut right) = (0.0f32, 0.0f32);
            for (_, p) in &packets {
                let mut pcm = vec![0.0; 2 * OPUS_FRAME];
                assert_eq!(d.decode(p, OPUS_FRAME, &mut pcm).unwrap(), OPUS_FRAME);
                for f in pcm.as_chunks::<2>().0 {
                    left = left.max(f[0].abs());
                    right = right.max(f[1].abs());
                }
            }
            assert!(left > 0.4 && right < 0.05, "{rate} Hz: {left} {right}");
        }
    }

    #[test]
    fn test_a_gap_ends_the_run() {
        let mut s = OpusStream::new(OPUS_RATE);
        let mut pts = Vec::new();
        let early = 312 * 1_000_000_000 / 48_000;
        s.push(0, &tone(OPUS_RATE, 1000), &mut |t, _| pts.push(t));
        assert_eq!(pts, [-early]);
        // 40 frames wait; audio one second later must not drag them along.
        s.push(1_000_000_000, &tone(OPUS_RATE, 960), &mut |t, _| {
            pts.push(t)
        });
        assert_eq!(pts, [-early, 20_000_000 - early, 1_000_000_000 - early]);
        s.reset();
        s.finish(&mut |_, _| panic!("nothing is held after a reset"));
    }

    #[test]
    fn test_flac_holds_short_pieces() {
        let mut s = FlacStream::new(48_000);
        let mut pts = Vec::new();
        s.push(0, &[0.1; 10], &mut |t, _| pts.push(t));
        assert!(pts.is_empty());
        s.push(frames_to_ns(10, 48_000), &[0.1; 5000], &mut |t, _| {
            pts.push(t)
        });
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0], 0);
        assert!((pts[1] - frames_to_ns(4096, 48_000)).abs() <= 1);
        s.push(1_000_000_000, &[0.1; 3], &mut |_, _| panic!("too short"));
        s.finish(&mut |t, _| pts.push(t));
        assert_eq!(pts[2], 1_000_000_000);
    }

    #[test]
    fn test_codec_names() {
        for c in SinkCodec::ALL {
            assert_eq!(SinkCodec::from_name(c.name()), Some(c));
            assert_eq!(
                serde_json::to_value(c).unwrap(),
                serde_json::json!(c.name())
            );
        }
        assert_eq!(SinkCodec::from_name(" OPUS "), Some(SinkCodec::Opus));
        assert_eq!(SinkCodec::from_name("mp3"), None);
    }
}
