// SPDX-License-Identifier: Apache-2.0

//! The packets of NTP-style time synchronisation. Who sends them when is up to the program: see
//! `audio_ninja::timesync` for the daemon and for speakers on a computer.
//!
//! Both datagrams are 36 bytes, so the responder cannot be used to amplify
//! traffic. Layout (big-endian):
//!
//! | bytes | field |
//! |---|---|
//! | 0–3 | magic `ANTS` |
//! | 4 | version (1) |
//! | 5 | kind (1 request, 2 response) |
//! | 6–7 | reserved, zero |
//! | 8–11 | sequence number |
//! | 12–19 | `t1` (client send, client clock, ns) |
//! | 20–27 | `t2` (server receive, server clock, ns; 0 in requests) |
//! | 28–35 | `t3` (server send, server clock, ns; 0 in requests) |

use std::time::Duration;

use thiserror::Error;

pub const MAGIC: [u8; 4] = *b"ANTS";
pub const VERSION: u8 = 1;
pub const PACKET_LEN: usize = 36;

#[derive(Debug, Error)]
pub enum TimeSyncError {
    #[error("not a time-sync packet")]
    BadMagic,
    #[error("unsupported time-sync version {0}")]
    BadVersion(u8),
    #[error("malformed time-sync packet")]
    Malformed,
    #[error("no response within {0:?}")]
    Timeout(Duration),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PacketKind {
    Request = 1,
    Response = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSyncPacket {
    pub kind: PacketKind,
    pub seq: u32,
    pub t1: i64,
    pub t2: i64,
    pub t3: i64,
}

impl TimeSyncPacket {
    pub fn request(seq: u32, t1: i64) -> Self {
        Self {
            kind: PacketKind::Request,
            seq,
            t1,
            t2: 0,
            t3: 0,
        }
    }

    pub fn encode(&self) -> [u8; PACKET_LEN] {
        let mut b = [0u8; PACKET_LEN];
        b[0..4].copy_from_slice(&MAGIC);
        b[4] = VERSION;
        b[5] = self.kind as u8;
        b[8..12].copy_from_slice(&self.seq.to_be_bytes());
        b[12..20].copy_from_slice(&self.t1.to_be_bytes());
        b[20..28].copy_from_slice(&self.t2.to_be_bytes());
        b[28..36].copy_from_slice(&self.t3.to_be_bytes());
        b
    }

    pub fn decode(b: &[u8]) -> Result<Self, TimeSyncError> {
        if b.len() < 4 || b[0..4] != MAGIC {
            return Err(TimeSyncError::BadMagic);
        }
        if b.len() != PACKET_LEN {
            return Err(TimeSyncError::Malformed);
        }
        if b[4] != VERSION {
            return Err(TimeSyncError::BadVersion(b[4]));
        }
        let kind = match b[5] {
            1 => PacketKind::Request,
            2 => PacketKind::Response,
            _ => return Err(TimeSyncError::Malformed),
        };
        let i64_at = |at: usize| i64::from_be_bytes(b[at..at + 8].try_into().unwrap());
        Ok(Self {
            kind,
            seq: u32::from_be_bytes(b[8..12].try_into().unwrap()),
            t1: i64_at(12),
            t2: i64_at(20),
            t3: i64_at(28),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_codec_round_trip() {
        let p = TimeSyncPacket {
            kind: PacketKind::Response,
            seq: 7,
            t1: -5,
            t2: i64::MAX,
            t3: 123_456_789,
        };
        let bytes = p.encode();
        assert_eq!(bytes.len(), PACKET_LEN);
        assert_eq!(&bytes[0..4], b"ANTS");
        assert_eq!(TimeSyncPacket::decode(&bytes).unwrap(), p);
    }

    #[test]
    fn test_decode_rejects_garbage() {
        assert!(matches!(
            TimeSyncPacket::decode(b"nope"),
            Err(TimeSyncError::BadMagic)
        ));
        let mut b = TimeSyncPacket::request(1, 2).encode();
        assert!(matches!(
            TimeSyncPacket::decode(&b[..20]),
            Err(TimeSyncError::Malformed)
        ));
        b[4] = 9;
        assert!(matches!(
            TimeSyncPacket::decode(&b),
            Err(TimeSyncError::BadVersion(9))
        ));
        b[4] = VERSION;
        b[5] = 3;
        assert!(matches!(
            TimeSyncPacket::decode(&b),
            Err(TimeSyncError::Malformed)
        ));
    }
}
