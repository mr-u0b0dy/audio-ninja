//! Plain Rust versions of libiamf's enums and stream information.

use audio_ninja_iamf_sys as sys;

/// Output loudspeaker layouts libiamf renders to (ITU-R BS.2051 sound
/// systems plus IAMF's extensions). Names give the speaker counts as
/// `front/side.LFE.height` (e.g. 7.1.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SoundSystem {
    /// 1.0 (IAMF extension).
    Mono,
    /// 2.0 (BS.2051 sound system A, 0+2+0).
    Stereo,
    /// 5.1 (sound system B, 0+5+0).
    Surround5_1,
    /// 5.1.2 (sound system C, 2+5+0).
    Surround5_1_2,
    /// 5.1.4 (sound system D, 4+5+0).
    Surround5_1_4,
    /// 5.1.4 plus one bottom speaker (sound system E, 4+5+1).
    SoundSystemE,
    /// 7.1.3 with two LFE (sound system F, 3+7+0).
    SoundSystemF,
    /// 9.1.4 (sound system G, 4+9+0).
    Surround9_1_4,
    /// 22.2 (sound system H, 9+10+3).
    Surround22_2,
    /// 7.1 (sound system I, 0+7+0).
    Surround7_1,
    /// 7.1.4 (sound system J, 4+7+0).
    Surround7_1_4,
    /// 7.1.2 (IAMF extension, 2+7+0).
    Surround7_1_2,
    /// 3.1.2 (IAMF extension, 2+3+0).
    Surround3_1_2,
    /// 9.1.6 (IAMF extension, 6+9+0).
    Surround9_1_6,
    /// 7.1.5.4 (IAMF extension, 5+7+4).
    Surround7_1_5_4,
}

impl SoundSystem {
    /// Every layout, in libiamf's order.
    pub const ALL: [SoundSystem; 15] = [
        Self::Stereo,
        Self::Surround5_1,
        Self::Surround5_1_2,
        Self::Surround5_1_4,
        Self::SoundSystemE,
        Self::SoundSystemF,
        Self::Surround9_1_4,
        Self::Surround22_2,
        Self::Surround7_1,
        Self::Surround7_1_4,
        Self::Surround7_1_2,
        Self::Surround3_1_2,
        Self::Mono,
        Self::Surround9_1_6,
        Self::Surround7_1_5_4,
    ];

    pub(crate) fn raw(self) -> sys::IAMF_SoundSystem {
        match self {
            Self::Stereo => sys::SOUND_SYSTEM_A,
            Self::Surround5_1 => sys::SOUND_SYSTEM_B,
            Self::Surround5_1_2 => sys::SOUND_SYSTEM_C,
            Self::Surround5_1_4 => sys::SOUND_SYSTEM_D,
            Self::SoundSystemE => sys::SOUND_SYSTEM_E,
            Self::SoundSystemF => sys::SOUND_SYSTEM_F,
            Self::Surround9_1_4 => sys::SOUND_SYSTEM_G,
            Self::Surround22_2 => sys::SOUND_SYSTEM_H,
            Self::Surround7_1 => sys::SOUND_SYSTEM_I,
            Self::Surround7_1_4 => sys::SOUND_SYSTEM_J,
            Self::Surround7_1_2 => sys::SOUND_SYSTEM_EXT_712,
            Self::Surround3_1_2 => sys::SOUND_SYSTEM_EXT_312,
            Self::Mono => sys::SOUND_SYSTEM_MONO,
            Self::Surround9_1_6 => sys::SOUND_SYSTEM_EXT_916,
            Self::Surround7_1_5_4 => sys::SOUND_SYSTEM_EXT_7154,
        }
    }

    /// Output channels for this layout, as libiamf counts them.
    pub fn channel_count(self) -> usize {
        // SAFETY: pure function of a valid enum value.
        let n = unsafe { sys::IAMF_layout_sound_system_channels_count(self.raw()) };
        usize::try_from(n).unwrap_or(0)
    }
}

/// IAMF profiles (IAMF v2.0 section 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Profile {
    /// Simple profile.
    Simple,
    /// Base profile.
    Base,
    /// Base-Enhanced profile.
    BaseEnhanced,
    /// Base-Advanced profile.
    BaseAdvanced,
    /// Advanced-1 profile.
    Advanced1,
    /// Advanced-2 profile.
    Advanced2,
}

impl Profile {
    pub(crate) fn raw(self) -> sys::IA_Profile {
        match self {
            Self::Simple => sys::IA_PROFILE_SIMPLE,
            Self::Base => sys::IA_PROFILE_BASE,
            Self::BaseEnhanced => sys::IA_PROFILE_BASE_ENHANCED,
            Self::BaseAdvanced => sys::IA_PROFILE_BASE_ADVANCED,
            Self::Advanced1 => sys::IA_PROFILE_ADVANCED_1,
            Self::Advanced2 => sys::IA_PROFILE_ADVANCED_2,
        }
    }

    fn from_raw(raw: sys::IA_Profile) -> Option<Self> {
        Some(match raw {
            sys::IA_PROFILE_SIMPLE => Self::Simple,
            sys::IA_PROFILE_BASE => Self::Base,
            sys::IA_PROFILE_BASE_ENHANCED => Self::BaseEnhanced,
            sys::IA_PROFILE_BASE_ADVANCED => Self::BaseAdvanced,
            sys::IA_PROFILE_ADVANCED_1 => Self::Advanced1,
            sys::IA_PROFILE_ADVANCED_2 => Self::Advanced2,
            _ => return None,
        })
    }
}

/// Codec of an audio element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Codec {
    /// Opus.
    Opus,
    /// AAC-LC (not decoded by this build).
    Aac,
    /// FLAC.
    Flac,
    /// Linear PCM.
    Pcm,
    /// Unknown or unset.
    Unknown,
}

impl Codec {
    fn from_raw(raw: i64) -> Self {
        match raw {
            r if r == i64::from(sys::IAMF_CODEC_OPUS) => Self::Opus,
            r if r == i64::from(sys::IAMF_CODEC_AAC) => Self::Aac,
            r if r == i64::from(sys::IAMF_CODEC_FLAC) => Self::Flac,
            r if r == i64::from(sys::IAMF_CODEC_PCM) => Self::Pcm,
            _ => Self::Unknown,
        }
    }
}

/// Kind of audio element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ElementType {
    /// Channel-based (a loudspeaker bed).
    ChannelBased,
    /// Scene-based (ambisonics).
    SceneBased,
    /// Object-based.
    ObjectBased,
    /// Unknown.
    Unknown,
}

impl ElementType {
    fn from_raw(raw: i64) -> Self {
        match raw {
            r if r == i64::from(sys::AUDIO_ELEMENT_CHANNEL_BASED) => Self::ChannelBased,
            r if r == i64::from(sys::AUDIO_ELEMENT_SCENE_BASED) => Self::SceneBased,
            r if r == i64::from(sys::AUDIO_ELEMENT_OBJECT_BASED) => Self::ObjectBased,
            _ => Self::Unknown,
        }
    }
}

/// One audio element in the stream.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioElementInfo {
    /// Audio element ID.
    pub element_id: u32,
    /// Codec it is coded with.
    pub codec: Codec,
    /// Element kind.
    pub element_type: ElementType,
    /// libiamf's `IAChannelLayoutType` value for channel-based elements.
    pub channel_layout_raw: i32,
    /// Channels in the element.
    pub num_channels: u32,
}

/// How one audio element appears in a mix presentation.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementPresentationInfo {
    /// Audio element ID.
    pub element_id: u32,
    /// libiamf's headphones rendering mode value.
    pub headphones_mode_raw: i32,
    /// libiamf's binaural filter profile value.
    pub binaural_profile_raw: i32,
    /// Allowed gain offset range in dB (min, max), if the stream gives one.
    pub gain_offset_range_db: Option<(f32, f32)>,
}

/// One mix presentation in the stream.
#[derive(Debug, Clone, PartialEq)]
pub struct MixPresentationInfo {
    /// Mix presentation ID.
    pub id: u32,
    /// The audio elements it mixes.
    pub elements: Vec<ElementPresentationInfo>,
}

/// Stream information, copied out of libiamf after configuration.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StreamInfo {
    /// Largest frame libiamf outputs, in samples per channel.
    pub max_frame_size: u32,
    /// Primary profile signalled by the stream.
    pub primary_profile: Option<Profile>,
    /// Additional profile signalled by the stream.
    pub additional_profile: Option<Profile>,
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Samples per channel in one coded frame.
    pub samples_per_channel_in_frame: u32,
    /// Audio elements.
    pub audio_elements: Vec<AudioElementInfo>,
    /// Mix presentations.
    pub mix_presentations: Vec<MixPresentationInfo>,
}

/// Reads `count` items from a C array that may be null.
///
/// # Safety
/// If `ptr` is non-null it must point to `count` valid items.
unsafe fn c_slice<'a, T>(ptr: *const T, count: u32) -> &'a [T] {
    if ptr.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: guaranteed by the caller.
        unsafe { std::slice::from_raw_parts(ptr, count as usize) }
    }
}

impl StreamInfo {
    /// Copies libiamf's stream information.
    ///
    /// # Safety
    /// `raw` must come from `IAMF_decoder_get_stream_info` and not be freed yet.
    // C enums are `int` on MSVC and `unsigned int` elsewhere when no value is
    // negative, so some of these casts are no-ops on one platform only.
    #[allow(clippy::unnecessary_cast)]
    pub(crate) unsafe fn from_raw(raw: &sys::IAMF_StreamInfo) -> Self {
        let s = &raw.iamf_stream_info;
        // SAFETY: libiamf sizes the arrays by the counts next to them.
        let elements = unsafe { c_slice(s.audio_elements, s.audio_element_count) };
        // SAFETY: as above.
        let mixes = unsafe { c_slice(s.mix_presentations, s.mix_presentation_count) };
        Self {
            max_frame_size: raw.max_frame_size,
            primary_profile: Profile::from_raw(s.primary_profile),
            additional_profile: Profile::from_raw(s.additional_profile),
            sample_rate: s.sampling_rate as u32,
            samples_per_channel_in_frame: s.samples_per_channel_in_frame,
            audio_elements: elements
                .iter()
                .map(|e| AudioElementInfo {
                    element_id: e.element_id,
                    codec: Codec::from_raw(e.codec_id as i64),
                    element_type: ElementType::from_raw(e.element_type as i64),
                    channel_layout_raw: e.channel_layout as i32,
                    num_channels: e.num_channels,
                })
                .collect(),
            mix_presentations: mixes
                .iter()
                .map(|m| MixPresentationInfo {
                    id: m.id,
                    // SAFETY: sized by num_audio_elements.
                    elements: unsafe { c_slice(m.elements, m.num_audio_elements) }
                        .iter()
                        .map(|e| ElementPresentationInfo {
                            element_id: e.eid,
                            headphones_mode_raw: e.mode as i32,
                            binaural_profile_raw: e.profile as i32,
                            gain_offset_range_db: if e.gain_offset_range.is_null() {
                                None
                            } else {
                                // SAFETY: non-null pointer to one range.
                                let r = unsafe { &*e.gain_offset_range };
                                Some((r.min, r.max))
                            },
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// Reads an unsigned LEB128 value (IAMF `leb128()`), returning it and its length.
fn leb128(data: &[u8]) -> Option<(u64, usize)> {
    let mut value: u64 = 0;
    for (i, &byte) in data.iter().enumerate().take(8) {
        value |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some((value, i + 1));
        }
    }
    None
}

/// Length of the longest prefix of `data` made of whole OBUs.
///
/// If an OBU size cannot be parsed (corrupt data), the rest of the input is
/// counted as whole so that libiamf sees it and reports the error.
pub(crate) fn complete_obus_len(data: &[u8]) -> usize {
    let mut pos = 0;
    while pos < data.len() {
        let rest = &data[pos + 1..];
        let (size, n) = match leb128(rest) {
            Some(v) => v,
            // Size still arriving (continuation bytes only so far).
            None if rest.len() < 8 => return pos,
            None => return data.len(),
        };
        let end = match usize::try_from(size)
            .ok()
            .and_then(|s| (pos + 1 + n).checked_add(s))
        {
            Some(end) => end,
            None => return data.len(),
        };
        if end > data.len() {
            return pos;
        }
        pos = end;
    }
    pos
}

/// IAMF `OBU_IA_Codec_Config` type.
const OBU_CODEC_CONFIG: u8 = 0;
/// Codec IDs this build cannot decode, with display names.
const UNSUPPORTED_CODECS: [(&[u8; 4], &str); 1] = [(b"mp4a", "AAC-LC")];

/// Walks the OBUs at the start of `data` and returns the name of the first
/// codec in a Codec Config OBU that this build does not decode.
///
/// Stops quietly at anything it cannot parse; libiamf reports real errors.
pub(crate) fn unsupported_codec_in(data: &[u8]) -> Option<&'static str> {
    let mut pos = 0;
    // The descriptors come first; a few dozen OBUs is plenty.
    for _ in 0..64 {
        let header = *data.get(pos)?;
        let obu_type = header >> 3;
        let trimming = header & 0x02 != 0;
        let extension = header & 0x01 != 0;
        let (size, n) = leb128(data.get(pos + 1..)?)?;
        let payload_start = pos + 1 + n;
        let payload_end = payload_start.checked_add(usize::try_from(size).ok()?)?;
        if obu_type == OBU_CODEC_CONFIG {
            let mut p = payload_start;
            if trimming {
                for _ in 0..2 {
                    let (_, m) = leb128(data.get(p..payload_end)?)?;
                    p += m;
                }
            }
            if extension {
                let (ext, m) = leb128(data.get(p..payload_end)?)?;
                p += m + usize::try_from(ext).ok()?;
            }
            let (_codec_config_id, m) = leb128(data.get(p..payload_end)?)?;
            p += m;
            let codec_id = data.get(p..p + 4)?;
            for (fourcc, name) in UNSUPPORTED_CODECS {
                if codec_id == fourcc {
                    return Some(name);
                }
            }
        }
        pos = payload_end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_counts_match_the_layout_names() {
        assert_eq!(SoundSystem::Mono.channel_count(), 1);
        assert_eq!(SoundSystem::Stereo.channel_count(), 2);
        assert_eq!(SoundSystem::Surround5_1.channel_count(), 6);
        assert_eq!(SoundSystem::Surround5_1_2.channel_count(), 8);
        assert_eq!(SoundSystem::Surround5_1_4.channel_count(), 10);
        assert_eq!(SoundSystem::Surround7_1.channel_count(), 8);
        assert_eq!(SoundSystem::Surround7_1_2.channel_count(), 10);
        assert_eq!(SoundSystem::Surround7_1_4.channel_count(), 12);
        assert_eq!(SoundSystem::Surround3_1_2.channel_count(), 6);
        assert_eq!(SoundSystem::Surround9_1_6.channel_count(), 16);
        assert_eq!(SoundSystem::Surround22_2.channel_count(), 24);
        for ss in SoundSystem::ALL {
            assert!(ss.channel_count() > 0, "{ss:?}");
        }
    }

    #[test]
    fn leb128_decodes() {
        assert_eq!(leb128(&[0x05]), Some((5, 1)));
        assert_eq!(leb128(&[0xe5, 0x8e, 0x26]), Some((624_485, 3)));
        assert_eq!(leb128(&[0x80]), None);
        assert_eq!(leb128(&[]), None);
    }

    #[test]
    fn complete_obus_len_stops_before_a_partial_obu() {
        let td = [0x10u8, 0x00]; // header + size 0
        let frame = {
            let mut f = vec![0x30u8, 0x80, 0x01]; // size 128 in two bytes
            f.extend(std::iter::repeat_n(0xAA, 128));
            f
        };
        let stream: Vec<u8> = [&td[..], &frame, &td].concat();
        assert_eq!(complete_obus_len(&stream), stream.len());
        assert_eq!(complete_obus_len(&stream[..2]), 2);
        assert_eq!(complete_obus_len(&stream[..3]), 2, "header only");
        assert_eq!(complete_obus_len(&stream[..4]), 2, "size cut short");
        assert_eq!(complete_obus_len(&stream[..100]), 2, "payload cut short");
        assert_eq!(complete_obus_len(&stream[..133]), 133);
        assert_eq!(complete_obus_len(&[]), 0);
        // Corrupt size: never ends; hand everything to libiamf.
        assert_eq!(
            complete_obus_len(&[0x30, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
            10
        );
    }

    fn codec_config_obu(fourcc: &[u8; 4]) -> Vec<u8> {
        // header: type 0, no flags; payload: codec_config_id 0, then the 4CC
        // and a few more bytes of config we don't read.
        let payload: Vec<u8> = [&[0u8][..], fourcc, &[0, 0, 0, 0]].concat();
        let mut obu = vec![OBU_CODEC_CONFIG << 3, payload.len() as u8];
        obu.extend(payload);
        obu
    }

    #[test]
    fn finds_aac_codec_config() {
        // A sequence header OBU (type 31) first, then the codec config.
        let mut data = vec![31 << 3, 6, b'i', b'a', b'm', b'f', 0, 0];
        data.extend(codec_config_obu(b"mp4a"));
        assert_eq!(unsupported_codec_in(&data), Some("AAC-LC"));
    }

    #[test]
    fn ignores_supported_codecs_and_garbage() {
        assert_eq!(unsupported_codec_in(&codec_config_obu(b"Opus")), None);
        assert_eq!(unsupported_codec_in(&codec_config_obu(b"fLaC")), None);
        assert_eq!(unsupported_codec_in(&codec_config_obu(b"ipcm")), None);
        assert_eq!(unsupported_codec_in(&[]), None);
        assert_eq!(unsupported_codec_in(&[0xff; 3]), None);
    }
}
