// SPDX-License-Identifier: Apache-2.0

//! IAMF file source: standalone IA Sequences (`.iamf`) and IAMF in MP4.
//!
//! libiamf (through `audio-ninja-iamf`) does the decoding and renders the
//! stream to one standard loudspeaker layout: until [`IamfSource::set_room`]
//! says where it plays, the largest channel bed the stream carries, or 7.1.4
//! for ambisonics and objects; then the layout nearest to that room (see
//! `target.rs`). The engine places the channels on the actual speakers.
//!
//! When a file is opened, the OBU headers are scanned once (payloads are
//! skipped) to split the stream into temporal units. That gives the exact
//! length (coded frames minus the trimming each unit signals) and lets a
//! seek start a fresh decoder a few units before the target (three times
//! the codec's roll distance) and drop frames up to it. libiamf keeps no index of its
//! own and cannot seek.
//!
//! OBU syntax follows the IAMF v1.1.0 specification (section 3).

mod mix;
mod mp4;
mod target;

use super::{DecodeError, IamfInfo, MediaInfo, MixInfo};
use crate::{AudioBlock, SpeakerDescriptor};
use audio_ninja_iamf::{
    Configure, Decoder, DecoderConfig, ElementType, Error as IamfError, ErrorCode, Sample,
    SoundSystem, StreamInfo,
};
use mix::{MeasuredOn, Mix};
use mp4::SampleRange;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use target::Content;

pub(crate) use mp4::looks_like_mp4;

// OBU types (IAMF v1.1.0 section 3.2).
const OBU_CODEC_CONFIG: u8 = 0;
const OBU_AUDIO_ELEMENT: u8 = 1;
const OBU_MIX_PRESENTATION: u8 = 2;
const OBU_PARAMETER_BLOCK: u8 = 3;
const OBU_TEMPORAL_DELIMITER: u8 = 4;
const OBU_AUDIO_FRAME: u8 = 5;
const OBU_AUDIO_FRAME_ID0: u8 = 6;
const OBU_AUDIO_FRAME_ID17: u8 = 23;
const OBU_SEQUENCE_HEADER: u8 = 31;

/// libiamf's `IA_CHANNEL_LAYOUT_BINAURAL`.
const BINAURAL: i32 = 9;

/// A seek starts decoding this many times the codec's roll distance before
/// the target. The roll distance is the minimum (Opus: 80 ms); measured on
/// the AOM Opus vector, the output is still 20 dB off there and settles to
/// over 60 dB with three times as much.
const PREROLL_FACTOR: usize = 3;

/// The largest OBU accepted while scanning (a corrupt size ends the scan).
const MAX_OBU: u64 = 64 * 1024 * 1024;

/// Whether `head` (the first bytes of a file) is the start of a standalone
/// IA Sequence: an IA Sequence Header OBU with the `iamf` code.
pub(crate) fn looks_like_iamf(head: &[u8]) -> bool {
    let Some(&first) = head.first() else {
        return false;
    };
    if first >> 3 != OBU_SEQUENCE_HEADER {
        return false;
    }
    let Some((_, n)) = leb128(&head[1..]) else {
        return false;
    };
    head.get(1 + n..5 + n) == Some(b"iamf")
}

/// Reads an unsigned LEB128 value, returning it and its length in bytes.
fn leb128(data: &[u8]) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for (i, &b) in data.iter().take(8).enumerate() {
        value |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

fn read_leb128<R: Read>(r: &mut R) -> std::io::Result<(u64, u64)> {
    let mut value = 0u64;
    for i in 0..8 {
        let mut b = [0u8; 1];
        r.read_exact(&mut b)?;
        value |= u64::from(b[0] & 0x7f) << (7 * i);
        if b[0] & 0x80 == 0 {
            return Ok((value, i as u64 + 1));
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "leb128 longer than 8 bytes",
    ))
}

/// What the scan needs from one OBU header.
#[derive(Debug, Clone, Copy)]
struct ObuHeader {
    kind: u8,
    redundant: bool,
    trim_start: u64,
    trim_end: u64,
    /// A temporal delimiter that says decoding cannot start here.
    not_key: bool,
    /// Substream ID, for audio frame OBUs.
    substream: Option<u64>,
    /// Whole OBU length including the header.
    total_len: u64,
}

impl ObuHeader {
    fn is_audio_frame(&self) -> bool {
        (OBU_AUDIO_FRAME..=OBU_AUDIO_FRAME_ID17).contains(&self.kind)
    }

    /// Whether this can only be in a temporal unit. The descriptors end at
    /// the first such OBU: metadata and types reserved for later versions
    /// may stand between them.
    fn is_data(&self) -> bool {
        (OBU_PARAMETER_BLOCK..=OBU_AUDIO_FRAME_ID17).contains(&self.kind)
    }

    /// Metadata, or a type from a later version of IAMF.
    fn is_other(&self) -> bool {
        (OBU_AUDIO_FRAME_ID17 + 1..OBU_SEQUENCE_HEADER).contains(&self.kind)
    }
}

/// Reads one OBU header at the reader's position and leaves the reader at
/// the start of the next OBU. `Ok(None)` when the OBU is cut off by the end
/// of the data (`limit` bytes are left).
fn next_obu<R: Read + Seek>(r: &mut R, limit: u64) -> std::io::Result<Option<ObuHeader>> {
    if limit < 2 {
        return Ok(None);
    }
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    let h = b[0];
    let kind = h >> 3;
    let redundant = h & 0x04 != 0;
    // What this bit says depends on the type: only audio frames are trimmed.
    let flag = h & 0x02 != 0;
    let trimming = flag && (OBU_AUDIO_FRAME..=OBU_AUDIO_FRAME_ID17).contains(&kind);
    let not_key = flag && kind == OBU_TEMPORAL_DELIMITER;
    let extension = h & 0x01 != 0;
    let (size, size_len) = read_leb128(r)?;
    let total_len = 1 + size_len + size;
    if size > MAX_OBU || total_len > limit {
        return Ok(None);
    }

    let mut used = 0u64;
    let (mut trim_start, mut trim_end) = (0, 0);
    if trimming {
        let (end, n1) = read_leb128(r)?;
        let (start, n2) = read_leb128(r)?;
        trim_end = end;
        trim_start = start;
        used += n1 + n2;
    }
    if extension {
        let (ext_len, n) = read_leb128(r)?;
        r.seek_relative(i64::try_from(ext_len).unwrap_or(i64::MAX))?;
        used += n + ext_len;
    }
    let substream = match kind {
        OBU_AUDIO_FRAME => {
            let (id, n) = read_leb128(r)?;
            used += n;
            Some(id)
        }
        OBU_AUDIO_FRAME_ID0..=OBU_AUDIO_FRAME_ID17 => Some(u64::from(kind - OBU_AUDIO_FRAME_ID0)),
        _ => None,
    };
    if used > size {
        return Ok(None);
    }
    r.seek_relative((size - used) as i64)?;
    Ok(Some(ObuHeader {
        kind,
        redundant,
        trim_start,
        trim_end,
        not_key,
        substream,
        total_len,
    }))
}

/// One temporal unit: a byte range of the file and the frames it yields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Unit {
    offset: u64,
    len: u64,
    /// Samples trimmed from the start and end of the unit.
    trim: (u64, u64),
    /// Whether the unit has an audio frame (otherwise it yields nothing).
    has_audio: bool,
    /// Whether decoding can start here. Other units need the parameters in
    /// an earlier one; libiamf drops them until the next that can.
    key: bool,
}

/// The stream laid out by the open scan.
#[derive(Debug)]
struct Layout {
    descriptors: Vec<u8>,
    units: Vec<Unit>,
}

/// Splits a standalone IA Sequence into descriptors and temporal units.
///
/// A unit starts at a temporal delimiter, at a parameter block or redundant
/// descriptor that follows audio frames, or at an audio frame whose
/// substream already has a frame in the current unit. The scan stops at a
/// second IA Sequence (a concatenated stream) or a cut-off OBU.
fn scan_standalone<R: Read + Seek>(r: &mut R, file_len: u64) -> std::io::Result<Layout> {
    let mut pos = 0u64;
    let mut descriptors_end = None;
    let mut units: Vec<Unit> = Vec::new();
    let mut current: Option<Unit> = None;
    let mut substreams: Vec<u64> = Vec::new();

    r.seek(SeekFrom::Start(0))?;
    while let Some(obu) = next_obu(r, file_len - pos)? {
        let start = pos;
        pos += obu.total_len;

        if descriptors_end.is_none() {
            if !obu.is_data() {
                continue;
            }
            descriptors_end = Some(start);
        } else if obu.kind == OBU_SEQUENCE_HEADER && !obu.redundant {
            pos = start;
            break;
        }

        let new_unit = match &current {
            None => true,
            Some(u) => {
                obu.kind == OBU_TEMPORAL_DELIMITER
                    || (!obu.is_audio_frame() && !obu.is_other() && u.has_audio)
                    || obu.substream.is_some_and(|id| substreams.contains(&id))
            }
        };
        if new_unit {
            units.extend(current.take());
            substreams.clear();
            current = Some(Unit {
                offset: start,
                len: 0,
                trim: (0, 0),
                has_audio: false,
                key: !obu.not_key,
            });
        }
        let unit = current.as_mut().expect("unit started");
        unit.len = pos - unit.offset;
        if let Some(id) = obu.substream {
            if !unit.has_audio {
                unit.has_audio = true;
                unit.trim = (obu.trim_start, obu.trim_end);
            }
            substreams.push(id);
        }
    }
    units.extend(current.take());

    let descriptors_end = descriptors_end.unwrap_or(pos);
    let mut descriptors = vec![0u8; descriptors_end as usize];
    r.seek(SeekFrom::Start(0))?;
    r.read_exact(&mut descriptors)?;
    Ok(Layout { descriptors, units })
}

/// Trimming of the first audio frame in one MP4 sample.
fn scan_sample<R: Read + Seek>(r: &mut R, sample: SampleRange) -> std::io::Result<Unit> {
    let SampleRange { offset, len, key } = sample;
    r.seek(SeekFrom::Start(offset))?;
    let mut unit = Unit {
        offset,
        len,
        trim: (0, 0),
        has_audio: false,
        key,
    };
    let mut pos = 0;
    while let Some(obu) = next_obu(r, len - pos)? {
        pos += obu.total_len;
        if obu.is_audio_frame() {
            unit.has_audio = true;
            unit.trim = (obu.trim_start, obu.trim_end);
            break;
        }
    }
    Ok(unit)
}

/// Codec settings from the first Codec Config OBU in the descriptors.
#[derive(Debug, Clone, PartialEq)]
struct CodecConfig {
    codec: String,
    samples_per_frame: u64,
    /// Frames to decode before a seek target for the output to settle.
    roll_frames: usize,
}

fn codec_config(descriptors: &[u8]) -> Option<CodecConfig> {
    let mut data = descriptors;
    while !data.is_empty() {
        let h = data[0];
        let kind = h >> 3;
        let (size, n) = leb128(&data[1..])?;
        let body_start = 1 + n;
        let end = body_start.checked_add(usize::try_from(size).ok()?)?;
        let body = data.get(body_start..end)?;
        if kind == OBU_CODEC_CONFIG {
            let mut p = 0;
            if h & 0x01 != 0 {
                let (ext, m) = leb128(&body[p..])?;
                p += m + usize::try_from(ext).ok()?;
            }
            let (_id, m) = leb128(body.get(p..)?)?;
            p += m;
            let fourcc = body.get(p..p + 4)?;
            p += 4;
            let (samples_per_frame, m) = leb128(body.get(p..)?)?;
            p += m;
            let roll = i16::from_be_bytes(body.get(p..p + 2)?.try_into().ok()?);
            let codec = match fourcc {
                b"Opus" => "opus",
                b"fLaC" => "flac",
                b"ipcm" => "lpcm",
                b"mp4a" => "aac",
                _ => "unknown",
            };
            return Some(CodecConfig {
                codec: codec.into(),
                samples_per_frame,
                roll_frames: usize::from(roll.unsigned_abs()),
            });
        }
        data = &data[end..];
    }
    None
}

fn map_err(e: IamfError) -> DecodeError {
    match e {
        IamfError::UnsupportedCodec { .. } => DecodeError::Unsupported(e.to_string()),
        IamfError::Truncated => DecodeError::Unsupported(format!("IAMF: {e}")),
        other => DecodeError::Decode(format!("IAMF: {other}")),
    }
}

fn io_err(e: std::io::Error) -> DecodeError {
    DecodeError::Open(e.to_string())
}

/// Decodes an IAMF file into fixed-size blocks.
pub(crate) struct IamfSource {
    file: BufReader<File>,
    /// The descriptors as they are in the file, and as given to libiamf.
    descriptors: Vec<u8>,
    playable: Vec<u8>,
    units: Vec<Unit>,
    /// First output frame of each unit.
    starts: Vec<u64>,
    total_frames: u64,
    roll_frames: usize,
    config: DecoderConfig,
    info: MediaInfo,
    stream: StreamInfo,
    /// The stream's mix presentations, as far as they could be read.
    mixes: Vec<Mix>,
    /// The mix asked for, if any.
    wanted_mix: Option<u32>,
    /// The room, or headphones, last rendered for.
    playing_for: Option<(Vec<SpeakerDescriptor>, bool)>,
    decoder: Decoder<i32>,
    /// Index of the next unit to read into `input`.
    next_unit: usize,
    /// Coded bytes not yet used by the decoder.
    input: Vec<u8>,
    out: Vec<i32>,
    /// Decoded frames not yet delivered, channel-major.
    pending: Vec<Vec<f32>>,
    skip_frames: u64,
    position: u64,
    eof: bool,
}

impl std::fmt::Debug for IamfSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IamfSource")
            .field("info", &self.info)
            .field("units", &self.units.len())
            .finish_non_exhaustive()
    }
}

/// Whether the file at `path` should be opened as IAMF: a standalone IA
/// Sequence, or an MP4 file with an IAMF track.
pub(crate) fn is_iamf_file(path: &Path, head: &[u8]) -> bool {
    if looks_like_iamf(head) {
        return true;
    }
    if !looks_like_mp4(head) {
        return false;
    }
    File::open(path)
        .map(BufReader::new)
        .ok()
        .and_then(|mut r| mp4::find_iamf_track(&mut r).ok().flatten())
        .is_some()
}

impl IamfSource {
    /// Opens a standalone `.iamf` stream or the IAMF track of an MP4 file.
    pub(crate) fn open(path: &Path) -> Result<Self, DecodeError> {
        let file = File::open(path).map_err(io_err)?;
        let file_len = file.metadata().map_err(io_err)?.len();
        let mut file = BufReader::with_capacity(64 * 1024, file);

        let mut head = [0u8; 16];
        let n = file.read(&mut head).map_err(io_err)?;
        let layout = if looks_like_iamf(&head[..n]) {
            scan_standalone(&mut file, file_len).map_err(io_err)?
        } else {
            let track = mp4::find_iamf_track(&mut file)
                .map_err(io_err)?
                .ok_or_else(|| DecodeError::Unsupported("no IAMF track in the file".into()))?;
            let units = track
                .samples
                .iter()
                .map(|s| scan_sample(&mut file, *s))
                .collect::<Result<Vec<_>, _>>()
                .map_err(io_err)?;
            Layout {
                descriptors: track.descriptors,
                units,
            }
        };
        if layout.units.is_empty() {
            return Err(DecodeError::Unsupported("IAMF stream has no audio".into()));
        }
        let codec = codec_config(&layout.descriptors)
            .ok_or_else(|| DecodeError::Unsupported("IAMF stream has no codec config".into()))?;

        // A first decoder at the default layout reads the stream info; then
        // the target is set as for an unknown room.
        let probe_config = DecoderConfig {
            peak_limiter_db: None,
            ..DecoderConfig::default()
        };
        let mut source = Self {
            file,
            playable: mix::binaural_as_stereo(&layout.descriptors),
            descriptors: layout.descriptors,
            starts: Vec::new(),
            total_frames: 0,
            roll_frames: codec.roll_frames,
            decoder: Decoder::new(&probe_config).map_err(map_err)?,
            config: probe_config,
            info: MediaInfo {
                sample_rate: 0,
                channels: 0,
                total_frames: None,
                codec: format!("iamf/{}", codec.codec),
                channel_labels: Vec::new(),
                iamf: None,
            },
            stream: StreamInfo::default(),
            mixes: Vec::new(),
            wanted_mix: None,
            playing_for: None,
            units: layout.units,
            next_unit: 0,
            input: Vec::new(),
            out: Vec::new(),
            pending: Vec::new(),
            skip_frames: 0,
            position: 0,
            eof: false,
        };
        source.mixes = mix::mixes(&source.descriptors);
        source.start_at(0)?;
        let mut stream = source.decoder.stream_info().map_err(map_err)?;
        for e in &mut stream.audio_elements {
            if mix::is_binaural(&source.descriptors, e.element_id) {
                e.channel_layout_raw = BINAURAL;
            }
        }

        let spf = if stream.samples_per_channel_in_frame > 0 {
            u64::from(stream.samples_per_channel_in_frame)
        } else {
            codec.samples_per_frame
        };
        let mut total = 0u64;
        source.starts = source
            .units
            .iter()
            .map(|u| {
                let start = total;
                if u.has_audio {
                    total += spf.saturating_sub(u.trim.0 + u.trim.1);
                }
                start
            })
            .collect();
        source.total_frames = total;

        source.info.sample_rate = source.decoder.sample_rate().unwrap_or(stream.sample_rate);
        source.info.total_frames = Some(total);
        source.stream = stream;
        source.retarget(&[], false)?;
        Ok(source)
    }

    /// Play mix presentation `id` instead of the one that fits best.
    pub(crate) fn set_mix(&mut self, id: u32) -> Result<(), DecodeError> {
        if !self.stream.mix_presentations.iter().any(|m| m.id == id) {
            return Err(DecodeError::Unsupported(format!(
                "the file has no mix presentation {id}"
            )));
        }
        self.playing_for = None;
        let before = self.wanted_mix.replace(id);
        self.retarget(&[], false).map(|_| ()).inspect_err(|_| {
            self.wanted_mix = before;
        })
    }

    /// Render for `room` from the current position on, or for headphones.
    /// Returns whether that changed the channels, and so [`Self::info`]. On
    /// an error everything stays as it was.
    pub(crate) fn set_room(
        &mut self,
        room: &[SpeakerDescriptor],
        headphones: bool,
    ) -> Result<bool, DecodeError> {
        // Asked again whenever a setting changes, a volume for one.
        let asked = Some((room.to_vec(), headphones));
        if self.playing_for == asked {
            return Ok(false);
        }
        let changed = self.retarget(room, headphones)?;
        self.playing_for = asked;
        Ok(changed)
    }

    fn retarget(
        &mut self,
        room: &[SpeakerDescriptor],
        headphones: bool,
    ) -> Result<bool, DecodeError> {
        // Headphones take the stream as it is: every channel gets a virtual
        // speaker of its own.
        let room = if headphones { &[] } else { room };
        let mix = self.pick_mix(room, headphones)?;
        let elements = self.elements_of(mix);
        let content = Content::new(&self.stream, &elements);
        let binaural = headphones && self.is_binaural(&elements);
        let layout = target::choose(content, room);

        let config = DecoderConfig {
            layout,
            mix_presentation_id: mix.map(u64::from),
            ..self.config.clone()
        };
        let iamf = self.describe(layout, mix, binaural);
        if config == self.config && self.info.iamf.as_ref() == Some(&iamf) {
            return Ok(false);
        }
        let old = std::mem::replace(&mut self.config, config);
        self.pending = vec![Vec::new(); layout.channel_count()];
        if let Err(e) = self.seek(self.position) {
            self.pending = vec![Vec::new(); old.layout.channel_count()];
            self.config = old;
            self.seek(self.position)?;
            return Err(e);
        }
        self.info.channels = layout.channel_count();
        self.info.channel_labels = target::labels(layout);
        self.info.iamf = Some(iamf);
        Ok(true)
    }

    /// The mix presentation to play: the one asked for, one made for
    /// headphones when they are on, else the one libiamf finds to fit the
    /// room best. `None` leaves it to libiamf.
    fn pick_mix(
        &self,
        room: &[SpeakerDescriptor],
        headphones: bool,
    ) -> Result<Option<u32>, DecodeError> {
        if self.wanted_mix.is_some() {
            return Ok(self.wanted_mix);
        }
        if let [only] = self.stream.mix_presentations.as_slice() {
            return Ok(Some(only.id));
        }
        if headphones {
            let ready = self.mixes.iter().find(|m| self.is_binaural(&m.elements));
            let measured = || {
                self.mixes.iter().find(|m| {
                    m.loudness
                        .iter()
                        .any(|(on, _)| *on == MeasuredOn::Headphones)
                })
            };
            if let Some(m) = ready.or_else(measured) {
                return Ok(Some(m.id));
            }
        }
        // libiamf picks when it reads the descriptors.
        let config = DecoderConfig {
            layout: target::choose(Content::new(&self.stream, &[]), room),
            mix_presentation_id: None,
            ..self.config.clone()
        };
        let mut decoder = Decoder::<i32>::new(&config).map_err(map_err)?;
        // Descriptors count as complete once something else follows.
        let input = [&self.descriptors[..], &[OBU_TEMPORAL_DELIMITER << 3, 0]].concat();
        match decoder.configure(&input).map_err(map_err)? {
            Configure::Ready { .. } => Ok(decoder
                .mix_presentation_id()
                .and_then(|id| u32::try_from(id).ok())),
            Configure::NeedMoreData { .. } => Ok(None),
        }
    }

    /// The audio elements in a mix.
    fn elements_of(&self, mix: Option<u32>) -> Vec<u32> {
        self.stream
            .mix_presentations
            .iter()
            .find(|m| Some(m.id) == mix)
            .map(|m| m.elements.iter().map(|e| e.element_id).collect())
            .unwrap_or_default()
    }

    /// Whether a mix of `elements` is ready-made for headphones.
    fn is_binaural(&self, elements: &[u32]) -> bool {
        let [only] = elements else {
            return false;
        };
        self.stream.audio_elements.iter().any(|e| {
            e.element_id == *only
                && e.element_type == ElementType::ChannelBased
                && e.channel_layout_raw == BINAURAL
        })
    }

    fn describe(&self, layout: SoundSystem, mix: Option<u32>, binaural: bool) -> IamfInfo {
        let on = if binaural {
            MeasuredOn::Headphones
        } else {
            MeasuredOn::Speakers(target::sound_system(layout))
        };
        IamfInfo {
            layout: if binaural {
                "binaural".into()
            } else {
                target::name(layout).into()
            },
            binaural,
            mix_presentation_id: mix,
            loudness_lkfs: self
                .mixes
                .iter()
                .find(|m| Some(m.id) == mix)
                .and_then(|m| m.loudness_on(on, target::channels_of)),
            mix_presentations: self
                .stream
                .mix_presentations
                .iter()
                .map(|m| MixInfo {
                    id: m.id,
                    names: self
                        .mixes
                        .iter()
                        .find(|x| x.id == m.id)
                        .map(|x| x.names.clone())
                        .unwrap_or_default(),
                })
                .collect(),
        }
    }

    pub(crate) fn info(&self) -> &MediaInfo {
        &self.info
    }

    pub(crate) fn position(&self) -> u64 {
        self.position
    }

    /// Starts a fresh decoder that reads from unit `index` on.
    fn start_at(&mut self, index: usize) -> Result<(), DecodeError> {
        self.decoder = Decoder::new(&self.config).map_err(map_err)?;
        self.input.clear();
        self.input.extend_from_slice(&self.playable);
        self.next_unit = index;
        loop {
            match self.decoder.configure(&self.input).map_err(map_err)? {
                Configure::Ready { consumed } => {
                    self.input.drain(..consumed);
                    break;
                }
                Configure::NeedMoreData { consumed } => {
                    self.input.drain(..consumed);
                    if !self.push_unit()? {
                        return Err(map_err(IamfError::Truncated));
                    }
                }
            }
        }
        self.out = vec![0; self.decoder.frame_buffer_len().map_err(map_err)?];
        Ok(())
    }

    /// Appends the next unit's bytes to the input; `false` at the end.
    fn push_unit(&mut self) -> Result<bool, DecodeError> {
        let Some(unit) = self.units.get(self.next_unit).copied() else {
            return Ok(false);
        };
        self.next_unit += 1;
        self.file
            .seek(SeekFrom::Start(unit.offset))
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        let start = self.input.len();
        self.input.resize(start + unit.len as usize, 0);
        self.file
            .read_exact(&mut self.input[start..])
            .map_err(|e| DecodeError::Decode(e.to_string()))?;
        Ok(true)
    }

    fn pending_frames(&self) -> usize {
        self.pending.first().map(Vec::len).unwrap_or(0)
    }

    /// Moves `frames` decoded frames from `out` to `pending`, dropping any
    /// still to skip after a seek.
    fn take_output(&mut self, frames: usize) {
        let channels = self.pending.len();
        let skip = (self.skip_frames as usize).min(frames);
        self.skip_frames -= skip as u64;
        for frame in self.out[..frames * channels]
            .chunks_exact(channels)
            .skip(skip)
        {
            for (ch, s) in self.pending.iter_mut().zip(frame) {
                ch.push(s.to_f32());
            }
        }
    }

    fn finish(&mut self) -> Result<(), DecodeError> {
        let frames = self.decoder.flush(&mut self.out).map_err(map_err)?;
        self.take_output(frames);
        self.eof = true;
        Ok(())
    }

    pub(crate) fn read_block(&mut self, frames: usize) -> Result<Option<AudioBlock>, DecodeError> {
        while self.pending_frames() < frames && !self.eof {
            if self.input.is_empty() && !self.push_unit()? {
                self.finish()?;
                break;
            }
            let got = match self.decoder.decode(&self.input, &mut self.out) {
                Ok(got) => got,
                // A corrupt unit is skipped rather than ending playback.
                Err(IamfError::Library {
                    code: ErrorCode::InvalidPacket,
                    ..
                }) => {
                    self.input.clear();
                    continue;
                }
                Err(e) => return Err(map_err(e)),
            };
            self.take_output(got.frames);
            if got.consumed == 0 {
                if !self.push_unit()? {
                    self.finish()?;
                }
            } else {
                self.input.drain(..got.consumed);
            }
        }

        // Never deliver more than the scan counted (the end stays exact).
        let left = self.total_frames.saturating_sub(self.position) as usize;
        let available = self.pending_frames().min(frames).min(left);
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

    pub(crate) fn seek(&mut self, frame: u64) -> Result<u64, DecodeError> {
        let target = frame.min(self.total_frames);
        for ch in &mut self.pending {
            ch.clear();
        }
        self.position = target;
        if target == self.total_frames {
            self.eof = true;
            self.skip_frames = 0;
            self.input.clear();
            return Ok(target);
        }
        // The unit holding `target`, then back by the roll distance, and on
        // to one that decoding can start at.
        let unit = self
            .starts
            .partition_point(|&s| s <= target)
            .saturating_sub(1);
        let first = unit.saturating_sub(self.roll_frames * PREROLL_FACTOR);
        let first = self.units[..=first]
            .iter()
            .rposition(|u| u.key)
            .unwrap_or(0);
        self.start_at(first)?;
        self.skip_frames = target - self.starts[first];
        self.eof = false;
        Ok(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// One OBU: header byte, size, payload.
    fn obu(kind: u8, trim: Option<(u8, u8)>, payload: &[u8]) -> Vec<u8> {
        let mut body = Vec::new();
        let mut h = kind << 3;
        if let Some((end, start)) = trim {
            h |= 0x02;
            body.extend([end, start]);
        }
        body.extend_from_slice(payload);
        let mut v = vec![h, body.len() as u8];
        v.extend(body);
        v
    }

    fn descriptors() -> Vec<u8> {
        let mut d = obu(OBU_SEQUENCE_HEADER, None, b"iamf\0\0");
        // codec_config_id 0, Opus, 960 samples per frame (LEB128 0xC0 0x07),
        // roll distance -4.
        d.extend(obu(
            OBU_CODEC_CONFIG,
            None,
            &[0, b'O', b'p', b'u', b's', 0xC0, 0x07, 0xFF, 0xFC],
        ));
        d.extend(obu(OBU_AUDIO_ELEMENT, None, &[1]));
        d.extend(obu(OBU_MIX_PRESENTATION, None, &[2]));
        d
    }

    #[test]
    fn recognises_a_standalone_sequence() {
        assert!(looks_like_iamf(&descriptors()));
        assert!(!looks_like_iamf(b"RIFF\0\0\0\0WAVE"));
        assert!(!looks_like_iamf(&[0xF8, 0x06, b'm', b'p', b'4', b'a']));
        assert!(!looks_like_iamf(&[]));
    }

    #[test]
    fn reads_the_codec_config() {
        let c = codec_config(&descriptors()).unwrap();
        assert_eq!(
            c,
            CodecConfig {
                codec: "opus".into(),
                samples_per_frame: 960,
                roll_frames: 4,
            }
        );
    }

    #[test]
    fn splits_units_at_parameter_blocks_and_repeated_substreams() {
        let desc = descriptors();
        let mut s = desc.clone();
        // Unit 1: parameter block + substreams 0 and 1, trimmed at the start.
        s.extend(obu(OBU_PARAMETER_BLOCK, None, &[9]));
        s.extend(obu(OBU_AUDIO_FRAME_ID0, Some((0, 100)), &[0xAA]));
        s.extend(obu(OBU_AUDIO_FRAME_ID0 + 1, Some((0, 100)), &[0xAB]));
        // Unit 2: no parameter block, substream 0 again.
        s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[0xAC]));
        s.extend(obu(OBU_AUDIO_FRAME_ID0 + 1, None, &[0xAD]));
        // Unit 3: temporal delimiter, explicit substream ID 0, trimmed at the end.
        s.extend(obu(OBU_TEMPORAL_DELIMITER, None, &[]));
        s.extend(obu(OBU_AUDIO_FRAME, Some((40, 0)), &[0, 0xAE]));
        // A cut-off OBU is left out.
        s.extend([OBU_AUDIO_FRAME_ID0 << 3, 50, 1, 2]);

        let layout = scan_standalone(&mut Cursor::new(&s), s.len() as u64).unwrap();
        assert_eq!(layout.descriptors, desc);
        let trims: Vec<_> = layout.units.iter().map(|u| (u.trim, u.has_audio)).collect();
        assert_eq!(
            trims,
            vec![((100, 0), true), ((0, 0), true), ((0, 40), true)]
        );
        // The units cover the stream up to the cut-off OBU, end to end.
        assert_eq!(layout.units[0].offset, desc.len() as u64);
        for w in layout.units.windows(2) {
            assert_eq!(w[0].offset + w[0].len, w[1].offset);
        }
        let last = layout.units[2];
        assert_eq!(last.offset + last.len, s.len() as u64 - 4);
    }

    #[test]
    fn metadata_and_reserved_obus_do_not_end_the_descriptors() {
        let mut desc = obu(OBU_SEQUENCE_HEADER, None, b"iamf\0\0");
        desc.extend(obu(24, None, b"metadata"));
        desc.extend(&descriptors()[8..]);
        desc.extend(obu(27, None, b"later"));
        let mut s = desc.clone();
        s.extend(obu(OBU_TEMPORAL_DELIMITER, None, &[]));
        s.extend(obu(28, None, b"later"));
        s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[1]));
        s.extend(obu(29, None, b"later"));
        s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[2]));

        let layout = scan_standalone(&mut Cursor::new(&s), s.len() as u64).unwrap();
        assert_eq!(layout.descriptors, desc);
        assert_eq!(codec_config(&desc).unwrap().codec, "opus");
        assert_eq!(layout.units.len(), 2);
        assert!(layout.units.iter().all(|u| u.has_audio && u.key));
    }

    #[test]
    fn a_delimiter_can_say_that_decoding_cannot_start_there() {
        let mut s = descriptors();
        for not_key in [0, 0x02, 0x02, 0] {
            // In a delimiter the flag is not about trimming: no fields follow.
            s.extend([OBU_TEMPORAL_DELIMITER << 3 | not_key, 0]);
            s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[1]));
        }
        let layout = scan_standalone(&mut Cursor::new(&s), s.len() as u64).unwrap();
        let keys: Vec<_> = layout.units.iter().map(|u| u.key).collect();
        assert_eq!(keys, [true, false, false, true]);
    }

    #[test]
    fn a_second_sequence_ends_the_scan() {
        let desc = descriptors();
        let mut s = desc.clone();
        s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[1]));
        s.extend(desc.clone());
        s.extend(obu(OBU_AUDIO_FRAME_ID0, None, &[2]));
        let layout = scan_standalone(&mut Cursor::new(&s), s.len() as u64).unwrap();
        assert_eq!(layout.units.len(), 1);
    }
}
