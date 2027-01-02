// SPDX-License-Identifier: Apache-2.0

//! The boxes of an ISO BMFF (MP4) file, from ISO/IEC 14496-12.

use std::io::{Read, Seek, SeekFrom};

/// Largest `moov` or `moof` box read into memory.
const MAX_META_BOX: u64 = 64 * 1024 * 1024;

/// Whether `head` (the first bytes of a file) starts with an ISO BMFF box
/// that files usually open with.
#[cfg(feature = "iamf")]
pub(crate) fn looks_like_mp4(head: &[u8]) -> bool {
    head.len() >= 8 && matches!(&head[4..8], b"ftyp" | b"styp" | b"moov")
}

pub(crate) struct BoxHeader {
    pub kind: [u8; 4],
    /// Offset of the box's first byte.
    pub start: u64,
    /// Size of the header (8 or 16 bytes).
    pub header: u64,
    /// Whole box size including the header.
    pub size: u64,
}

/// Reads the box header at the reader's position; `None` at end of file.
pub(crate) fn read_header<R: Read + Seek>(
    r: &mut R,
    file_len: u64,
) -> std::io::Result<Option<BoxHeader>> {
    let start = r.stream_position()?;
    if start + 8 > file_len {
        return Ok(None);
    }
    let mut h = [0u8; 8];
    r.read_exact(&mut h)?;
    let mut size = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
    let kind = [h[4], h[5], h[6], h[7]];
    let mut header = 8;
    if size == 1 {
        let mut l = [0u8; 8];
        r.read_exact(&mut l)?;
        size = u64::from_be_bytes(l);
        header = 16;
    } else if size == 0 {
        size = file_len - start;
    }
    if size < header {
        return Err(invalid("box smaller than its header"));
    }
    Ok(Some(BoxHeader {
        kind,
        start,
        header,
        size,
    }))
}

fn invalid(msg: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidData, msg.to_string())
}

pub(crate) fn read_box<R: Read + Seek>(r: &mut R, h: &BoxHeader) -> std::io::Result<Vec<u8>> {
    let len = h.size - h.header;
    if len > MAX_META_BOX {
        return Err(invalid("metadata box too large"));
    }
    r.seek(SeekFrom::Start(h.start + h.header))?;
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

/// Child boxes of an in-memory box payload: `(type, payload)`.
pub(crate) fn children(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut out = Vec::new();
    while data.len() >= 8 {
        let mut size = u64::from(u32::from_be_bytes([data[0], data[1], data[2], data[3]]));
        let kind = [data[4], data[5], data[6], data[7]];
        let mut header = 8usize;
        if size == 1 {
            if data.len() < 16 {
                break;
            }
            size = u64::from_be_bytes(data[8..16].try_into().expect("8 bytes"));
            header = 16;
        } else if size == 0 {
            size = data.len() as u64;
        }
        if size < header as u64 || size > data.len() as u64 {
            break;
        }
        let size = size as usize;
        out.push((kind, &data[header..size]));
        data = &data[size..];
    }
    out
}

pub(crate) fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(data)
        .into_iter()
        .find(|(k, _)| k == kind)
        .map(|(_, p)| p)
}

/// Big-endian field reader over a box payload.
pub(crate) struct Fields<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Fields<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.data.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    #[cfg(feature = "iamf")]
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_be_bytes(b.try_into().expect("4 bytes")))
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|b| u64::from_be_bytes(b.try_into().expect("8 bytes")))
    }
    /// Full box version and flags.
    pub(crate) fn version_flags(&mut self) -> Option<(u8, u32)> {
        let v = self.u32()?;
        Some(((v >> 24) as u8, v & 0x00ff_ffff))
    }
}
