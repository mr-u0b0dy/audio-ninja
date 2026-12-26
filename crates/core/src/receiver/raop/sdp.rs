// SPDX-License-Identifier: Apache-2.0

//! The session description in `ANNOUNCE`: which codec, and whether the
//! audio is encrypted.

use super::audio::{AlacConfig, Format};

/// What a sender wants to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Announcement {
    pub format: Format,
    /// What the sender calls itself, when it says.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SdpError {
    /// Encrypted for a speaker that holds Apple's key.
    #[error("the audio is encrypted for licensed AirPlay speakers")]
    Encrypted,
    #[error("the codec {0} is not supported")]
    Codec(String),
    #[error("not a session description this receiver understands")]
    Malformed,
}

/// Longest sender name kept, in characters.
const MAX_NAME: usize = 64;

pub fn parse(body: &[u8]) -> Result<Announcement, SdpError> {
    let text = String::from_utf8_lossy(body);
    let mut name = None;
    let mut audio = false;
    let mut payload = None;
    let mut rtpmap: Option<&str> = None;
    let mut fmtp: Option<&str> = None;
    let mut encrypted = false;
    for line in text.lines() {
        let Some((kind, value)) = line.trim_end().split_once('=') else {
            continue;
        };
        match kind {
            "i" if !audio => {
                let n: String = value
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_NAME)
                    .collect();
                name = (!n.is_empty()).then_some(n);
            }
            "m" => {
                // `m=audio 0 RTP/AVP 96`; anything after another medium
                // (video) is not ours.
                if audio {
                    break;
                }
                audio = value.starts_with("audio ");
                payload = value.split_whitespace().nth(3);
            }
            "a" if audio => {
                let (key, v) = value.split_once(':').unwrap_or((value, ""));
                // `96 AppleLossless`: only for the payload type announced.
                let ours = || {
                    let (pt, rest) = v.split_once(' ')?;
                    (Some(pt) == payload).then(|| rest.trim())
                };
                match key {
                    "rtpmap" => rtpmap = rtpmap.or_else(ours),
                    "fmtp" => fmtp = fmtp.or_else(ours),
                    "rsaaeskey" | "fpaeskey" | "mfiaeskey" | "aesiv" => encrypted = true,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !audio {
        return Err(SdpError::Malformed);
    }
    if encrypted {
        return Err(SdpError::Encrypted);
    }
    let map = rtpmap.ok_or(SdpError::Malformed)?;
    let mut parts = map.split('/');
    let codec = parts.next().unwrap_or_default().trim();
    let format = if codec.eq_ignore_ascii_case("AppleLossless") {
        let config = fmtp
            .and_then(AlacConfig::from_fmtp)
            .ok_or(SdpError::Malformed)?;
        Format::Alac(config)
    } else if codec.eq_ignore_ascii_case("L16") {
        let mut number = |default: Option<u32>| match parts.next() {
            None => default,
            Some(v) => v.trim().parse::<u32>().ok(),
        };
        let rate = number(Some(44_100));
        let channels = number(Some(1));
        match (rate, channels) {
            (Some(rate @ 8_000..=192_000), Some(channels @ 1..=2)) => Format::Pcm {
                rate,
                channels: channels as u8,
            },
            _ => return Err(SdpError::Malformed),
        }
    } else {
        let codec: String = codec.chars().filter(|c| c.is_ascii_graphic()).collect();
        return Err(SdpError::Codec(codec.chars().take(32).collect()));
    };
    Ok(Announcement { format, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALAC: &str = "v=0\r\no=iTunes 3413821438 0 IN IP4 192.168.1.9\r\ns=iTunes\r\n\
        i=Priya's phone\r\nc=IN IP4 192.168.1.20\r\nt=0 0\r\nm=audio 0 RTP/AVP 96\r\n\
        a=rtpmap:96 AppleLossless\r\na=fmtp:96 352 0 16 40 10 14 2 255 0 0 44100\r\n";

    #[test]
    fn test_apple_lossless() {
        let a = parse(ALAC.as_bytes()).unwrap();
        assert_eq!(a.name.as_deref(), Some("Priya's phone"));
        let Format::Alac(c) = &a.format else {
            panic!("{a:?}")
        };
        assert_eq!(
            (c.frame_length, c.bit_depth, c.channels, c.rate),
            (352, 16, 2, 44_100)
        );
        assert_eq!((a.format.rate(), a.format.channels()), (44_100, 2));
    }

    #[test]
    fn test_pcm() {
        let sdp = "v=0\nm=audio 0 RTP/AVP 96\na=rtpmap:96 L16/44100/2\n";
        assert_eq!(
            parse(sdp.as_bytes()).unwrap().format,
            Format::Pcm {
                rate: 44_100,
                channels: 2
            }
        );
    }

    #[test]
    fn test_encrypted_audio_is_refused_by_name() {
        for key in ["rsaaeskey:abcd", "fpaeskey:abcd", "aesiv:abcd"] {
            let sdp = format!("{ALAC}a={key}\r\n");
            assert_eq!(parse(sdp.as_bytes()), Err(SdpError::Encrypted), "{key}");
        }
    }

    #[test]
    fn test_other_codecs_and_nonsense() {
        let aac = ALAC.replace("AppleLossless", "mpeg4-generic/44100/2");
        assert_eq!(
            parse(aac.as_bytes()),
            Err(SdpError::Codec("mpeg4-generic".into()))
        );
        for bad in [
            "",
            "v=0\r\n",
            "m=video 0 RTP/AVP 97\r\na=rtpmap:97 H264\r\n",
            "m=audio 0 RTP/AVP 96\r\n",
            "m=audio 0 RTP/AVP 96\r\na=rtpmap:96 AppleLossless\r\n",
            "m=audio 0 RTP/AVP 96\r\na=rtpmap:97 L16/44100/2\r\n",
            "m=audio 0 RTP/AVP 96\r\na=rtpmap:96 L16/44100/9\r\n",
            "m=audio 0 RTP/AVP 96\r\na=rtpmap:96 L16/1/2\r\n",
        ] {
            assert_eq!(parse(bad.as_bytes()), Err(SdpError::Malformed), "{bad}");
        }
    }
}
