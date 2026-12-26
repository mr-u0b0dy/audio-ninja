// SPDX-License-Identifier: Apache-2.0

//! CASTV2 framing: a 4-byte big-endian length, then a `CastMessage` protobuf.
//!
//! `CastMessage` has seven fields, so it is read and written here rather than
//! with a protobuf crate:
//!
//! | field | name | type |
//! |---|---|---|
//! | 1 | `protocol_version` | enum, 0 = CASTV2_1_0 |
//! | 2 | `source_id` | string |
//! | 3 | `destination_id` | string |
//! | 4 | `namespace` | string |
//! | 5 | `payload_type` | enum, 0 = string, 1 = binary |
//! | 6 | `payload_utf8` | string |
//! | 7 | `payload_binary` | bytes |

use thiserror::Error;

/// The longest message either side may send.
pub const MAX_MESSAGE: usize = 65_536;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ProtoError {
    #[error("a Cast message of {0} bytes is too long")]
    TooLong(usize),
    #[error("not a Cast message: {0}")]
    Malformed(&'static str),
}

/// One message on a Cast channel. Audio Ninja only sends string payloads; a
/// binary payload that arrives leaves `payload` empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CastMessage {
    pub source: String,
    pub destination: String,
    pub namespace: String,
    pub payload: String,
}

fn put_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_string(field: u8, s: &str, out: &mut Vec<u8>) {
    out.push(field << 3 | 2);
    put_varint(s.len() as u64, out);
    out.extend_from_slice(s.as_bytes());
}

fn take_varint(b: &mut &[u8]) -> Result<u64, ProtoError> {
    let mut v = 0u64;
    for i in 0..10 {
        let (&byte, rest) = b
            .split_first()
            .ok_or(ProtoError::Malformed("it ends early"))?;
        *b = rest;
        v |= u64::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(v);
        }
    }
    Err(ProtoError::Malformed("bad number"))
}

fn take<'a>(b: &mut &'a [u8], n: u64) -> Result<&'a [u8], ProtoError> {
    let n = usize::try_from(n)
        .ok()
        .filter(|n| *n <= b.len())
        .ok_or(ProtoError::Malformed("it ends early"))?;
    let (head, rest) = b.split_at(n);
    *b = rest;
    Ok(head)
}

impl CastMessage {
    /// The message with its length in front, ready to send.
    pub fn frame(&self) -> Result<Vec<u8>, ProtoError> {
        let mut out = vec![0; 4];
        out.extend_from_slice(&[1 << 3, 0]); // protocol_version
        put_string(2, &self.source, &mut out);
        put_string(3, &self.destination, &mut out);
        put_string(4, &self.namespace, &mut out);
        out.extend_from_slice(&[5 << 3, 0]); // payload_type
        put_string(6, &self.payload, &mut out);
        let len = out.len() - 4;
        if len > MAX_MESSAGE {
            return Err(ProtoError::TooLong(len));
        }
        out[..4].copy_from_slice(&(len as u32).to_be_bytes());
        Ok(out)
    }

    /// Read the protobuf (without its length). Unknown fields are skipped.
    pub fn decode(mut b: &[u8]) -> Result<Self, ProtoError> {
        let mut msg = Self::default();
        while !b.is_empty() {
            let key = take_varint(&mut b)?;
            let bytes = match key & 7 {
                0 => {
                    take_varint(&mut b)?;
                    continue;
                }
                1 => take(&mut b, 8)?,
                2 => {
                    let n = take_varint(&mut b)?;
                    take(&mut b, n)?
                }
                5 => take(&mut b, 4)?,
                _ => return Err(ProtoError::Malformed("unknown field type")),
            };
            let into = match key {
                0x12 => &mut msg.source,
                0x1a => &mut msg.destination,
                0x22 => &mut msg.namespace,
                0x32 => &mut msg.payload,
                _ => continue,
            };
            *into = std::str::from_utf8(bytes)
                .map_err(|_| ProtoError::Malformed("text is not UTF-8"))?
                .to_string();
        }
        Ok(msg)
    }

    /// Take the first whole message off the front of `buf`, if there is one.
    pub fn take_from(buf: &mut Vec<u8>) -> Result<Option<Self>, ProtoError> {
        let Some(head) = buf.first_chunk::<4>() else {
            return Ok(None);
        };
        let len = u32::from_be_bytes(*head) as usize;
        if len > MAX_MESSAGE {
            return Err(ProtoError::TooLong(len));
        }
        if buf.len() < 4 + len {
            return Ok(None);
        }
        let msg = Self::decode(&buf[4..4 + len])?;
        buf.drain(..4 + len);
        Ok(Some(msg))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message() -> CastMessage {
        CastMessage {
            source: "s".into(),
            destination: "receiver-0".into(),
            namespace: "n".into(),
            payload: "{}".into(),
        }
    }

    #[test]
    fn test_frame_bytes() {
        // Written out by hand from the protobuf wire format.
        let mut want = vec![0, 0, 0, 26];
        want.extend_from_slice(b"\x08\x00\x12\x01s\x1a\x0areceiver-0\x22\x01n\x28\x00\x32\x02{}");
        assert_eq!(message().frame().unwrap(), want);
    }

    #[test]
    fn test_round_trip_in_pieces() {
        let long = CastMessage {
            payload: "x".repeat(300),
            ..message()
        };
        let mut wire = message().frame().unwrap();
        wire.extend(long.frame().unwrap());
        let mut buf = Vec::new();
        let mut got = Vec::new();
        for b in wire {
            buf.push(b);
            got.extend(CastMessage::take_from(&mut buf).unwrap());
        }
        assert_eq!(got, [message(), long]);
        assert!(buf.is_empty());
    }

    #[test]
    fn test_skips_unknown_and_binary_fields() {
        let mut b = message().frame().unwrap().split_off(4);
        b.extend_from_slice(b"\x3a\x03\xff\xfe\xfd"); // payload_binary
        b.extend_from_slice(b"\x40\x96\x01"); // field 8, varint
        b.extend_from_slice(b"\x4d\x00\x00\x00\x00"); // field 9, 32-bit
        b.extend_from_slice(b"\x51\x00\x00\x00\x00\x00\x00\x00\x00"); // field 10, 64-bit
        assert_eq!(CastMessage::decode(&b).unwrap(), message());
    }

    #[test]
    fn test_refuses_bad_messages() {
        let whole = message().frame().unwrap().split_off(4);
        // Cut in the middle of the payload.
        assert!(CastMessage::decode(&whole[..whole.len() - 1]).is_err());
        assert!(CastMessage::decode(b"\x12\xff\xff\xff\xff\x0f").is_err());
        assert!(CastMessage::decode(&[0xff; 11]).is_err());
        assert!(CastMessage::decode(b"\x12\x01\xff").is_err(), "not UTF-8");
        assert!(CastMessage::decode(b"\x13").is_err(), "a group");
        let mut huge = 65_537u32.to_be_bytes().to_vec();
        assert_eq!(
            CastMessage::take_from(&mut huge),
            Err(ProtoError::TooLong(65_537))
        );
        let long = CastMessage {
            payload: "x".repeat(MAX_MESSAGE),
            ..message()
        };
        assert!(matches!(long.frame(), Err(ProtoError::TooLong(_))));
    }
}
