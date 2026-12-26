// SPDX-License-Identifier: Apache-2.0

//! The UDP packets of an AirPlay 1 session. All look like RTP: a first byte
//! of `0x80`, a type, a sequence number and four bytes of RTP time.
//!
//! | type | port | what |
//! |---|---|---|
//! | 82, 83 | timing | our time request, the sender's answer |
//! | 84 | control | sync: which frame is heard at which time |
//! | 85, 86 | control | our request to send packets again, the answer |
//! | 96 | audio | audio |

const TIMING_REQUEST: u8 = 82;
const TIMING_REPLY: u8 = 83;
const SYNC: u8 = 84;
const RESEND_REQUEST: u8 = 85;
const RESEND_REPLY: u8 = 86;
const AUDIO: u8 = 96;
/// Set on the second byte: RTP's marker bit.
const MARKER: u8 = 0x80;

const RTP_HEADER: usize = 12;
/// Largest audio payload taken: far above an uncompressed 4096-frame one.
const MAX_PAYLOAD: usize = 20 * 1024;

/// An audio packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audio<'a> {
    pub seq: u16,
    pub rtp_time: u32,
    pub payload: &'a [u8],
}

/// At the sender's time `ntp`, the frame `heard` is heard; the next audio
/// packet starts at frame `next`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sync {
    pub heard: u32,
    pub ntp: u64,
    pub next: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control<'a> {
    Sync(Sync),
    /// A packet sent again.
    Resent(Audio<'a>),
}

/// The sender's answer to a [`timing_request`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimingReply {
    /// Our `transmit` time, sent back.
    pub origin: u64,
    pub received: u64,
    pub transmitted: u64,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The type of a packet, if it is one of these.
fn kind(b: &[u8]) -> Option<u8> {
    match b {
        [v, t, ..] if v >> 6 == 2 => Some(t & !MARKER),
        _ => None,
    }
}

pub fn parse_audio(b: &[u8]) -> Option<Audio<'_>> {
    if kind(b)? != AUDIO {
        return None;
    }
    let payload = b.get(RTP_HEADER..)?;
    if payload.is_empty() || payload.len() > MAX_PAYLOAD {
        return None;
    }
    Some(Audio {
        seq: u16_at(b, 2)?,
        rtp_time: u32_at(b, 4)?,
        payload,
    })
}

pub fn parse_control(b: &[u8]) -> Option<Control<'_>> {
    match kind(b)? {
        SYNC => Some(Control::Sync(Sync {
            heard: u32_at(b, 4)?,
            ntp: u64_at(b, 8)?,
            next: u32_at(b, 16)?,
        })),
        // The whole audio packet follows the first four bytes.
        RESEND_REPLY => Some(Control::Resent(parse_audio(b.get(4..)?)?)),
        _ => None,
    }
}

pub fn parse_timing(b: &[u8]) -> Option<TimingReply> {
    if kind(b)? != TIMING_REPLY {
        return None;
    }
    Some(TimingReply {
        origin: u64_at(b, 8)?,
        received: u64_at(b, 16)?,
        transmitted: u64_at(b, 24)?,
    })
}

/// Ask the sender what time it is.
pub fn timing_request(transmit: u64) -> [u8; 32] {
    let mut b = [0; 32];
    b[0] = 0x80;
    b[1] = TIMING_REQUEST | MARKER;
    b[3] = 7;
    b[24..].copy_from_slice(&transmit.to_be_bytes());
    b
}

/// Ask for `count` packets from `first` on again.
pub fn resend_request(first: u16, count: u16) -> [u8; 8] {
    let mut b = [0x80, RESEND_REQUEST | MARKER, 0, 1, 0, 0, 0, 0];
    b[4..6].copy_from_slice(&first.to_be_bytes());
    b[6..].copy_from_slice(&count.to_be_bytes());
    b
}

/// NTP time (seconds and 2⁻³² fractions) in ns.
pub fn ntp_to_ns(ntp: u64) -> i64 {
    let ns = (u128::from(ntp) * 1_000_000_000) >> 32;
    ns as i64
}

/// The other way around, for times from 0 on.
pub fn ns_to_ntp(ns: i64) -> u64 {
    let ns = ns.max(0) as u128;
    ((ns << 32) / 1_000_000_000) as u64
}

/// The sender's side, for tests and simulated senders.
#[doc(hidden)]
pub mod sender {
    use super::*;

    pub fn audio(seq: u16, rtp_time: u32, first: bool, payload: &[u8]) -> Vec<u8> {
        let mut b = vec![0x80, AUDIO | if first { MARKER } else { 0 }];
        b.extend(seq.to_be_bytes());
        b.extend(rtp_time.to_be_bytes());
        b.extend([0xde, 0xad, 0xbe, 0xef]);
        b.extend(payload);
        b
    }

    pub fn resent(audio: &[u8]) -> Vec<u8> {
        let mut b = vec![0x80, RESEND_REPLY | MARKER, 0, 1];
        b.extend(audio);
        b
    }

    pub fn sync(s: Sync, first: bool) -> Vec<u8> {
        let mut b = vec![if first { 0x90 } else { 0x80 }, SYNC | MARKER, 0, 7];
        b.extend(s.heard.to_be_bytes());
        b.extend(s.ntp.to_be_bytes());
        b.extend(s.next.to_be_bytes());
        b
    }

    /// The answer to `request`, received and sent at `now`.
    pub fn timing_reply(request: &[u8], now: u64) -> Option<Vec<u8>> {
        if kind(request)? != TIMING_REQUEST {
            return None;
        }
        let mut b = vec![0x80, TIMING_REPLY | MARKER, 0, 7, 0, 0, 0, 0];
        b.extend(request.get(24..32)?);
        b.extend(now.to_be_bytes());
        b.extend(now.to_be_bytes());
        Some(b)
    }

    /// The first packet and the count a resend request asks for.
    pub fn parse_resend_request(b: &[u8]) -> Option<(u16, u16)> {
        (kind(b)? == RESEND_REQUEST).then_some(())?;
        Some((u16_at(b, 4)?, u16_at(b, 6)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_audio() {
        // Marker bit set: the first packet after RECORD or FLUSH.
        let b = [
            0x80, 0xe0, 0x51, 0x79, 0x77, 0xd0, 0xbf, 0x3d, 1, 2, 3, 4, 0xaa, 0xbb,
        ];
        assert_eq!(
            parse_audio(&b),
            Some(Audio {
                seq: 0x5179,
                rtp_time: 0x77d0_bf3d,
                payload: &[0xaa, 0xbb]
            })
        );
        assert_eq!(parse_audio(&b[..12]), None, "no audio in it");
        assert_eq!(parse_control(&b), None);
        let mut again = vec![0x80, 0xd6, 0, 1];
        again.extend(b);
        let Some(Control::Resent(a)) = parse_control(&again) else {
            panic!()
        };
        assert_eq!((a.seq, a.payload), (0x5179, &[0xaa, 0xbb][..]));
    }

    #[test]
    fn test_sync() {
        let b = [
            0x90, 0xd4, 0, 7, 0, 1, 0, 0, 0x83, 0xaa, 0x7e, 0x80, 0x80, 0, 0, 0, 0, 2, 0x58, 0x88,
        ];
        assert_eq!(
            parse_control(&b),
            Some(Control::Sync(Sync {
                heard: 0x0001_0000,
                ntp: 0x83aa_7e80_8000_0000,
                next: 0x0002_5888,
            }))
        );
        assert_eq!(parse_control(&b[..19]), None);
    }

    #[test]
    fn test_requests_have_the_layout_senders_read() {
        let t = timing_request(0x0102_0304_0506_0708);
        assert_eq!(&t[..8], [0x80, 0xd2, 0, 7, 0, 0, 0, 0]);
        assert_eq!(&t[24..], [1, 2, 3, 4, 5, 6, 7, 8]);
        let reply = sender::timing_reply(&t, 99).unwrap();
        assert_eq!(
            parse_timing(&reply),
            Some(TimingReply {
                origin: 0x0102_0304_0506_0708,
                received: 99,
                transmitted: 99
            })
        );
        assert_eq!(
            resend_request(0x1234, 3),
            [0x80, 0xd5, 0, 1, 0x12, 0x34, 0, 3]
        );
    }

    #[test]
    fn test_ntp_time() {
        assert_eq!(ntp_to_ns(0x0000_0001_8000_0000), 1_500_000_000);
        for ns in [0, 1_500_000_000, 3_976_000_000_123_456_789] {
            assert!((ntp_to_ns(ns_to_ntp(ns)) - ns).abs() <= 1, "{ns}");
        }
        assert!(ntp_to_ns(u64::MAX) > 0, "fits");
    }
}
