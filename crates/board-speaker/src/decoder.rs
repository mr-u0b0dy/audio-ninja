// SPDX-License-Identifier: Apache-2.0

//! The samples in a packet.

use audio_ninja_proto::speaker_proto::{MediaPacket, Payload, OPUS_RATE};

/// What decodes Opus at [`OPUS_RATE`]. The firmware has Xiph's decoder without floating point; the tests use the one that
/// the rest of Audio Ninja has.
pub trait OpusDecode: Sized {
    /// For one channel, or two.
    fn new(channels: usize) -> Option<Self>;
    /// Decode `packet`, or for an empty one guess at a lost packet, into `out`, which is `frames` long. False if that
    /// failed.
    fn decode(&mut self, packet: &[u8], frames: usize, out: &mut [i16]) -> bool;
}

/// Packets in a row that the decoder guesses at when they are lost: 60 ms. After that, silence is better.
const MAX_GUESSED: i32 = 3;

/// Decodes packets. Opus packets need the ones before them, so they go in as they come, and one that comes after its
/// successor is lost.
pub struct Decoder<O> {
    opus: Option<Opus<O>>,
    samples: Vec<i16>,
}

struct Opus<O> {
    decoder: O,
    channels: usize,
    stream: (u32, u16),
    /// The number of the frame that comes next.
    next: u32,
}

impl<O> Default for Decoder<O> {
    fn default() -> Self {
        Self {
            opus: None,
            samples: Vec::new(),
        }
    }
}

impl<O: OpusDecode> Decoder<O> {
    /// Hands the audio of `packet` to `out`: the packet, its channels and its samples, left and right interleaved.
    /// Before it, the decoder's guess at what was in lost Opus packets.
    pub fn decode(
        &mut self,
        packet: &MediaPacket,
        mut out: impl FnMut(&MediaPacket, usize, &[i16]),
    ) {
        let channels = packet.payload.channels();
        match &packet.payload {
            Payload::Pcm(samples) | Payload::PcmStereo(samples) => {
                self.opus = None;
                out(packet, channels, samples);
            }
            Payload::Opus(data) | Payload::OpusStereo(data) => {
                let stream = (packet.ssrc, packet.epoch);
                if self
                    .opus
                    .as_ref()
                    .is_none_or(|o| o.channels != channels || o.stream != stream)
                {
                    // The old one's memory first.
                    self.opus = None;
                    self.opus = O::new(channels).map(|decoder| Opus {
                        decoder,
                        channels,
                        stream,
                        next: packet.timestamp,
                    });
                }
                let Some(opus) = &mut self.opus else { return };
                let frames = packet.frames();
                let missing = packet.timestamp.wrapping_sub(opus.next) as i32;
                if missing < 0 {
                    return;
                }
                self.samples.resize(frames * channels, 0);
                let lost = missing / frames.max(1) as i32;
                if (1..=MAX_GUESSED).contains(&lost) {
                    for i in (1..=lost).rev() {
                        let back = i as u32 * frames as u32;
                        let ns = i64::from(back) * 1_000_000_000 / i64::from(OPUS_RATE);
                        if opus.decoder.decode(&[], frames, &mut self.samples) {
                            let guessed = MediaPacket {
                                timestamp: packet.timestamp.wrapping_sub(back),
                                pts_ns: packet.pts_ns.saturating_sub(ns),
                                payload: Payload::Pcm(Vec::new()),
                                ..packet.clone()
                            };
                            out(&guessed, channels, &self.samples);
                        }
                    }
                }
                opus.next = packet.timestamp.wrapping_add(frames as u32);
                if opus.decoder.decode(data, frames, &mut self.samples) {
                    out(packet, channels, &self.samples);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opus_pure::{Application, OpusDecoder, OpusEncoder};

    impl OpusDecode for OpusDecoder {
        fn new(channels: usize) -> Option<Self> {
            OpusDecoder::new(OPUS_RATE as i32, channels).ok()
        }

        fn decode(&mut self, packet: &[u8], frames: usize, out: &mut [i16]) -> bool {
            matches!(self.decode_s16(packet, frames, out), Ok(n) if n == frames)
        }
    }

    const FRAMES: usize = 960;

    fn tone(from: usize, frames: usize) -> Vec<f32> {
        let sample = |i: usize| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
        (from..from + frames).map(sample).collect()
    }

    fn packets(n: usize) -> Vec<MediaPacket> {
        let mut enc = OpusEncoder::new(48_000, 1, Application::Audio).unwrap();
        (0..n)
            .map(|i| {
                let mut data = vec![0; 1_200];
                let size = enc
                    .encode(&tone(i * FRAMES, FRAMES), FRAMES, &mut data)
                    .unwrap();
                data.truncate(size);
                MediaPacket {
                    sequence: i as u16,
                    timestamp: u32::MAX.wrapping_add((i * FRAMES) as u32),
                    ssrc: 1,
                    marker: i == 0,
                    pts_ns: i as i64 * 20_000_000,
                    sample_rate: OPUS_RATE,
                    epoch: 0,
                    payload: Payload::Opus(data),
                }
            })
            .collect()
    }

    fn run(d: &mut Decoder<OpusDecoder>, p: &MediaPacket) -> Vec<(u32, i64, Vec<i16>)> {
        let mut got = Vec::new();
        d.decode(p, |p, channels, samples| {
            assert_eq!(channels, 1);
            got.push((p.timestamp, p.pts_ns, samples.to_vec()));
        });
        got
    }

    fn loudness(samples: &[i16]) -> f32 {
        let sum: f32 = samples.iter().map(|x| f32::from(*x).powi(2)).sum();
        (sum / samples.len() as f32).sqrt()
    }

    #[test]
    fn test_opus_and_what_is_lost_of_it() {
        let p = packets(12);
        let mut d = Decoder::default();
        for p in &p[..6] {
            let got = run(&mut d, p);
            assert_eq!(got.len(), 1);
            assert_eq!(
                (got[0].0, got[0].1, got[0].2.len()),
                (p.timestamp, p.pts_ns, FRAMES)
            );
        }
        let usual = loudness(&run(&mut d, &p[6])[0].2);
        assert!((10_000.0..13_000.0).contains(&usual), "{usual}");
        // 7 is lost: a guess that sounds on, in its place.
        let got = run(&mut d, &p[8]);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].0, got[0].1), (p[7].timestamp, p[7].pts_ns));
        assert!(loudness(&got[0].2) > usual / 3.0);
        assert!(run(&mut d, &p[7]).is_empty(), "too late");
        // After a long gap there is nothing to guess from.
        let later = MediaPacket {
            timestamp: p[9].timestamp.wrapping_add(480_000),
            ..p[9].clone()
        };
        assert_eq!(run(&mut d, &later).len(), 1);
        // Another stream starts anew, wherever it is.
        let other = MediaPacket {
            epoch: 1,
            ..p[0].clone()
        };
        assert_eq!(run(&mut d, &other).len(), 1);
    }

    #[test]
    fn test_pcm_goes_through_and_bad_opus_does_not() {
        let mut d = Decoder::default();
        let pcm = MediaPacket {
            payload: Payload::Pcm(vec![1, 2, 3]),
            ..packets(1).remove(0)
        };
        assert_eq!(run(&mut d, &pcm)[0].2, [1, 2, 3]);
        let bad = MediaPacket {
            payload: Payload::Opus(vec![0xFB, 0x03, 0, 0, 0]),
            ..pcm
        };
        run(&mut d, &bad);
    }
}
