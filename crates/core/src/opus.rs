// SPDX-License-Identifier: Apache-2.0

//! Opus decoding for symphonia.
//!
//! symphonia demuxes Ogg Opus but has no Opus decoder. [`OpusDecoder`]
//! wraps the pure-Rust `opus-pure` crate (a port of libopus, BSD-3-Clause,
//! no C code)
//! behind symphonia's [`AudioDecoder`] trait, so [`crate::codecs::registry`] can
//! hand it to [`crate::decode::FileDecoder`] and the network stream reader.
//!
//! Written from RFC 7845 (Ogg encapsulation, `OpusHead`): mapping family 0
//! (mono, stereo) and family 1 (up to 8 channels in Vorbis order, re-ordered
//! here to symphonia's channel order). The header's pre-skip is dropped from
//! the start of the stream and its output gain is applied.
//!
//! Multistream packets (family 1) are split here, from RFC 6716 Appendix B
//! (self-delimiting framing), and each stream is decoded on its own, so the
//! header's own channel mapping is used rather than a fixed surround one.

use opus_pure::OpusDecoder as Mono;
use symphonia::core::audio::{
    AsGenericAudioBufferRef, AudioBuffer, AudioMut, AudioSpec, Channels, GenericAudioBufferRef,
    Position,
};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{
    AudioCodecParameters, AudioDecoder, AudioDecoderOptions, FinalizeResult,
};
use symphonia::core::codecs::registry::{RegisterableAudioDecoder, SupportedAudioCodec};
use symphonia::core::codecs::CodecInfo;
use symphonia::core::errors::{decode_error, unsupported_error, Result};
use symphonia::core::packet::PacketRef;

/// Opus always decodes at 48 kHz.
const OPUS_RATE: u32 = 48_000;
/// Longest Opus packet: 120 ms at 48 kHz.
const MAX_FRAME: usize = 5_760;

const OPUS: SupportedAudioCodec = SupportedAudioCodec {
    id: CODEC_ID_OPUS,
    info: CodecInfo {
        short_name: "opus",
        long_name: "Opus",
        profiles: &[],
    },
};

enum Inner {
    Single(Box<Mono>),
    Multi(Multistream),
}

/// One decoder per elementary stream (RFC 7845 §5.1.1).
struct Multistream {
    decoders: Vec<Mono>,
    coupled: usize,
    mapping: Vec<u8>,
    /// Decoded samples per stream, interleaved by the stream's channels.
    pcm: Vec<Vec<f32>>,
}

impl Multistream {
    fn new(head: &OpusHead) -> Option<Self> {
        if head.streams == 0 || head.coupled > head.streams {
            return None;
        }
        let decoders = (0..head.streams)
            .map(|i| Mono::new(OPUS_RATE as i32, if i < head.coupled { 2 } else { 1 }).ok())
            .collect::<Option<Vec<_>>>()?;
        let slots = head.streams + head.coupled;
        if head
            .mapping
            .iter()
            .any(|&m| m != 255 && m as usize >= slots)
        {
            return None;
        }
        Some(Self {
            pcm: (0..head.streams)
                .map(|i| vec![0.0; MAX_FRAME * if i < head.coupled { 2 } else { 1 }])
                .collect(),
            decoders,
            coupled: head.coupled,
            mapping: head.mapping.clone(),
        })
    }

    fn reset(&mut self) {
        for d in &mut self.decoders {
            let _ = d.reset_state();
        }
    }

    /// Decode into `out` (interleaved, Vorbis order); frames per channel.
    fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Option<usize> {
        let parts = split_multistream(packet, self.decoders.len())?;
        let mut frames = None;
        for ((d, part), pcm) in self.decoders.iter_mut().zip(&parts).zip(&mut self.pcm) {
            let n = d.decode(part, MAX_FRAME, pcm).ok()?;
            if *frames.get_or_insert(n) != n {
                return None;
            }
        }
        let frames = frames?.min(MAX_FRAME);
        let channels = self.mapping.len();
        for (ch, &slot) in self.mapping.iter().enumerate() {
            let slot = slot as usize;
            let (stream, sub, width) = if slot == 255 {
                (usize::MAX, 0, 1)
            } else if slot < 2 * self.coupled {
                (slot / 2, slot % 2, 2)
            } else {
                (self.coupled + slot - 2 * self.coupled, 0, 1)
            };
            for i in 0..frames {
                out[i * channels + ch] = self.pcm.get(stream).map_or(0.0, |p| p[i * width + sub]);
            }
        }
        Some(frames)
    }
}

/// A 1–2 byte Opus frame length (RFC 6716 §3.2.1): value and bytes used.
fn read_len(data: &[u8]) -> Option<(usize, usize)> {
    let b0 = *data.first()? as usize;
    if b0 < 252 {
        Some((b0, 1))
    } else {
        Some((b0 + 4 * *data.get(1)? as usize, 2))
    }
}

/// Split a multistream packet into `streams` ordinary Opus packets. All but
/// the last use self-delimiting framing (RFC 6716 Appendix B): one extra
/// length after the TOC (and frame-count byte, padding length and the
/// ordinary lengths), which is dropped from the packet handed on.
pub fn split_multistream(packet: &[u8], streams: usize) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::with_capacity(streams);
    let mut rest = packet;
    for _ in 1..streams {
        let (part, used) = self_delimited(rest)?;
        out.push(part);
        rest = &rest[used..];
    }
    out.push(rest.to_vec());
    Some(out)
}

/// One self-delimited packet at the start of `data`: the ordinary packet
/// and the bytes it took.
fn self_delimited(data: &[u8]) -> Option<(Vec<u8>, usize)> {
    let toc = *data.first()?;
    let mut pos = 1;
    // The ordinary packet's header, without the self-delimiting length.
    let mut header = vec![toc];
    let payload = match toc & 3 {
        0 => {
            let (n, l) = read_len(&data[pos..])?;
            pos += l;
            n
        }
        1 => {
            let (n, l) = read_len(&data[pos..])?;
            pos += l;
            2 * n
        }
        2 => {
            let (n1, l1) = read_len(&data[pos..])?;
            header.extend_from_slice(&data[pos..pos + l1]);
            pos += l1;
            let (n2, l2) = read_len(&data[pos..])?;
            pos += l2;
            n1 + n2
        }
        _ => {
            let count = *data.get(pos)?;
            header.push(count);
            pos += 1;
            let frames = (count & 0x3f) as usize;
            let vbr = count & 0x80 != 0;
            let mut padding = 0;
            if count & 0x40 != 0 {
                loop {
                    let b = *data.get(pos)?;
                    header.push(b);
                    pos += 1;
                    padding += if b == 255 { 254 } else { b as usize };
                    if b != 255 {
                        break;
                    }
                }
            }
            if frames == 0 {
                return None;
            }
            if vbr {
                let mut sum = 0;
                for _ in 1..frames {
                    let (n, l) = read_len(&data[pos..])?;
                    header.extend_from_slice(&data[pos..pos + l]);
                    pos += l;
                    sum += n;
                }
                let (last, l) = read_len(&data[pos..])?;
                pos += l;
                sum + last + padding
            } else {
                let (n, l) = read_len(&data[pos..])?;
                pos += l;
                frames * n + padding
            }
        }
    };
    let body = data.get(pos..pos + payload)?;
    header.extend_from_slice(body);
    Some((header, pos + payload))
}

/// The parsed `OpusHead` (RFC 7845 §5.1).
#[derive(Debug, Clone, PartialEq)]
pub struct OpusHead {
    pub channels: usize,
    pub pre_skip: u16,
    /// Output gain, Q7.8 dB.
    pub gain: i16,
    pub mapping_family: u8,
    pub streams: usize,
    pub coupled: usize,
    pub mapping: Vec<u8>,
}

impl OpusHead {
    pub fn parse(buf: &[u8]) -> Option<Self> {
        if buf.len() < 19 || &buf[..8] != b"OpusHead" {
            return None;
        }
        let channels = buf[9] as usize;
        let pre_skip = u16::from_le_bytes([buf[10], buf[11]]);
        let gain = i16::from_le_bytes([buf[16], buf[17]]);
        let mapping_family = buf[18];
        if channels == 0 {
            return None;
        }
        let (streams, coupled, mapping) = if mapping_family == 0 {
            if channels > 2 {
                return None;
            }
            (1, channels - 1, (0..channels as u8).collect())
        } else {
            let streams = *buf.get(19)? as usize;
            let coupled = *buf.get(20)? as usize;
            let mapping = buf.get(21..21 + channels)?.to_vec();
            (streams, coupled, mapping)
        };
        Some(Self {
            channels,
            pre_skip,
            gain,
            mapping_family,
            streams,
            coupled,
            mapping,
        })
    }
}

/// Vorbis channel order for 1–8 channels (RFC 7845 §5.1.1.2).
fn vorbis_order(count: usize) -> Option<Vec<Position>> {
    use Position as C;
    Some(match count {
        1 => vec![C::FRONT_LEFT],
        2 => vec![C::FRONT_LEFT, C::FRONT_RIGHT],
        3 => vec![C::FRONT_LEFT, C::FRONT_CENTER, C::FRONT_RIGHT],
        4 => vec![C::FRONT_LEFT, C::FRONT_RIGHT, C::REAR_LEFT, C::REAR_RIGHT],
        5 => vec![
            C::FRONT_LEFT,
            C::FRONT_CENTER,
            C::FRONT_RIGHT,
            C::REAR_LEFT,
            C::REAR_RIGHT,
        ],
        6 => vec![
            C::FRONT_LEFT,
            C::FRONT_CENTER,
            C::FRONT_RIGHT,
            C::REAR_LEFT,
            C::REAR_RIGHT,
            C::LFE1,
        ],
        7 => vec![
            C::FRONT_LEFT,
            C::FRONT_CENTER,
            C::FRONT_RIGHT,
            C::SIDE_LEFT,
            C::SIDE_RIGHT,
            C::REAR_CENTER,
            C::LFE1,
        ],
        8 => vec![
            C::FRONT_LEFT,
            C::FRONT_CENTER,
            C::FRONT_RIGHT,
            C::SIDE_LEFT,
            C::SIDE_RIGHT,
            C::REAR_LEFT,
            C::REAR_RIGHT,
            C::LFE1,
        ],
        _ => return None,
    })
}

/// Opus decoder for symphonia's [`AudioDecoder`] trait.
pub struct OpusDecoder {
    params: AudioCodecParameters,
    inner: Inner,
    channels: usize,
    /// For each output channel (symphonia order), the decoded channel
    /// (Vorbis order) it comes from.
    order: Vec<usize>,
    gain: f32,
    /// Pre-skip frames still to drop.
    skip: usize,
    /// Drop the padding at the end of the stream.
    gapless: bool,
    scratch: Vec<f32>,
    buf: AudioBuffer<f32>,
}

impl OpusDecoder {
    fn try_new(params: &AudioCodecParameters, options: &AudioDecoderOptions) -> Result<Self> {
        let head = params
            .extra_data
            .as_deref()
            .and_then(OpusHead::parse)
            .ok_or(symphonia::core::errors::Error::Unsupported(
                "opus: missing or invalid OpusHead",
            ))?;
        let order_in = vorbis_order(head.channels).ok_or(
            symphonia::core::errors::Error::Unsupported("opus: more than 8 channels"),
        )?;
        let channels = order_in.iter().fold(Position::empty(), |acc, c| acc | *c);
        let order = channels
            .iter()
            .map(|c| order_in.iter().position(|o| *o == c).unwrap_or(0))
            .collect();

        let inner = if head.mapping_family == 0 {
            Inner::Single(Box::new(
                Mono::new(OPUS_RATE as i32, head.channels)
                    .map_err(|_| symphonia::core::errors::Error::Unsupported("opus: decoder"))?,
            ))
        } else if head.mapping_family == 1 {
            Inner::Multi(Multistream::new(&head).ok_or(
                symphonia::core::errors::Error::Unsupported("opus: invalid stream mapping"),
            )?)
        } else {
            return unsupported_error("opus: unsupported channel mapping family");
        };

        let channels = Channels::Positioned(channels);
        let mut params = params.clone();
        params
            .with_sample_rate(OPUS_RATE)
            .with_channels(channels.clone());
        Ok(Self {
            params,
            inner,
            channels: head.channels,
            order,
            gain: 10f32.powf(head.gain as f32 / 256.0 / 20.0),
            skip: head.pre_skip as usize,
            gapless: options.gapless,
            scratch: vec![0.0; MAX_FRAME * head.channels],
            buf: AudioBuffer::new(AudioSpec::new(OPUS_RATE, channels), MAX_FRAME),
        })
    }
}

impl RegisterableAudioDecoder for OpusDecoder {
    fn try_registry_new(
        params: &AudioCodecParameters,
        options: &AudioDecoderOptions,
    ) -> Result<Box<dyn AudioDecoder>> {
        Ok(Box::new(Self::try_new(params, options)?))
    }

    fn supported_codecs() -> &'static [SupportedAudioCodec] {
        &[OPUS]
    }
}

impl AudioDecoder for OpusDecoder {
    fn codec_info(&self) -> &CodecInfo {
        &OPUS.info
    }

    fn reset(&mut self) {
        match &mut self.inner {
            Inner::Single(d) => {
                let _ = d.reset_state();
            }
            Inner::Multi(d) => d.reset(),
        }
        self.skip = 0;
    }

    fn codec_params(&self) -> &AudioCodecParameters {
        &self.params
    }

    fn decode_ref(&mut self, packet: &PacketRef<'_>) -> Result<GenericAudioBufferRef<'_>> {
        self.buf.clear();
        let decoded = match &mut self.inner {
            Inner::Single(d) => d.decode(packet.data, MAX_FRAME, &mut self.scratch).ok(),
            Inner::Multi(d) => d.decode(packet.data, &mut self.scratch),
        };
        let frames = match decoded {
            Some(n) => n.min(MAX_FRAME),
            None => return decode_error("opus: invalid packet"),
        };
        let skip = self.skip.min(frames);
        self.skip -= skip;
        let padding = if self.gapless {
            packet.trim_end.get() as usize
        } else {
            0
        };
        let out = (frames - skip).saturating_sub(padding);

        self.buf.resize_with_silence(out);
        let ch = self.channels;
        for (dst_ch, &src_ch) in self.order.iter().enumerate() {
            let Some(dst) = self.buf.plane_mut(dst_ch) else {
                continue;
            };
            for (i, d) in dst.iter_mut().enumerate() {
                *d = self.scratch[(skip + i) * ch + src_ch] * self.gain;
            }
        }
        Ok(self.buf.as_generic_audio_buffer_ref())
    }

    fn finalize(&mut self) -> FinalizeResult {
        FinalizeResult::default()
    }

    fn last_decoded(&self) -> GenericAudioBufferRef<'_> {
        self.buf.as_generic_audio_buffer_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(channels: u8, family: u8, extra: &[u8]) -> Vec<u8> {
        let mut h = b"OpusHead".to_vec();
        h.push(1);
        h.push(channels);
        h.extend_from_slice(&312u16.to_le_bytes());
        h.extend_from_slice(&48_000u32.to_le_bytes());
        h.extend_from_slice(&256i16.to_le_bytes());
        h.push(family);
        h.extend_from_slice(extra);
        h
    }

    #[test]
    fn parses_family_zero_and_one() {
        let h = OpusHead::parse(&head(2, 0, &[])).unwrap();
        assert_eq!((h.channels, h.pre_skip, h.gain), (2, 312, 256));
        assert_eq!((h.streams, h.coupled), (1, 1));

        let h = OpusHead::parse(&head(6, 1, &[4, 2, 0, 4, 1, 2, 3, 5])).unwrap();
        assert_eq!((h.streams, h.coupled), (4, 2));
        assert_eq!(h.mapping, vec![0, 4, 1, 2, 3, 5]);
    }

    #[test]
    fn rejects_bad_heads() {
        assert!(OpusHead::parse(b"OpusTags").is_none());
        assert!(OpusHead::parse(&head(3, 0, &[])).is_none());
        assert!(OpusHead::parse(&head(6, 1, &[4, 2, 0])).is_none());
    }

    #[test]
    fn splits_self_delimited_packets() {
        // Code 0, 3-byte frame, then a last stream in ordinary framing.
        let p = [0x00, 3, 1, 2, 3, 0x08, 9, 9];
        let parts = split_multistream(&p, 2).unwrap();
        assert_eq!(parts, vec![vec![0x00, 1, 2, 3], vec![0x08, 9, 9]]);

        // Code 1: two 2-byte frames.
        let parts = split_multistream(&[0x01, 2, 1, 2, 3, 4, 0x00], 2).unwrap();
        assert_eq!(parts[0], vec![0x01, 1, 2, 3, 4]);

        // Code 2: N1 = 1 kept, N2 = 2 dropped.
        let parts = split_multistream(&[0x02, 1, 2, 7, 8, 9, 0x00], 2).unwrap();
        assert_eq!(parts[0], vec![0x02, 1, 7, 8, 9]);

        // Code 3 VBR, 2 frames, 1 byte padding: N1 = 1 kept, N2 = 2 dropped.
        let p = [0x03, 0x80 | 0x40 | 2, 1, 1, 2, 5, 6, 7, 0, 0x00];
        let parts = split_multistream(&p, 2).unwrap();
        assert_eq!(parts[0], vec![0x03, 0xC2, 1, 1, 5, 6, 7, 0]);

        // Code 3 CBR, 2 frames of 1 byte.
        let parts = split_multistream(&[0x03, 2, 1, 5, 6, 0x00], 2).unwrap();
        assert_eq!(parts[0], vec![0x03, 2, 5, 6]);

        // Truncated.
        assert!(split_multistream(&[0x00, 5, 1], 2).is_none());
    }

    #[test]
    fn vorbis_order_maps_to_symphonia_order() {
        let order = vorbis_order(6).unwrap();
        let mask = order.iter().fold(Position::empty(), |a, c| a | *c);
        let mapped: Vec<usize> = mask
            .iter()
            .map(|c| order.iter().position(|o| *o == c).unwrap())
            .collect();
        // symphonia: FL FR FC LFE RL RR; Vorbis: FL FC FR RL RR LFE.
        assert_eq!(mapped, vec![0, 2, 1, 5, 3, 4]);
    }
}
