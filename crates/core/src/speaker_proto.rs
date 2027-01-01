// SPDX-License-Identifier: Apache-2.0

//! The Audio Ninja speaker protocol, version 1.
//!
//! **Control** (UDP, speaker → daemon): a 6-byte header (`ANSP`, version,
//! 0) followed by a JSON [`Control`] message. A speaker sends `hello` every
//! second; the daemon answers `welcome` and streams to the address the
//! hellos come from. A speaker that stays silent for a few seconds is
//! forgotten; `bye` forgets it at once. A `hello` lists the `codecs` the
//! speaker decodes; one that lists none takes PCM. It may ask for what it
//! wants to hear with `mode` (a [`RenderMode`](crate::listener::RenderMode))
//! and `facing`; one that does not plays the channel it is wired to. With
//! `latency_ms` it says how slow its output is, and the daemon sends that
//! much earlier. With `battery` (`{"percent": 72, "charging": false}`) a speaker
//! that runs on one says how full it is; `charging` is left out where that isn't
//! known. The `welcome` repeats the `mode` the daemon understood, so a speaker can tell
//! an older daemon, which sends it one channel or nothing.
//!
//! **Media** (UDP, daemon → speaker): RTP version 2. The payload type says
//! what is inside:
//!
//! | type | payload |
//! |---|---|
//! | 96 | one channel, 16-bit big-endian PCM (L16) |
//! | 97 | one channel, one Opus packet (RFC 6716) |
//! | 98 | left and right interleaved, L16 |
//! | 99 | left and right, one Opus packet |
//!
//! Opus goes only to speakers that list `opus`, always at a sample rate of
//! 48000; two channels go only to speakers whose `mode` asks for a mix. The
//! RTP timestamp counts frames. A one-byte header extension (RFC 8285,
//! profile `0xBEDE`) carries element 1, 16 bytes, big-endian:
//!
//! | bytes | field |
//! |---|---|
//! | 0–7 | presentation time of the first frame, daemon clock, ns |
//! | 8–11 | sample rate |
//! | 12–13 | epoch: changes when queued audio must be dropped (seek, pause) |
//! | 14–15 | reserved, zero |
//!
//! The daemon clock is the one its time-sync service (see
//! [`crate::timesync`]) answers with.

use serde::{Deserialize, Deserializer, Serialize};
use thiserror::Error;

use crate::battery::Charge;

pub const MAGIC: [u8; 4] = *b"ANSP";
pub const VERSION: u8 = 1;
pub const CONTROL_HEADER_LEN: usize = 6;
/// Larger control datagrams are refused.
pub const MAX_CONTROL_LEN: usize = 1024;
/// Payload type of one-channel L16 packets.
pub const PAYLOAD_TYPE: u8 = 96;
/// Payload type of one-channel Opus packets.
pub const PAYLOAD_TYPE_OPUS: u8 = 97;
/// Payload type of stereo L16 packets.
pub const PAYLOAD_TYPE_STEREO: u8 = 98;
/// Payload type of stereo Opus packets.
pub const PAYLOAD_TYPE_OPUS_STEREO: u8 = 99;
/// The rate Opus packets are timed and played at.
pub const OPUS_RATE: u32 = 48_000;
/// What a speaker built from this crate decodes, as `hello` lists it.
pub const CODECS: [&str; 2] = ["pcm", "opus"];
/// Samples in an L16 packet, over all its channels: 10 ms of one channel
/// at 48 kHz, 5 ms of two. 960 payload bytes keep packets well inside an MTU.
pub const FRAMES_PER_PACKET: usize = 480;
/// Larger media payloads are refused.
pub const MAX_FRAMES_PER_PACKET: usize = 2048;
const RTP_HEADER_LEN: usize = 12;
const EXT_PROFILE: u16 = 0xBEDE;
const EXT_ID: u8 = 1;
const EXT_DATA_LEN: usize = 16;
/// Element header + data, padded to whole 32-bit words.
const EXT_WORDS: usize = (1 + EXT_DATA_LEN).div_ceil(4);
const MAX_ID_LEN: usize = 64;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtoError {
    #[error("not an Audio Ninja speaker packet")]
    BadMagic,
    #[error("unsupported protocol version {0}")]
    Version(u8),
    #[error("packet too short or too long")]
    Length,
    #[error("malformed control message: {0}")]
    Control(String),
    #[error("not an Audio Ninja media packet: {0}")]
    Media(&'static str),
}

/// Control messages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    Hello {
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        version: String,
        /// Codecs the speaker decodes. Speakers from before Opus send none
        /// and take PCM.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        codecs: Vec<String>,
        /// What the speaker asks to hear, as
        /// [`RenderMode`](crate::listener::RenderMode) writes it. Text here,
        /// so a mode this version does not know costs the mode, not the
        /// speaker.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        /// Which way the listener faces, in degrees to the right of the
        /// layout's front.
        #[serde(default, skip_serializing_if = "is_zero")]
        facing: i16,
        /// How long the speaker's output needs from being handed audio until
        /// it is heard. 0 if it is not known, or the speaker does not say.
        #[serde(default, skip_serializing_if = "is_zero")]
        latency_ms: u16,
        /// How full the speaker's battery is, if it has one and says so. One that
        /// makes no sense costs the battery, not the speaker.
        #[serde(
            default,
            deserialize_with = "charge",
            skip_serializing_if = "Option::is_none"
        )]
        battery: Option<Charge>,
    },
    Welcome {
        /// Port of the daemon's time-sync service (same host).
        timesync_port: u16,
        /// Rate the stream currently runs at, if one is open.
        #[serde(default)]
        sample_rate: Option<u32>,
        /// The `mode` of the speaker's hello, if the daemon understood one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
    },
    Bye {
        id: String,
    },
}

fn charge<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Charge>, D::Error> {
    let said = serde_json::Value::deserialize(d)?;
    let said: Option<Charge> = serde_json::from_value(said).ok();
    Ok(said.and_then(|c| Charge::new(c.percent, c.charging)))
}

fn is_zero<T: Default + PartialEq>(x: &T) -> bool {
    *x == T::default()
}

/// A speaker id is safe to show and to put in a sink id: 1–64 characters
/// of letters, digits, `-`, `_` and `.`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn encode_control(msg: &Control) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&MAGIC);
    out.push(VERSION);
    out.push(0);
    serde_json::to_writer(&mut out, msg).expect("control messages serialise");
    out
}

pub fn decode_control(b: &[u8]) -> Result<Control, ProtoError> {
    if b.len() < CONTROL_HEADER_LEN || b.len() > MAX_CONTROL_LEN {
        return Err(ProtoError::Length);
    }
    if b[..4] != MAGIC {
        return Err(ProtoError::BadMagic);
    }
    if b[4] != VERSION {
        return Err(ProtoError::Version(b[4]));
    }
    let msg: Control = serde_json::from_slice(&b[CONTROL_HEADER_LEN..])
        .map_err(|e| ProtoError::Control(e.to_string()))?;
    match &msg {
        Control::Hello { id, .. } | Control::Bye { id } if !valid_id(id) => {
            Err(ProtoError::Control(format!("invalid speaker id {id:?}")))
        }
        _ => Ok(msg),
    }
}

/// The audio in a media packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payload {
    /// 16-bit samples of one channel.
    Pcm(Vec<i16>),
    /// One Opus packet, one channel.
    Opus(Vec<u8>),
    /// 16-bit samples, left and right interleaved.
    PcmStereo(Vec<i16>),
    /// One Opus packet, left and right.
    OpusStereo(Vec<u8>),
}

impl Payload {
    /// 16-bit samples of one or two (interleaved) channels.
    pub fn pcm(samples: Vec<i16>, channels: usize) -> Self {
        match channels {
            2 => Payload::PcmStereo(samples),
            _ => Payload::Pcm(samples),
        }
    }

    /// An Opus packet of one or two channels.
    pub fn opus(packet: Vec<u8>, channels: usize) -> Self {
        match channels {
            2 => Payload::OpusStereo(packet),
            _ => Payload::Opus(packet),
        }
    }

    /// 1, or 2 for left and right.
    pub fn channels(&self) -> usize {
        match self {
            Payload::Pcm(_) | Payload::Opus(_) => 1,
            Payload::PcmStereo(_) | Payload::OpusStereo(_) => 2,
        }
    }

    pub fn is_opus(&self) -> bool {
        matches!(self, Payload::Opus(_) | Payload::OpusStereo(_))
    }

    /// The RTP payload type it is sent as.
    pub fn payload_type(&self) -> u8 {
        match self {
            Payload::Pcm(_) => PAYLOAD_TYPE,
            Payload::Opus(_) => PAYLOAD_TYPE_OPUS,
            Payload::PcmStereo(_) => PAYLOAD_TYPE_STEREO,
            Payload::OpusStereo(_) => PAYLOAD_TYPE_OPUS_STEREO,
        }
    }

    /// Frames the payload plays for: 0 for an Opus packet that is not one.
    pub fn frames(&self) -> usize {
        match self {
            Payload::Pcm(s) => s.len(),
            Payload::PcmStereo(s) => s.len() / 2,
            Payload::Opus(p) | Payload::OpusStereo(p) => {
                opus_pure::packet::samples_48k(p).unwrap_or(0)
            }
        }
    }
}

/// One media packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPacket {
    pub sequence: u16,
    /// Frames since the stream started (wraps).
    pub timestamp: u32,
    pub ssrc: u32,
    /// Set on the first packet after a flush.
    pub marker: bool,
    /// When the first frame is heard, daemon clock, ns.
    pub pts_ns: i64,
    pub sample_rate: u32,
    pub epoch: u16,
    pub payload: Payload,
}

impl MediaPacket {
    /// Frames the packet plays for.
    pub fn frames(&self) -> usize {
        self.payload.frames()
    }

    pub fn encode(&self, out: &mut Vec<u8>) {
        out.clear();
        out.push(0x80 | 0x10); // version 2, extension
        out.push(u8::from(self.marker) << 7 | self.payload.payload_type());
        out.extend_from_slice(&self.sequence.to_be_bytes());
        out.extend_from_slice(&self.timestamp.to_be_bytes());
        out.extend_from_slice(&self.ssrc.to_be_bytes());
        out.extend_from_slice(&EXT_PROFILE.to_be_bytes());
        out.extend_from_slice(&(EXT_WORDS as u16).to_be_bytes());
        out.push(EXT_ID << 4 | (EXT_DATA_LEN as u8 - 1));
        out.extend_from_slice(&self.pts_ns.to_be_bytes());
        out.extend_from_slice(&self.sample_rate.to_be_bytes());
        out.extend_from_slice(&self.epoch.to_be_bytes());
        out.extend_from_slice(&[0, 0]);
        out.resize(RTP_HEADER_LEN + 4 + EXT_WORDS * 4, 0);
        match &self.payload {
            Payload::Pcm(samples) | Payload::PcmStereo(samples) => {
                for s in samples {
                    out.extend_from_slice(&s.to_be_bytes());
                }
            }
            Payload::Opus(packet) | Payload::OpusStereo(packet) => out.extend_from_slice(packet),
        }
    }

    pub fn decode(b: &[u8]) -> Result<Self, ProtoError> {
        if b.len() < RTP_HEADER_LEN + 4 {
            return Err(ProtoError::Length);
        }
        if b[0] >> 6 != 2 {
            return Err(ProtoError::Media("not RTP version 2"));
        }
        if b[0] & 0x10 == 0 {
            return Err(ProtoError::Media("no header extension"));
        }
        let csrc = (b[0] & 0x0F) as usize * 4;
        let (opus, channels) = match b[1] & 0x7F {
            PAYLOAD_TYPE => (false, 1),
            PAYLOAD_TYPE_OPUS => (true, 1),
            PAYLOAD_TYPE_STEREO => (false, 2),
            PAYLOAD_TYPE_OPUS_STEREO => (true, 2),
            _ => return Err(ProtoError::Media("unexpected payload type")),
        };
        let be16 = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
        let be32 = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let ext = RTP_HEADER_LEN + csrc;
        if b.len() < ext + 4 || be16(ext) != EXT_PROFILE {
            return Err(ProtoError::Media("no one-byte header extension"));
        }
        let ext_end = ext + 4 + be16(ext + 2) as usize * 4;
        if b.len() < ext_end {
            return Err(ProtoError::Length);
        }

        let mut i = ext + 4;
        let mut data = None;
        while i < ext_end {
            let h = b[i];
            if h == 0 {
                i += 1; // padding
                continue;
            }
            let (id, len) = (h >> 4, (h & 0x0F) as usize + 1);
            if id == 15 || i + 1 + len > ext_end {
                break;
            }
            if id == EXT_ID && len == EXT_DATA_LEN {
                data = Some(i + 1);
            }
            i += 1 + len;
        }
        let d = data.ok_or(ProtoError::Media("no presentation time"))?;

        let sample_rate = be32(d + 8);
        let payload = &b[ext_end..];
        let payload = if opus {
            if sample_rate != OPUS_RATE {
                return Err(ProtoError::Media("Opus at a rate other than 48000"));
            }
            Payload::opus(payload.to_vec(), channels)
        } else {
            if !payload.len().is_multiple_of(2 * channels) {
                return Err(ProtoError::Length);
            }
            let samples = payload.as_chunks::<2>().0.iter();
            Payload::pcm(samples.map(|&c| i16::from_be_bytes(c)).collect(), channels)
        };
        if opus && payload.frames() == 0 {
            return Err(ProtoError::Media("not an Opus packet"));
        }
        if payload.frames() > MAX_FRAMES_PER_PACKET {
            return Err(ProtoError::Length);
        }
        let mut pts = [0u8; 8];
        pts.copy_from_slice(&b[d..d + 8]);
        Ok(Self {
            sequence: be16(2),
            timestamp: be32(4),
            ssrc: be32(8),
            marker: b[1] & 0x80 != 0,
            pts_ns: i64::from_be_bytes(pts),
            sample_rate,
            epoch: be16(d + 12),
            payload,
        })
    }
}

/// An `f32` sample as L16.
pub fn to_l16(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

pub fn from_l16(x: i16) -> f32 {
    x as f32 / i16::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> MediaPacket {
        MediaPacket {
            sequence: 65_535,
            timestamp: 4_000_000_000,
            ssrc: 0xDEAD_BEEF,
            marker: true,
            pts_ns: -1_234_567_890_123,
            sample_rate: 48_000,
            epoch: 7,
            payload: Payload::Pcm(vec![0, 1, -1, i16::MAX, i16::MIN]),
        }
    }

    #[test]
    fn test_media_round_trip_and_layout() {
        let mut buf = Vec::new();
        packet().encode(&mut buf);
        assert_eq!(buf[0], 0x90);
        assert_eq!(buf[1], 0x80 | 96);
        assert_eq!(&buf[12..16], &[0xBE, 0xDE, 0, 5]);
        assert_eq!(buf[16], 0x1F);
        assert_eq!(buf.len(), 12 + 4 + 20 + 10);
        assert_eq!(&buf[36..38], &[0, 0], "payload is big-endian");
        assert_eq!(MediaPacket::decode(&buf).unwrap(), packet());
    }

    #[test]
    fn test_media_rejects_bad_packets() {
        let mut buf = Vec::new();
        packet().encode(&mut buf);
        for (i, v, why) in [
            (0, 0x40, "version"),
            (0, 0x80, "no extension"),
            (1, 100, "payload type"),
            (12, 0x00, "profile"),
        ] {
            let mut b = buf.clone();
            b[i] = v;
            assert!(MediaPacket::decode(&b).is_err(), "{why}");
        }
        assert!(
            MediaPacket::decode(&buf[..buf.len() - 1]).is_err(),
            "odd payload"
        );
        assert!(MediaPacket::decode(&buf[..20]).is_err(), "truncated");
        let mut b = buf.clone();
        b[16] = 0x2F; // element id 2, not ours
        assert_eq!(
            MediaPacket::decode(&b),
            Err(ProtoError::Media("no presentation time"))
        );
    }

    #[test]
    fn test_opus_media_round_trip() {
        let mut enc =
            opus_pure::OpusEncoder::new(48_000, 1, opus_pure::Application::Audio).unwrap();
        let mut opus = vec![0u8; 1200];
        let n = enc.encode(&[0.1; 960], 960, &mut opus).unwrap();
        opus.truncate(n);
        let p = MediaPacket {
            payload: Payload::Opus(opus),
            ..packet()
        };
        assert_eq!(p.frames(), 960);
        let mut buf = Vec::new();
        p.encode(&mut buf);
        assert_eq!(buf[1], 0x80 | 97);
        assert_eq!(buf.len(), 36 + n);
        assert_eq!(MediaPacket::decode(&buf).unwrap(), p);

        // An empty payload, no frames, 60 ms (over the limit), wrong rate.
        assert!(MediaPacket::decode(&buf[..36]).is_err());
        let with = |payload: &[u8]| [&buf[..36], payload].concat();
        assert!(MediaPacket::decode(&with(&[0xFB, 0x00])).is_err());
        assert!(MediaPacket::decode(&with(&[0xFB, 0x03, 0, 0, 0])).is_err());
        let mut b = buf.clone();
        b[25..29].copy_from_slice(&44_100u32.to_be_bytes());
        assert_eq!(
            MediaPacket::decode(&b),
            Err(ProtoError::Media("Opus at a rate other than 48000"))
        );
    }

    #[test]
    fn test_control_round_trip() {
        let hello = Control::Hello {
            id: "kitchen-left".into(),
            name: "Kitchen left".into(),
            version: "0.1.0".into(),
            codecs: CODECS.map(String::from).to_vec(),
            mode: None,
            facing: 0,
            latency_ms: 0,
            battery: None,
        };
        let b = encode_control(&hello);
        assert_eq!(&b[..6], b"ANSP\x01\x00");
        assert_eq!(decode_control(&b).unwrap(), hello);
        let text = String::from_utf8(b[6..].to_vec()).unwrap();
        for silent in ["mode", "facing", "latency", "battery"] {
            assert!(!text.contains(silent), "{text}");
        }
        // A speaker from before Opus lists no codecs, and asks for nothing.
        let old =
            b"ANSP\x01\x00{\"type\":\"hello\",\"id\":\"a\",\"name\":\"A\",\"version\":\"0.1.0\"}";
        match decode_control(old).unwrap() {
            Control::Hello {
                codecs,
                mode,
                facing,
                latency_ms,
                ..
            } => {
                assert!(codecs.is_empty() && mode.is_none());
                assert_eq!((facing, latency_ms), (0, 0));
            }
            m => panic!("{m:?}"),
        }
        let welcome = Control::Welcome {
            timesync_port: 9123,
            sample_rate: Some(48_000),
            mode: None,
        };
        assert_eq!(decode_control(&encode_control(&welcome)).unwrap(), welcome);
    }

    #[test]
    fn test_a_hello_asks_for_each_mode() {
        use crate::listener::RenderMode;
        for (mode, text) in [
            (RenderMode::Channel("SL".into()), "channel:SL"),
            (RenderMode::StereoZone, "stereo_zone"),
            (RenderMode::Binaural, "binaural"),
        ] {
            let hello = Control::Hello {
                id: "phone".into(),
                name: "Phone".into(),
                version: "0.2.0".into(),
                codecs: vec![],
                mode: Some(mode.to_string()),
                facing: -90,
                latency_ms: 210,
                battery: None,
            };
            let b = encode_control(&hello);
            let json: serde_json::Value = serde_json::from_slice(&b[6..]).unwrap();
            assert_eq!(json["mode"], text);
            assert_eq!(json["facing"], -90);
            assert_eq!(json["latency_ms"], 210);
            assert_eq!(decode_control(&b).unwrap(), hello);
            assert_eq!(text.parse(), Ok(mode));

            let welcome = Control::Welcome {
                timesync_port: 1,
                sample_rate: None,
                mode: Some(text.into()),
            };
            assert_eq!(decode_control(&encode_control(&welcome)).unwrap(), welcome);
        }
        // A daemon from before modes ignores what it does not know, as this
        // one ignores what a later speaker adds.
        let later =
            b"ANSP\x01\x00{\"type\":\"hello\",\"id\":\"a\",\"mode\":\"ambisonic\",\"colour\":50}";
        match decode_control(later).unwrap() {
            Control::Hello { mode, .. } => assert_eq!(mode.as_deref(), Some("ambisonic")),
            m => panic!("{m:?}"),
        }
    }

    #[test]
    fn test_a_hello_says_how_full_the_battery_is() {
        let hello = |battery| Control::Hello {
            id: "patio".into(),
            name: "Patio".into(),
            version: "0.2.0".into(),
            codecs: vec![],
            mode: None,
            facing: 0,
            latency_ms: 0,
            battery,
        };
        for (percent, charging, text) in [
            (72, Some(false), r#"{"percent":72,"charging":false}"#),
            (100, Some(true), r#"{"percent":100,"charging":true}"#),
            (5, None, r#"{"percent":5}"#),
        ] {
            let hello = hello(Charge::new(percent, charging));
            let b = encode_control(&hello);
            let json = String::from_utf8_lossy(&b[6..]).into_owned();
            assert!(json.contains(&format!("\"battery\":{text}")), "{json}");
            assert_eq!(decode_control(&b), Ok(hello));
        }
        // What can't be a charge is none. The speaker plays on.
        for odd in [
            "50",
            "null",
            "{}",
            r#"{"percent":101}"#,
            r#"{"percent":"full"}"#,
        ] {
            let said = format!("{{\"type\":\"hello\",\"id\":\"patio\",\"name\":\"Patio\",\"version\":\"0.2.0\",\"battery\":{odd}}}");
            let b = [b"ANSP\x01\x00", said.as_bytes()].concat();
            assert_eq!(decode_control(&b), Ok(hello(None)), "{odd}");
        }
    }

    #[test]
    fn test_stereo_media_round_trip() {
        let p = MediaPacket {
            payload: Payload::PcmStereo(vec![1, -1, 2, -2, 3, -3]),
            ..packet()
        };
        assert_eq!((p.frames(), p.payload.channels()), (3, 2));
        let mut buf = Vec::new();
        p.encode(&mut buf);
        assert_eq!(buf[1], 0x80 | 98);
        assert_eq!(&buf[36..40], &[0, 1, 0xFF, 0xFF], "left, then right");
        assert_eq!(MediaPacket::decode(&buf).unwrap(), p);
        // Half a frame.
        assert_eq!(
            MediaPacket::decode(&buf[..buf.len() - 2]),
            Err(ProtoError::Length)
        );

        let mut enc =
            opus_pure::OpusEncoder::new(48_000, 2, opus_pure::Application::Audio).unwrap();
        let mut opus = vec![0u8; 1200];
        let n = enc.encode(&[0.1; 1920], 960, &mut opus).unwrap();
        opus.truncate(n);
        let p = MediaPacket {
            payload: Payload::OpusStereo(opus),
            ..packet()
        };
        assert_eq!((p.frames(), p.payload.channels()), (960, 2));
        p.encode(&mut buf);
        assert_eq!(buf[1], 0x80 | 99);
        assert_eq!(MediaPacket::decode(&buf).unwrap(), p);
    }

    #[test]
    fn test_control_rejects_bad_messages() {
        assert_eq!(decode_control(b"ANTS\x01\x00{}"), Err(ProtoError::BadMagic));
        assert_eq!(
            decode_control(b"ANSP\x02\x00{}"),
            Err(ProtoError::Version(2))
        );
        assert!(decode_control(b"ANSP\x01\x00{\"type\":\"dance\"}").is_err());
        let bad_id = encode_control(&Control::Bye { id: "a/b".into() });
        assert!(decode_control(&bad_id).is_err());
        assert!(decode_control(&vec![b'A'; 2000]).is_err());
        assert!(valid_id("living.room_2-L"));
        assert!(!valid_id("") && !valid_id(&"x".repeat(65)) && !valid_id("a b"));
    }

    #[test]
    fn test_l16() {
        assert_eq!(to_l16(2.0), i16::MAX);
        assert_eq!(to_l16(-0.5), -16384);
        assert!((from_l16(to_l16(0.25)) - 0.25).abs() < 1e-4);
    }
}
