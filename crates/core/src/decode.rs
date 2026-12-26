// SPDX-License-Identifier: Apache-2.0

//! File decoding into [`AudioBlock`]s.
//!
//! [`FileDecoder`] delivers fixed-size, channel-major blocks for the
//! real-time engine, with sample-accurate seek. It picks a backend from the
//! file's contents:
//!
//! - symphonia (pure Rust) for WAV (PCM and float), FLAC, MP3, AAC-LC (MP4
//!   and ADTS), Vorbis and Opus (Ogg) and ALAC (MP4); see [`crate::codecs`];
//! - libiamf for IAMF: standalone `.iamf` streams and IAMF in MP4
//!   (cargo feature `iamf`, on by default).

use crate::artwork::Artwork;
use crate::layout::{Label, Layer};
use crate::tags::{self, Tags};
use crate::{AudioBlock, SpeakerDescriptor};
use serde::Serialize;
use std::fs::File;
use std::path::Path;

use symphonia::core::audio::{Channels, SampleBuffer};
use symphonia::core::codecs::{Decoder as SymDecoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[cfg(feature = "iamf")]
mod iamf;

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("open error: {0}")]
    Open(String),
    #[error("unsupported format: {0}")]
    Unsupported(String),
    #[error("decode error: {0}")]
    Decode(String),
    #[error("seek error: {0}")]
    Seek(String),
}

/// Stream properties reported when a file is opened.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MediaInfo {
    pub sample_rate: u32,
    pub channels: usize,
    /// Length in frames, when the container declares it.
    pub total_frames: Option<u64>,
    /// Codec short name, e.g. `pcm_s16le` or `flac`.
    pub codec: String,
    /// What each channel is, in channel order: its ITU-R BS.2051 label.
    /// Empty when nothing says (an unusual channel count).
    pub channel_labels: Vec<Label>,
    /// How an IAMF stream is being rendered; `None` for anything else.
    pub iamf: Option<IamfInfo>,
}

/// How an IAMF stream is being rendered.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IamfInfo {
    /// The standard layout the decoder renders to, e.g. `7.1.4`, or
    /// `binaural` for a mix made for headphones.
    pub layout: String,
    /// The channels are ready for the ears: no virtual speakers.
    #[serde(skip)]
    pub binaural: bool,
    /// The mix presentation playing.
    pub mix_presentation_id: Option<u32>,
    /// Its integrated loudness (LKFS), if the stream says.
    pub loudness_lkfs: Option<f32>,
    /// Every mix presentation in the stream.
    pub mix_presentations: Vec<MixInfo>,
}

/// One of an IAMF stream's mix presentations.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MixInfo {
    pub id: u32,
    pub names: Vec<MixName>,
}

/// What a mix is called in one language.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MixName {
    /// BCP 47 tag, e.g. `en-us`.
    pub language: String,
    pub name: String,
}

/// The labels of a WAVE-style channel mask, in channel order (lowest bit
/// first). Files without a mask are given the lowest bits for their channel
/// count; past 5.1 that names channels no mix uses, so such a mask is read
/// by count instead.
fn labels_from_mask(mask: Channels) -> Vec<Label> {
    use Layer::{Middle, Top, Upper};
    let count = mask.count();
    let unspecified = count > 6 && mask.bits() == (1u32 << count) - 1;
    if unspecified {
        return crate::spatial::labels_for_count(count).unwrap_or_default();
    }
    let has = |c: Channels| mask.contains(c);
    // One pair of surrounds, tagged as sides or as backs, is the 5.1 pair;
    // without a centre the backs are those of quad.
    let (side, back) = if has(Channels::SIDE_LEFT) && has(Channels::REAR_LEFT) {
        (90, 135)
    } else if has(Channels::FRONT_CENTRE) {
        (110, 110)
    } else {
        (90, 135)
    };
    let table = [
        (Channels::FRONT_LEFT, Middle, 30),
        (Channels::FRONT_RIGHT, Middle, -30),
        (Channels::FRONT_CENTRE, Middle, 0),
        (Channels::REAR_LEFT, Middle, back),
        (Channels::REAR_RIGHT, Middle, -back),
        (Channels::FRONT_LEFT_CENTRE, Middle, 15),
        (Channels::FRONT_RIGHT_CENTRE, Middle, -15),
        (Channels::REAR_CENTRE, Middle, 180),
        (Channels::SIDE_LEFT, Middle, side),
        (Channels::SIDE_RIGHT, Middle, -side),
        (Channels::TOP_CENTRE, Top, 0),
        (Channels::TOP_FRONT_LEFT, Upper, 45),
        (Channels::TOP_FRONT_CENTRE, Upper, 0),
        (Channels::TOP_FRONT_RIGHT, Upper, -45),
        (Channels::TOP_REAR_LEFT, Upper, 135),
        (Channels::TOP_REAR_CENTRE, Upper, 180),
        (Channels::TOP_REAR_RIGHT, Upper, -135),
        (Channels::REAR_LEFT_CENTRE, Middle, 160),
        (Channels::REAR_RIGHT_CENTRE, Middle, -160),
        (Channels::FRONT_LEFT_WIDE, Middle, 60),
        (Channels::FRONT_RIGHT_WIDE, Middle, -60),
        (Channels::FRONT_LEFT_HIGH, Upper, 30),
        (Channels::FRONT_CENTRE_HIGH, Upper, 0),
        (Channels::FRONT_RIGHT_HIGH, Upper, -30),
    ];
    // A lone channel is mono, whichever speaker its codec names.
    if count == 1 && mask == Channels::FRONT_LEFT {
        return vec![Label::Position {
            layer: Middle,
            angle: 0,
        }];
    }
    mask.iter()
        .filter_map(|c| match c {
            Channels::LFE1 => Some(Label::Lfe(1)),
            Channels::LFE2 => Some(Label::Lfe(2)),
            _ => table
                .iter()
                .find(|(t, _, _)| *t == c)
                .map(|&(_, layer, angle)| Label::Position { layer, angle }),
        })
        .collect()
}

/// Decodes one audio track of a file into fixed-size blocks.
pub struct FileDecoder {
    backend: Backend,
}

enum Backend {
    Symphonia(Box<SymphoniaSource>),
    #[cfg(feature = "iamf")]
    Iamf(Box<iamf::IamfSource>),
}

impl FileDecoder {
    /// Open `path`: IAMF (when built with the `iamf` feature) or anything
    /// symphonia reads.
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        #[cfg(feature = "iamf")]
        {
            use std::io::Read;
            let mut head = [0u8; 16];
            let n = File::open(path)
                .and_then(|mut f| f.read(&mut head))
                .map_err(|e| DecodeError::Open(e.to_string()))?;
            if iamf::is_iamf_file(path, &head[..n]) {
                return Ok(Self {
                    backend: Backend::Iamf(Box::new(iamf::IamfSource::open(path)?)),
                });
            }
        }
        Ok(Self {
            backend: Backend::Symphonia(Box::new(SymphoniaSource::open(path)?)),
        })
    }

    /// Decode from any byte stream (a network stream, which cannot seek),
    /// with symphonia. `hint` names the format when it is known, e.g. from a
    /// content type.
    pub fn open_stream(mss: MediaSourceStream, hint: &Hint) -> Result<Self, DecodeError> {
        Ok(Self {
            backend: Backend::Symphonia(Box::new(SymphoniaSource::open_stream(mss, hint)?)),
        })
    }

    pub fn info(&self) -> &MediaInfo {
        match &self.backend {
            Backend::Symphonia(s) => s.info(),
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.info(),
        }
    }

    /// Render for the speakers in `room` from here on, or for headphones.
    /// Only IAMF is rendered; other files are what they are. Returns whether
    /// the channels changed, and with them [`Self::info`]. An empty `room`
    /// means that nothing is known about it.
    pub fn set_room(
        &mut self,
        room: &[SpeakerDescriptor],
        headphones: bool,
    ) -> Result<bool, DecodeError> {
        match &mut self.backend {
            Backend::Symphonia(_) => {
                let _ = (room, headphones);
                Ok(false)
            }
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.set_room(room, headphones),
        }
    }

    /// Play the IAMF mix presentation `id` rather than the best fit.
    pub fn set_mix(&mut self, id: u32) -> Result<(), DecodeError> {
        match &mut self.backend {
            Backend::Symphonia(_) => Err(DecodeError::Unsupported(format!(
                "no mix presentation {id}: not an IAMF file"
            ))),
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.set_mix(id),
        }
    }

    /// The tags read when the file was opened; empty for IAMF.
    pub fn tags(&self) -> Tags {
        match &self.backend {
            Backend::Symphonia(s) => s.tags.clone(),
            #[cfg(feature = "iamf")]
            Backend::Iamf(_) => Tags::default(),
        }
    }

    /// The cover read when the file was opened; none for IAMF.
    pub fn cover(&self) -> Option<Artwork> {
        match &self.backend {
            Backend::Symphonia(s) => s.cover.clone(),
            #[cfg(feature = "iamf")]
            Backend::Iamf(_) => None,
        }
    }

    /// Frames delivered since open or the last seek target.
    pub fn position(&self) -> u64 {
        match &self.backend {
            Backend::Symphonia(s) => s.position(),
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.position(),
        }
    }

    /// Return the next `frames` frames; fewer only at end of stream.
    /// `Ok(None)` once the stream is exhausted.
    pub fn read_block(&mut self, frames: usize) -> Result<Option<AudioBlock>, DecodeError> {
        match &mut self.backend {
            Backend::Symphonia(s) => s.read_block(frames),
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.read_block(frames),
        }
    }

    /// Seek to `frame` (clamped to the stream length). Returns the frame the
    /// next block starts at.
    pub fn seek(&mut self, frame: u64) -> Result<u64, DecodeError> {
        match &mut self.backend {
            Backend::Symphonia(s) => s.seek(frame),
            #[cfg(feature = "iamf")]
            Backend::Iamf(s) => s.seek(frame),
        }
    }
}

/// The symphonia backend of [`FileDecoder`].
struct SymphoniaSource {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn SymDecoder>,
    track_id: u32,
    info: MediaInfo,
    tags: Tags,
    cover: Option<Artwork>,
    /// Decoded frames not yet delivered, channel-major.
    pending: Vec<Vec<f32>>,
    sample_buf: Option<SampleBuffer<f32>>,
    /// Frames to drop after an inexact seek.
    skip_frames: u64,
    position: u64,
    eof: bool,
}

impl SymphoniaSource {
    /// Open `path` and select its default audio track.
    pub fn open(path: &Path) -> Result<Self, DecodeError> {
        let file = File::open(path).map_err(|e| DecodeError::Open(e.to_string()))?;
        let mss = MediaSourceStream::new(Box::new(file), Default::default());

        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        Self::open_stream(mss, &hint)
    }

    /// Open the default audio track of a byte stream.
    pub fn open_stream(mss: MediaSourceStream, hint: &Hint) -> Result<Self, DecodeError> {
        let mut probed = symphonia::default::get_probe()
            .format(
                hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| DecodeError::Unsupported(e.to_string()))?;
        // Tags before the container (ID3v2), then its own.
        let mut tags = Tags::default();
        let mut cover = None;
        if let Some(revision) = probed.metadata.get().as_ref().and_then(|m| m.current()) {
            tags.fill(revision);
            cover = tags::cover(revision);
        }
        let mut format = probed.format;
        if let Some(revision) = format.metadata().current() {
            tags.fill(revision);
            cover = cover.or_else(|| tags::cover(revision));
        }

        let track = format
            .default_track()
            .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .or_else(|| {
                format
                    .tracks()
                    .iter()
                    .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            })
            .ok_or_else(|| DecodeError::Unsupported("no audio track".into()))?;

        let params = &track.codec_params;
        let sample_rate = params
            .sample_rate
            .ok_or_else(|| DecodeError::Unsupported("unknown sample rate".into()))?;
        // MP4 (AAC, ALAC) may not declare the channels: then the first
        // decoded packet tells.
        let channels = params.channels.map(|c| c.count()).unwrap_or(0);
        let codec = crate::codecs::registry()
            .get_codec(params.codec)
            .map(|d| d.short_name.to_string())
            .unwrap_or_else(|| "unknown".into());

        let decoder = crate::codecs::registry()
            .make(params, &DecoderOptions::default())
            .map_err(|e| DecodeError::Unsupported(e.to_string()))?;

        let info = MediaInfo {
            sample_rate,
            channels,
            total_frames: params.n_frames,
            codec,
            channel_labels: params.channels.map(labels_from_mask).unwrap_or_default(),
            iamf: None,
        };
        let track_id = track.id;

        let mut source = Self {
            format,
            decoder,
            track_id,
            pending: vec![Vec::new(); channels],
            info,
            tags,
            cover,
            sample_buf: None,
            skip_frames: 0,
            position: 0,
            eof: false,
        };
        // Packets that fail to decode are skipped; give up after a few.
        let mut tries = 0;
        while source.info.channels == 0 && !source.eof && tries < 64 {
            source.decode_next_packet()?;
            tries += 1;
        }
        if source.info.channels == 0 {
            return Err(DecodeError::Unsupported("unknown channel count".into()));
        }
        Ok(source)
    }

    pub fn info(&self) -> &MediaInfo {
        &self.info
    }

    /// Frames delivered since open or the last seek target.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Return the next `frames` frames; fewer only at end of stream.
    /// `Ok(None)` once the stream is exhausted.
    pub fn read_block(&mut self, frames: usize) -> Result<Option<AudioBlock>, DecodeError> {
        while self.pending_frames() < frames && !self.eof {
            self.decode_next_packet()?;
        }

        let available = self.pending_frames().min(frames);
        if available == 0 {
            return Ok(None);
        }

        let channels = self
            .pending
            .iter_mut()
            .map(|ch| ch.drain(..available).collect())
            .collect();
        self.position += available as u64;

        Ok(Some(AudioBlock {
            sample_rate: self.info.sample_rate,
            channels,
        }))
    }

    /// Seek to `frame` (clamped to the stream length). Returns the frame the
    /// next block starts at.
    pub fn seek(&mut self, frame: u64) -> Result<u64, DecodeError> {
        let target = match self.info.total_frames {
            Some(total) => frame.min(total),
            None => frame,
        };

        for ch in &mut self.pending {
            ch.clear();
        }

        if self.info.total_frames == Some(target) {
            // Seeking to the end: nothing left to play.
            self.eof = true;
            self.skip_frames = 0;
            self.position = target;
            return Ok(target);
        }

        let seeked = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::TimeStamp {
                    ts: target,
                    track_id: self.track_id,
                },
            )
            .map_err(|e| DecodeError::Seek(e.to_string()))?;
        self.decoder.reset();

        self.skip_frames = target.saturating_sub(seeked.actual_ts);
        self.position = target;
        self.eof = false;
        Ok(target)
    }

    fn pending_frames(&self) -> usize {
        self.pending.first().map(|c| c.len()).unwrap_or(0)
    }

    fn decode_next_packet(&mut self) -> Result<(), DecodeError> {
        let packet = match self.format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.eof = true;
                return Ok(());
            }
            Err(SymError::ResetRequired) => {
                self.recreate_decoder()?;
                return Ok(());
            }
            Err(e) => return Err(DecodeError::Decode(e.to_string())),
        };

        if packet.track_id() != self.track_id {
            return Ok(());
        }

        let decoded = match self.decoder.decode(&packet) {
            Ok(d) => d,
            // A corrupt packet is skipped rather than ending playback.
            Err(SymError::DecodeError(_)) => return Ok(()),
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                self.eof = true;
                return Ok(());
            }
            Err(e) => return Err(DecodeError::Decode(e.to_string())),
        };

        let spec = *decoded.spec();
        let src_channels = spec.channels.count();
        let needed = decoded.capacity() * src_channels;
        if self
            .sample_buf
            .as_ref()
            .map(|b| b.capacity() < needed)
            .unwrap_or(true)
        {
            self.sample_buf = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let buf = self.sample_buf.as_mut().expect("sample buffer allocated");
        buf.copy_interleaved_ref(decoded);

        let samples = buf.samples();
        let frames = samples.len() / src_channels.max(1);
        let skip = (self.skip_frames as usize).min(frames);
        self.skip_frames -= skip as u64;

        if self.info.channels == 0 {
            self.info.channels = src_channels;
            self.info.channel_labels = labels_from_mask(spec.channels);
            self.pending = vec![Vec::new(); src_channels];
        }
        let channels = self.info.channels;
        for frame in samples.chunks_exact(src_channels).skip(skip) {
            for (ch, pending) in self.pending.iter_mut().enumerate().take(channels) {
                pending.push(frame.get(ch).copied().unwrap_or(0.0));
            }
        }
        Ok(())
    }

    fn recreate_decoder(&mut self) -> Result<(), DecodeError> {
        let track = self
            .format
            .tracks()
            .iter()
            .find(|t| t.id == self.track_id)
            .ok_or_else(|| DecodeError::Decode("track disappeared".into()))?;
        self.decoder = crate::codecs::registry()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| DecodeError::Unsupported(e.to_string()))?;
        Ok(())
    }
}
