// SPDX-License-Identifier: Apache-2.0

//! Decoding the audio: Apple Lossless (through symphonia) or 16-bit PCM.

use std::panic::{catch_unwind, AssertUnwindSafe};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_ALAC};
use symphonia::core::formats::Packet;

/// Frames in a packet when the sender does not say (as PCM).
const DEFAULT_FRAMES: u32 = 352;
const MAX_FRAMES: u32 = 4096;

/// Apple Lossless settings: the numbers of `fmtp`, which are the fields of
/// the codec's own header in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AlacConfig {
    pub frame_length: u32,
    pub compatible_version: u8,
    pub bit_depth: u8,
    pub pb: u8,
    pub mb: u8,
    pub kb: u8,
    pub channels: u8,
    pub max_run: u16,
    pub max_frame_bytes: u32,
    pub avg_bit_rate: u32,
    pub rate: u32,
}

impl AlacConfig {
    /// `352 0 16 40 10 14 2 255 0 0 44100`. `None` for anything but mono or
    /// stereo at a usual size, depth and rate.
    pub fn from_fmtp(value: &str) -> Option<Self> {
        let n: Vec<u32> = value
            .split_whitespace()
            .map(|v| v.parse().ok())
            .collect::<Option<_>>()?;
        let n: [u32; 11] = n.try_into().ok()?;
        let byte = |v: u32| u8::try_from(v).ok();
        let c = Self {
            frame_length: n[0],
            compatible_version: byte(n[1])?,
            bit_depth: byte(n[2])?,
            pb: byte(n[3])?,
            mb: byte(n[4])?,
            kb: byte(n[5])?,
            channels: byte(n[6])?,
            max_run: u16::try_from(n[7]).ok()?,
            max_frame_bytes: n[8],
            avg_bit_rate: n[9],
            rate: n[10],
        };
        let usual = (1..=MAX_FRAMES).contains(&c.frame_length)
            && c.compatible_version == 0
            && matches!(c.bit_depth, 16 | 20 | 24 | 32)
            && c.kb <= 31
            && (1..=2).contains(&c.channels)
            && (8_000..=192_000).contains(&c.rate);
        usual.then_some(c)
    }

    /// The codec's header (its "magic cookie").
    fn header(&self) -> Box<[u8]> {
        let mut h = Vec::with_capacity(24);
        h.extend(self.frame_length.to_be_bytes());
        h.extend([
            self.compatible_version,
            self.bit_depth,
            self.pb,
            self.mb,
            self.kb,
            self.channels,
        ]);
        h.extend(self.max_run.to_be_bytes());
        h.extend(self.max_frame_bytes.to_be_bytes());
        h.extend(self.avg_bit_rate.to_be_bytes());
        h.extend(self.rate.to_be_bytes());
        h.into()
    }
}

/// What the audio arrives as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Alac(AlacConfig),
    /// 16-bit, big-endian.
    Pcm {
        rate: u32,
        channels: u8,
    },
}

impl Format {
    pub fn rate(&self) -> u32 {
        match self {
            Format::Alac(c) => c.rate,
            Format::Pcm { rate, .. } => *rate,
        }
    }

    pub fn channels(&self) -> usize {
        match self {
            Format::Alac(c) => c.channels.into(),
            Format::Pcm { channels, .. } => (*channels).into(),
        }
    }

    /// Frames in a full packet, as far as is known.
    pub fn frames(&self) -> u32 {
        match self {
            Format::Alac(c) => c.frame_length,
            Format::Pcm { .. } => DEFAULT_FRAMES,
        }
    }
}

/// How many frames an Apple Lossless packet says it holds, when it is not a
/// full one: a flag at bit 19, and a 32-bit number from bit 23.
fn frames_claimed(payload: &[u8]) -> Option<u32> {
    let head: [u8; 7] = payload.get(..7)?.try_into().ok()?;
    let single_or_pair = matches!(head[0] >> 5, 0 | 1 | 3);
    if !single_or_pair || head[2] & 0x10 == 0 {
        return None;
    }
    let mut n = [0; 8];
    n[1..].copy_from_slice(&head);
    Some((u64::from_be_bytes(n) >> 1) as u32)
}

/// Decodes one session's packets.
pub struct PacketDecoder {
    format: Format,
    alac: Option<Box<dyn Decoder>>,
    samples: Option<SampleBuffer<f32>>,
    /// The last packet, interleaved.
    out: Vec<f32>,
}

impl PacketDecoder {
    pub fn new(format: Format) -> Result<Self, String> {
        let alac = match &format {
            Format::Alac(c) => {
                let mut p = CodecParameters::new();
                p.for_codec(CODEC_TYPE_ALAC)
                    .with_sample_rate(c.rate)
                    .with_max_frames_per_packet(c.frame_length.into())
                    .with_extra_data(c.header());
                let d = crate::codecs::registry()
                    .make(&p, &DecoderOptions::default())
                    .map_err(|e| e.to_string())?;
                Some(d)
            }
            Format::Pcm { .. } => None,
        };
        Ok(Self {
            format,
            alac,
            samples: None,
            out: Vec::new(),
        })
    }

    /// The packet's audio: interleaved, `format.channels()` channels.
    pub fn decode(&mut self, payload: &[u8]) -> Result<&[f32], String> {
        self.out.clear();
        let channels = self.format.channels();
        let Some(alac) = &mut self.alac else {
            let whole = payload.len() / (2 * channels) * (2 * channels);
            let (samples, _) = payload[..whole].as_chunks::<2>();
            self.out.extend(
                samples
                    .iter()
                    .map(|b| f32::from(i16::from_be_bytes(*b)) / 32_768.0),
            );
            return Ok(&self.out);
        };
        if frames_claimed(payload).is_some_and(|n| n > self.format.frames()) {
            return Err("more frames than a packet holds".into());
        }
        // Some senders leave out the end marker; the padding lets the
        // decoder look for it.
        let mut data = Vec::with_capacity(payload.len() + 4);
        data.extend_from_slice(payload);
        data.extend([0xff; 4]);
        let packet = Packet::new_from_boxed_slice(0, 0, 0, data.into());
        // The decoder was written for files and trusts them: a packet made
        // to break it must cost only itself.
        let result = catch_unwind(AssertUnwindSafe(|| alac.decode(&packet).map(|_| ())))
            .map_err(|_| "the decoder failed".to_string())?;
        result.map_err(|e| e.to_string())?;
        let decoded = alac.last_decoded();
        let spec = *decoded.spec();
        if decoded.frames() == 0 {
            return Ok(&self.out);
        }
        let need = decoded.capacity() * spec.channels.count();
        let buf = match &mut self.samples {
            Some(b) if b.capacity() >= need => b,
            s => s.insert(SampleBuffer::new(decoded.capacity() as u64, spec)),
        };
        buf.copy_interleaved_ref(decoded);
        if spec.channels.count() == channels {
            self.out.extend_from_slice(buf.samples());
        }
        Ok(&self.out)
    }
}

/// An Apple Lossless packet that holds 16-bit stereo `samples`
/// uncompressed, for tests and simulated senders.
#[doc(hidden)]
pub fn alac_uncompressed(samples: &[i16], frame_length: u32) -> Vec<u8> {
    struct Bits(Vec<u8>, u32);
    impl Bits {
        fn put(&mut self, value: u32, bits: u32) {
            for i in (0..bits).rev() {
                if self.1.is_multiple_of(8) {
                    self.0.push(0);
                }
                let bit = (value >> i & 1) as u8;
                *self.0.last_mut().unwrap() |= bit << (7 - self.1 % 8);
                self.1 += 1;
            }
        }
    }
    let frames = samples.len() as u32 / 2;
    let short = frames != frame_length;
    let mut b = Bits(Vec::new(), 0);
    b.put(1, 3); // a channel pair
    b.put(0, 4 + 12);
    b.put(short.into(), 1);
    b.put(0, 2);
    b.put(1, 1); // not compressed
    if short {
        b.put(frames, 32);
    }
    for s in samples {
        b.put(u32::from(*s as u16), 16);
    }
    b.put(7, 3); // end
    b.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const FMTP: &str = "352 0 16 40 10 14 2 255 0 0 44100";

    fn ramp(frames: i16) -> Vec<i16> {
        (0..frames).flat_map(|i| [i * 50, -i * 90]).collect()
    }

    #[test]
    fn test_uncompressed_apple_lossless() {
        let c = AlacConfig::from_fmtp(FMTP).unwrap();
        let mut d = PacketDecoder::new(Format::Alac(c)).unwrap();
        for frames in [352, 352, 100, 352] {
            let pcm = ramp(frames);
            let packet = alac_uncompressed(&pcm, 352);
            assert_eq!(frames_claimed(&packet), (frames == 100).then_some(100));
            let out = d.decode(&packet).unwrap();
            let back: Vec<i16> = out.iter().map(|x| (x * 32_768.0) as i16).collect();
            assert_eq!(back, pcm);
        }
        let too_long = alac_uncompressed(&ramp(360), 352);
        assert!(d.decode(&too_long).is_err());
    }

    #[test]
    fn test_pcm() {
        let mut d = PacketDecoder::new(Format::Pcm {
            rate: 44_100,
            channels: 2,
        })
        .unwrap();
        let out = d.decode(&[0x40, 0, 0xc0, 0, 0x20, 0, 0, 0, 9]).unwrap();
        assert_eq!(out, [0.5, -0.5, 0.25, 0.0]);
    }

    #[test]
    fn test_odd_settings_are_refused() {
        assert!(AlacConfig::from_fmtp(FMTP).is_some());
        for bad in [
            "",
            "352 0 16 40 10 14 2 255 0 0",
            "352 0 16 40 10 14 2 255 0 0 44100 1",
            "0 0 16 40 10 14 2 255 0 0 44100",
            "4000000000 0 16 40 10 14 2 255 0 0 44100",
            "352 0 17 40 10 14 2 255 0 0 44100",
            "352 0 16 40 10 14 8 255 0 0 44100",
            "352 0 16 40 10 14 2 255 0 0 1",
            "352 0 16 40 10 200 2 255 0 0 44100",
            "352 0 16 40 10 14 2 255 0 0 -1",
        ] {
            assert_eq!(AlacConfig::from_fmtp(bad), None, "{bad}");
        }
    }
}
