// SPDX-License-Identifier: Apache-2.0

//! The picture of what is playing: an album cover.
//!
//! Covers come from files, streams and other devices, so none is taken on
//! trust. [`Artwork::new`] goes by the bytes and not by what the source
//! calls them: only JPEG, PNG and WebP pictures are kept, up to
//! [`MAX_BYTES`] and [`MAX_SIDE`], read from the picture's own header. The
//! daemon never decodes one; the app does.

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

/// Largest picture kept, in bytes.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Largest width and height kept, in pixels. A small file can say that it
/// is huge, and would take that much memory once decoded.
pub const MAX_SIDE: u32 = 5000;

/// A picture that was checked. Cheap to clone.
#[derive(Clone)]
pub struct Artwork {
    mime: &'static str,
    id: u64,
    data: Arc<[u8]>,
}

impl Artwork {
    /// The picture in `data`, if it is one that can be shown.
    pub fn new(data: &[u8]) -> Option<Self> {
        if data.len() > MAX_BYTES {
            return None;
        }
        let (mime, (width, height)) = if data.starts_with(b"\xff\xd8\xff") {
            ("image/jpeg", jpeg_size(data)?)
        } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            ("image/png", png_size(data)?)
        } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
            ("image/webp", webp_size(data)?)
        } else {
            return None;
        };
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return None;
        }
        let mut hash = DefaultHasher::new();
        data.hash(&mut hash);
        Some(Self {
            mime,
            id: hash.finish(),
            data: data.into(),
        })
    }

    /// `image/jpeg`, `image/png` or `image/webp`.
    pub fn mime(&self) -> &'static str {
        self.mime
    }

    /// Tells this picture from the others this process has seen.
    pub fn id(&self) -> String {
        format!("{:016x}", self.id)
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

impl PartialEq for Artwork {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data) || self.data == other.data
    }
}

impl fmt::Debug for Artwork {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Artwork({}, {} bytes)", self.mime, self.data.len())
    }
}

type Size = (u32, u32);

fn be16(b: &[u8]) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(*b.first_chunk()?)))
}

fn png_size(d: &[u8]) -> Option<Size> {
    (d.get(12..16)? == b"IHDR").then_some(())?;
    let at = |i: usize| Some(u32::from_be_bytes(*d.get(i..)?.first_chunk()?));
    Some((at(16)?, at(20)?))
}

/// From the frame header, past whatever segments come before it.
fn jpeg_size(d: &[u8]) -> Option<Size> {
    let mut rest = d.get(2..)?;
    loop {
        rest = rest.strip_prefix(b"\xff")?;
        let (&marker, after) = rest.split_first()?;
        match marker {
            // Fill bytes.
            0xff => {}
            // Markers without a segment.
            0x01 | 0xd0..=0xd7 => rest = after,
            // A frame header: length, precision, height, width.
            0xc0..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => {
                return Some((be16(after.get(5..)?)?, be16(after.get(3..)?)?));
            }
            // The picture data or its end, and no frame header yet.
            0xda | 0xd9 => return None,
            _ => rest = after.get(be16(after)?.max(2) as usize..)?,
        }
    }
}

fn webp_size(d: &[u8]) -> Option<Size> {
    let le = |i: usize, n: usize| {
        let b = d.get(i..i + n)?;
        Some(b.iter().rev().fold(0u32, |v, &x| v << 8 | u32::from(x)))
    };
    match d.get(12..16)? {
        b"VP8X" => Some((le(24, 3)? + 1, le(27, 3)? + 1)),
        b"VP8L" if d.get(20) == Some(&0x2f) => {
            let bits = le(21, 4)?;
            Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
        }
        b"VP8 " if d.get(23..26) == Some(b"\x9d\x01\x2a") => {
            Some((le(26, 2)? & 0x3fff, le(28, 2)? & 0x3fff))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut d = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        d.extend(width.to_be_bytes());
        d.extend(height.to_be_bytes());
        d
    }

    fn jpeg(width: u16, height: u16) -> Vec<u8> {
        // An APP0 segment, fill bytes, then the frame header.
        let mut d = b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc2\0\x0b\x08".to_vec();
        d.extend(height.to_be_bytes());
        d.extend(width.to_be_bytes());
        d
    }

    fn webp(kind: &[u8; 4], rest: &[u8]) -> Vec<u8> {
        [b"RIFF\0\0\0\0WEBP", &kind[..], b"\0\0\0\0", rest].concat()
    }

    #[test]
    fn test_pictures_are_known_by_their_bytes() {
        assert_eq!(Artwork::new(&png(300, 200)).unwrap().mime(), "image/png");
        assert_eq!(Artwork::new(&jpeg(300, 200)).unwrap().mime(), "image/jpeg");
        assert_eq!(jpeg_size(&jpeg(300, 200)), Some((300, 200)));
        let lossy = webp(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x2c\x01\xc8\0");
        assert_eq!(webp_size(&lossy), Some((300, 200)));
        let lossless = webp(b"VP8L", b"\x2f\x2b\xc1\x31\0");
        assert_eq!(webp_size(&lossless), Some((300, 200)));
        let extended = webp(b"VP8X", b"\0\0\0\0\x2b\x01\0\xc7\0\0");
        assert_eq!(webp_size(&extended), Some((300, 200)));
        assert_eq!(Artwork::new(&extended).unwrap().mime(), "image/webp");
    }

    #[test]
    fn test_anything_else_is_refused() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>";
        for bad in [&b""[..], b"\xff\xd8\xff", b"<html>", b"GIF89a", svg] {
            assert_eq!(Artwork::new(bad), None, "{bad:?}");
        }
        assert_eq!(Artwork::new(&png(0, 10)), None);
        assert_eq!(Artwork::new(&png(MAX_SIDE + 1, 10)), None);
        assert_eq!(Artwork::new(&jpeg(10, 65_535)), None);
        let mut large = png(10, 10);
        large.resize(MAX_BYTES, 0);
        assert!(Artwork::new(&large).is_some());
        large.push(0);
        assert_eq!(Artwork::new(&large), None);
    }

    #[test]
    fn test_cut_off_headers_do_no_harm() {
        let webps = [
            &b"VP8X"[..],
            b"VP8L\0\0\0\0\x2f",
            b"VP8 \0\0\0\0\0\0\0\x9d\x01\x2a",
        ]
        .map(|k| [b"RIFF\0\0\0\0WEBP", k].concat());
        for whole in [png(9, 9), jpeg(9, 9)].iter().chain(&webps) {
            for n in 0..whole.len() {
                let _ = Artwork::new(&whole[..n]);
            }
        }
        // Segments that say they have no length.
        assert_eq!(Artwork::new(b"\xff\xd8\xff\xe0\0\0\xff\xe0\0\0"), None);
    }

    #[test]
    fn test_ids_follow_the_picture() {
        let (a, b) = (Artwork::new(&png(1, 1)), Artwork::new(&png(1, 2)));
        assert_ne!(a.as_ref().unwrap().id(), b.unwrap().id());
        assert_eq!(a, Artwork::new(&png(1, 1)));
    }
}
