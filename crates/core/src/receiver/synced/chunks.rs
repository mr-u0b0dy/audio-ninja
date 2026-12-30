// SPDX-License-Identifier: Apache-2.0

//! Decoding chunks on their own: PCM, FLAC (through symphonia) or Opus.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::default::formats::FlacReader;

/// Rates and channel counts taken from a server.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
pub const MAX_CHANNELS: usize = 8;
/// The longest chunk that is decoded, seconds. Silence packs very well, so
/// a small chunk could otherwise claim hours.
const MAX_SECONDS: usize = 2;
/// Opus always decodes at 48 kHz.
pub const OPUS_RATE: u32 = 48_000;
/// Longest Opus packet: 120 ms at 48 kHz.
const OPUS_MAX_FRAMES: usize = 5_760;
/// `fLaC` and a STREAMINFO block.
pub const FLAC_HEADER_LEN: usize = 42;

/// How PCM samples are laid out, little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PcmLayout {
    I16,
    /// 24 bits in 3 bytes.
    I24,
    /// 24 bits in the low end of 4 bytes.
    I24In32,
    I32,
}

impl PcmLayout {
    fn bytes(self) -> usize {
        match self {
            PcmLayout::I16 => 2,
            PcmLayout::I24 => 3,
            PcmLayout::I24In32 | PcmLayout::I32 => 4,
        }
    }

    fn sample(self, b: &[u8]) -> f32 {
        match (self, b) {
            (PcmLayout::I16, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32_768.0,
            (PcmLayout::I24, &[a, b, c]) | (PcmLayout::I24In32, &[a, b, c, _]) => {
                (i32::from_le_bytes([0, a, b, c]) >> 8) as f32 / 8_388_608.0
            }
            (PcmLayout::I32, &[a, b, c, d]) => {
                (f64::from(i32::from_le_bytes([a, b, c, d])) / 2_147_483_648.0) as f32
            }
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Pcm(PcmLayout),
    /// With the stream's header: see [`flac_header`].
    Flac([u8; FLAC_HEADER_LEN]),
    Opus,
}

/// What a stream's chunks hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamFormat {
    pub codec: Codec,
    pub rate: u32,
    pub channels: usize,
}

impl StreamFormat {
    pub fn check(self) -> Result<Self, String> {
        let max = match self.codec {
            Codec::Opus => 2,
            _ => MAX_CHANNELS,
        };
        if !(1..=max).contains(&self.channels) {
            return Err(format!("{} channels", self.channels));
        }
        if !RATES.contains(&self.rate) || (self.codec == Codec::Opus && self.rate != OPUS_RATE) {
            return Err(format!("{} Hz", self.rate));
        }
        Ok(self)
    }
}

/// What a FLAC stream header says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlacInfo {
    /// The header as it is given to the decoder: STREAMINFO as the only
    /// metadata, without what it says about the whole stream (its length,
    /// frame sizes and checksum), which means nothing for one chunk.
    pub header: [u8; FLAC_HEADER_LEN],
    pub rate: u32,
    pub channels: usize,
    pub bits: u32,
}

/// Read `fLaC` and the STREAMINFO block that must follow it.
pub fn flac_header(b: &[u8]) -> Option<FlacInfo> {
    let mut header: [u8; FLAC_HEADER_LEN] = b.get(..FLAC_HEADER_LEN)?.try_into().ok()?;
    if &header[..4] != b"fLaC" || header[4] & 0x7f != 0 || header[5..8] != [0, 0, 34] {
        return None;
    }
    let fields = u32::from_be_bytes(header[18..22].try_into().ok()?);
    header[4] = 0x80;
    header[12..18].fill(0);
    header[21] &= 0xf0;
    header[22..].fill(0);
    Some(FlacInfo {
        header,
        rate: fields >> 12,
        channels: (fields >> 9 & 7) as usize + 1,
        bits: (fields >> 4 & 31) + 1,
    })
}

/// Decodes a stream's chunks, in order.
pub struct ChunkDecoder {
    format: StreamFormat,
    flac: Option<Box<dyn AudioDecoder>>,
    opus: Option<Box<opus_pure::OpusDecoder>>,
    /// The last chunk, interleaved.
    out: Vec<f32>,
    /// The last FLAC frame, interleaved.
    frame: Vec<f32>,
}

impl ChunkDecoder {
    pub fn new(format: StreamFormat) -> Result<Self, String> {
        let format = format.check()?;
        let opus = match format.codec {
            Codec::Opus => Some(Box::new(
                opus_pure::OpusDecoder::new(OPUS_RATE as i32, format.channels)
                    .map_err(|_| "no Opus decoder".to_string())?,
            )),
            _ => None,
        };
        Ok(Self {
            format,
            flac: None,
            opus,
            out: Vec::new(),
            frame: Vec::new(),
        })
    }

    pub fn format(&self) -> &StreamFormat {
        &self.format
    }

    /// The chunk's audio: interleaved, whole frames.
    pub fn decode(&mut self, chunk: &[u8]) -> Result<&[f32], String> {
        self.out.clear();
        match self.format.codec {
            Codec::Pcm(layout) => self.pcm(layout, chunk)?,
            // The decoders were written for files and trust them: a chunk
            // made to break one must cost only itself.
            Codec::Flac(header) => catch_unwind(AssertUnwindSafe(|| self.flac(&header, chunk)))
                .unwrap_or_else(|_| Err("the FLAC decoder failed".into()))?,
            Codec::Opus => catch_unwind(AssertUnwindSafe(|| self.opus(chunk)))
                .unwrap_or_else(|_| Err("the Opus decoder failed".into()))?,
        }
        Ok(&self.out)
    }

    fn max_samples(&self) -> usize {
        self.format.rate as usize * MAX_SECONDS * self.format.channels
    }

    fn pcm(&mut self, layout: PcmLayout, chunk: &[u8]) -> Result<(), String> {
        let frame = layout.bytes() * self.format.channels;
        let whole = chunk.len() / frame * frame;
        if whole / layout.bytes() > self.max_samples() {
            return Err("the chunk is too long".into());
        }
        let samples = chunk[..whole].chunks_exact(layout.bytes());
        self.out.extend(samples.map(|b| layout.sample(b)));
        Ok(())
    }

    /// One or more whole FLAC frames.
    fn flac(&mut self, header: &[u8], chunk: &[u8]) -> Result<(), String> {
        let max = self.max_samples();
        let mut file = Vec::with_capacity(header.len() + chunk.len());
        file.extend_from_slice(header);
        file.extend_from_slice(chunk);
        let source = MediaSourceStream::new(Box::new(Cursor::new(file)), Default::default());
        let mut reader =
            FlacReader::try_new(source, FormatOptions::default()).map_err(|e| e.to_string())?;
        let decoder = match &mut self.flac {
            Some(d) => d,
            none => {
                let track = reader.default_track(TrackType::Audio);
                let params = track
                    .and_then(|t| t.codec_params.as_ref()?.audio())
                    .ok_or("no FLAC track")?;
                let d = crate::codecs::registry()
                    .make_audio_decoder(params, &AudioDecoderOptions::default())
                    .map_err(|e| e.to_string())?;
                none.insert(d)
            }
        };
        loop {
            let packet = match reader.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(Error::IoError(_)) => return Ok(()),
                Err(e) => return Err(e.to_string()),
            };
            let decoded = decoder.decode(&packet).map_err(|e| e.to_string())?;
            let spec = decoded.spec();
            if spec.channels().count() != self.format.channels || spec.rate() != self.format.rate {
                return Err("a frame in another format".into());
            }
            if self.out.len() + decoded.frames() * self.format.channels > max {
                return Err("the chunk is too long".into());
            }
            if decoded.frames() > 0 {
                decoded.copy_to_vec_interleaved(&mut self.frame);
                self.out.extend_from_slice(&self.frame);
            }
        }
    }

    /// One Opus packet.
    fn opus(&mut self, chunk: &[u8]) -> Result<(), String> {
        let channels = self.format.channels;
        let decoder = self.opus.as_mut().ok_or("no Opus decoder")?;
        self.out.resize(OPUS_MAX_FRAMES * channels, 0.0);
        let decoded = decoder.decode(chunk, OPUS_MAX_FRAMES, &mut self.out);
        let frames = decoded.as_ref().map_or(0, |n| *n).min(OPUS_MAX_FRAMES);
        self.out.truncate(frames * channels);
        decoded.map(|_| ()).map_err(|_| "a bad Opus packet".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flac::FlacEncoder;

    fn pcm(layout: PcmLayout, channels: usize) -> StreamFormat {
        StreamFormat {
            codec: Codec::Pcm(layout),
            rate: 48_000,
            channels,
        }
    }

    #[test]
    fn test_pcm_layouts() {
        let decode = |layout, bytes: &[u8]| {
            let mut d = ChunkDecoder::new(pcm(layout, 1)).unwrap();
            d.decode(bytes).unwrap().to_vec()
        };
        assert_eq!(decode(PcmLayout::I16, &[0, 0x40, 0, 0x80]), [0.5, -1.0]);
        assert_eq!(
            decode(PcmLayout::I24, &[0, 0, 0x40, 0, 0, 0x80]),
            [0.5, -1.0]
        );
        // The fourth byte is the sign, or nothing.
        assert_eq!(
            decode(PcmLayout::I24In32, &[0, 0, 0x40, 0, 0, 0, 0x80, 0xff]),
            [0.5, -1.0]
        );
        assert_eq!(decode(PcmLayout::I32, &[0, 0, 0, 0x40]), [0.5]);
        // Half a frame at the end is left out.
        let mut d = ChunkDecoder::new(pcm(PcmLayout::I16, 2)).unwrap();
        assert_eq!(d.decode(&[0; 7]).unwrap().len(), 2);
    }

    #[test]
    fn test_flac_chunk_of_several_frames() {
        let ramp: Vec<i32> = (0..3000).flat_map(|i| [i * 7 - 9000, -i * 3]).collect();
        for bits in [16, 24] {
            let mut enc = FlacEncoder::new(44_100, 2, bits);
            let info = flac_header(&enc.header(16, 2000)).unwrap();
            assert_eq!((info.rate, info.channels, info.bits), (44_100, 2, bits));
            let mut chunk = enc.encode_frame(&ramp[..4000]);
            chunk.extend(enc.encode_frame(&ramp[4000..]));
            let mut d = ChunkDecoder::new(StreamFormat {
                codec: Codec::Flac(info.header),
                rate: 44_100,
                channels: 2,
            })
            .unwrap();
            for _ in 0..2 {
                let scale = (1i64 << (bits - 1)) as f32;
                let got: Vec<i32> = d
                    .decode(&chunk)
                    .unwrap()
                    .iter()
                    .map(|x| (x * scale) as i32)
                    .collect();
                assert_eq!(got, ramp, "{bits} bits");
            }
        }
    }

    #[test]
    fn test_flac_header_must_be_streaminfo() {
        let good = FlacEncoder::new(48_000, 1, 16).header(16, 4096);
        assert!(flac_header(&good).is_some());
        assert!(flac_header(&good[..41]).is_none());
        let mut bad = good;
        bad[4] = 0x84;
        assert!(flac_header(&bad).is_none(), "another kind of block");
        bad = good;
        bad[0] = b'x';
        assert!(flac_header(&bad).is_none());
    }

    #[test]
    fn test_refuses_what_would_not_end() {
        // Silence packs into a few bytes: 40 full frames are 2.6 million
        // samples.
        let mut enc = FlacEncoder::new(48_000, 1, 16);
        let info = flac_header(&enc.header(16, 65_535)).unwrap();
        let mut chunk = Vec::new();
        for _ in 0..40 {
            chunk.extend(enc.encode_frame(&vec![0; 65_535]));
        }
        assert!(chunk.len() < 1000);
        let mut d = ChunkDecoder::new(StreamFormat {
            codec: Codec::Flac(info.header),
            rate: 48_000,
            channels: 1,
        })
        .unwrap();
        assert!(d.decode(&chunk).is_err());
    }

    #[test]
    fn test_formats_out_of_range() {
        let f = |codec, rate, channels| {
            ChunkDecoder::new(StreamFormat {
                codec,
                rate,
                channels,
            })
            .is_ok()
        };
        let p = Codec::Pcm(PcmLayout::I16);
        assert!(f(p, 48_000, 8));
        assert!(!f(p, 48_000, 0) && !f(p, 48_000, 9));
        assert!(!f(p, 0, 2) && !f(p, u32::MAX, 2));
        assert!(f(Codec::Opus, 48_000, 2));
        assert!(!f(Codec::Opus, 48_000, 3) && !f(Codec::Opus, 44_100, 2));
    }
}
