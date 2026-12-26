// SPDX-License-Identifier: Apache-2.0

//! Finds the IAMF track in an ISO BMFF (MP4) file.
//!
//! Written from ISO/IEC 14496-12 (box layout, sample tables, movie
//! fragments) and IAMF v1.1.0 section 6 (ISOBMFF encapsulation): an `iamf`
//! sample entry carries the descriptor OBUs in its `iacb` box, and each
//! sample is one temporal unit. Both plain files (`stbl`) and fragmented
//! files (`moof`/`trun`) are read. Only box headers and the `moov`/`moof`
//! boxes are loaded; sample data stays on disk.

use std::io::{Read, Seek, SeekFrom};

/// Byte range of one sample (one IAMF temporal unit) in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SampleRange {
    pub offset: u64,
    pub len: u64,
    /// A sync sample: decoding can start here.
    pub key: bool,
}

/// The IAMF track of an MP4 file.
#[derive(Debug)]
pub(crate) struct IamfTrack {
    /// The descriptor OBUs from the `iacb` box.
    pub descriptors: Vec<u8>,
    /// Samples in decode order.
    pub samples: Vec<SampleRange>,
}

/// Largest `moov` or `moof` box read into memory.
const MAX_META_BOX: u64 = 64 * 1024 * 1024;

/// Whether `head` (the first bytes of a file) starts with an ISO BMFF box
/// that files usually open with.
pub(crate) fn looks_like_mp4(head: &[u8]) -> bool {
    head.len() >= 8 && matches!(&head[4..8], b"ftyp" | b"styp" | b"moov")
}

struct BoxHeader {
    kind: [u8; 4],
    /// Offset of the box's first byte.
    start: u64,
    /// Size of the header (8 or 16 bytes).
    header: u64,
    /// Whole box size including the header.
    size: u64,
}

/// Reads the box header at the reader's position; `None` at end of file.
fn read_header<R: Read + Seek>(r: &mut R, file_len: u64) -> std::io::Result<Option<BoxHeader>> {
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

/// Child boxes of an in-memory box payload: `(type, payload)`.
fn children(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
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

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    children(data)
        .into_iter()
        .find(|(k, _)| k == kind)
        .map(|(_, p)| p)
}

/// Big-endian field reader over a box payload.
struct Fields<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Fields<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.data.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_be_bytes(b.try_into().expect("4 bytes")))
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8)
            .map(|b| u64::from_be_bytes(b.try_into().expect("8 bytes")))
    }
    /// Full box version and flags.
    fn version_flags(&mut self) -> Option<(u8, u32)> {
        let v = self.u32()?;
        Some(((v >> 24) as u8, v & 0x00ff_ffff))
    }
}

/// Reads an unsigned LEB128 value.
fn leb128(f: &mut Fields<'_>) -> Option<u64> {
    let mut value = 0u64;
    for i in 0..8 {
        let b = f.u8()?;
        value |= u64::from(b & 0x7f) << (7 * i);
        if b & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// Descriptor OBUs from an `iamf` sample entry, if `entry` is one.
fn iamf_descriptors(kind: &[u8; 4], entry: &[u8]) -> Option<Vec<u8>> {
    if kind != b"iamf" {
        return None;
    }
    // SampleEntry (8 bytes) + AudioSampleEntry fields (20 bytes).
    let boxes = entry.get(28..)?;
    let iacb = child(boxes, b"iacb")?;
    let mut f = Fields::new(iacb);
    let _version = f.u8()?;
    let len = usize::try_from(leb128(&mut f)?).ok()?;
    f.take(len).map(<[u8]>::to_vec)
}

/// Sample ranges from a plain sample table (`stbl`).
fn stbl_samples(stbl: &[u8]) -> Option<Vec<SampleRange>> {
    // Sample sizes.
    let sizes: Vec<u64> = if let Some(stsz) = child(stbl, b"stsz") {
        let mut f = Fields::new(stsz);
        f.version_flags()?;
        let fixed = f.u32()?;
        let count = f.u32()? as usize;
        if fixed != 0 {
            vec![u64::from(fixed); count]
        } else {
            (0..count)
                .map(|_| f.u32().map(u64::from))
                .collect::<Option<_>>()?
        }
    } else {
        return Some(Vec::new());
    };
    if sizes.is_empty() {
        return Some(Vec::new());
    }

    // Chunk offsets.
    let offsets: Vec<u64> = if let Some(stco) = child(stbl, b"stco") {
        let mut f = Fields::new(stco);
        f.version_flags()?;
        let n = f.u32()?;
        (0..n)
            .map(|_| f.u32().map(u64::from))
            .collect::<Option<_>>()?
    } else {
        let mut f = Fields::new(child(stbl, b"co64")?);
        f.version_flags()?;
        let n = f.u32()?;
        (0..n).map(|_| f.u64()).collect::<Option<_>>()?
    };

    // Samples per chunk: runs of (first_chunk, samples_per_chunk).
    let mut runs = Vec::new();
    if let Some(stsc) = child(stbl, b"stsc") {
        let mut f = Fields::new(stsc);
        f.version_flags()?;
        let n = f.u32()?;
        for _ in 0..n {
            let first = f.u32()?;
            let per = f.u32()?;
            let _desc = f.u32()?;
            runs.push((first.max(1), per));
        }
    }
    if runs.is_empty() {
        runs.push((1, 1));
    }

    // Sync samples, numbered from 1; without the box every sample is one.
    let sync: Option<Vec<u32>> = child(stbl, b"stss").and_then(|stss| {
        let mut f = Fields::new(stss);
        f.version_flags()?;
        let n = f.u32()?;
        (0..n).map(|_| f.u32()).collect()
    });

    let mut out = Vec::with_capacity(sizes.len());
    let mut sizes_iter = sizes.into_iter();
    'chunks: for (i, &chunk_offset) in offsets.iter().enumerate() {
        let chunk = i as u32 + 1;
        let per = runs
            .iter()
            .rev()
            .find(|(first, _)| *first <= chunk)
            .map(|(_, per)| *per)
            .unwrap_or(1);
        let mut offset = chunk_offset;
        for _ in 0..per {
            let Some(len) = sizes_iter.next() else {
                break 'chunks;
            };
            let number = out.len() as u32 + 1;
            let key = sync
                .as_ref()
                .is_none_or(|s| s.binary_search(&number).is_ok());
            out.push(SampleRange { offset, len, key });
            offset += len;
        }
    }
    Some(out)
}

/// Set in a sample's flags unless it is a sync sample.
const NON_SYNC: u32 = 0x0001_0000;

/// The flags of `track_id`'s samples where its fragments do not say.
fn default_sample_flags(moov: &[u8], track_id: u32) -> u32 {
    child(moov, b"mvex")
        .into_iter()
        .flat_map(children)
        .filter(|(kind, _)| kind == b"trex")
        .find_map(|(_, trex)| {
            let mut f = Fields::new(trex);
            f.version_flags()?;
            if f.u32()? != track_id {
                return None;
            }
            f.take(12)?; // sample description, duration, size
            f.u32()
        })
        .unwrap_or(0)
}

/// Sample ranges for `track_id` from one `moof` box that starts at
/// `moof_start` in the file.
fn moof_samples(
    moof: &[u8],
    moof_start: u64,
    track_id: u32,
    default_flags: u32,
    out: &mut Vec<SampleRange>,
) {
    for (kind, traf) in children(moof) {
        if &kind != b"traf" {
            continue;
        }
        let Some(tfhd) = child(traf, b"tfhd") else {
            continue;
        };
        let mut f = Fields::new(tfhd);
        let Some((_, flags)) = f.version_flags() else {
            continue;
        };
        if f.u32() != Some(track_id) {
            continue;
        }
        let mut base = moof_start;
        let mut default_size = 0u64;
        let mut default_flags = default_flags;
        if flags & 0x01 != 0 {
            match f.u64() {
                Some(b) => base = b,
                None => continue,
            }
        }
        if flags & 0x02 != 0 && f.u32().is_none() {
            continue;
        }
        if flags & 0x08 != 0 && f.u32().is_none() {
            continue;
        }
        if flags & 0x10 != 0 {
            match f.u32() {
                Some(s) => default_size = u64::from(s),
                None => continue,
            }
        }
        if flags & 0x20 != 0 {
            match f.u32() {
                Some(d) => default_flags = d,
                None => continue,
            }
        }

        // Without an explicit data offset, a run follows the previous one.
        let mut next = base;
        for (kind, trun) in children(traf) {
            if &kind != b"trun" {
                continue;
            }
            let mut f = Fields::new(trun);
            let Some((_, tflags)) = f.version_flags() else {
                continue;
            };
            let Some(count) = f.u32() else { continue };
            let mut offset = next;
            if tflags & 0x001 != 0 {
                let Some(d) = f.u32() else { continue };
                offset = base.wrapping_add(i64::from(d as i32) as u64);
            }
            let mut first_flags = None;
            if tflags & 0x004 != 0 {
                first_flags = f.u32();
                if first_flags.is_none() {
                    continue;
                }
            }
            for _ in 0..count {
                if tflags & 0x100 != 0 && f.u32().is_none() {
                    return;
                }
                let len = if tflags & 0x200 != 0 {
                    match f.u32() {
                        Some(s) => u64::from(s),
                        None => return,
                    }
                } else {
                    default_size
                };
                let mut sample_flags = first_flags.take().unwrap_or(default_flags);
                if tflags & 0x400 != 0 {
                    match f.u32() {
                        Some(s) => sample_flags = s,
                        None => return,
                    }
                }
                if tflags & 0x800 != 0 && f.u32().is_none() {
                    return;
                }
                let key = sample_flags & NON_SYNC == 0;
                out.push(SampleRange { offset, len, key });
                offset += len;
            }
            next = offset;
        }
    }
}

fn read_box<R: Read + Seek>(r: &mut R, h: &BoxHeader) -> std::io::Result<Vec<u8>> {
    let len = h.size - h.header;
    if len > MAX_META_BOX {
        return Err(invalid("metadata box too large"));
    }
    r.seek(SeekFrom::Start(h.start + h.header))?;
    let mut buf = vec![0u8; len as usize];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

/// Finds the first IAMF track. `Ok(None)` when the file has none.
pub(crate) fn find_iamf_track<R: Read + Seek>(r: &mut R) -> std::io::Result<Option<IamfTrack>> {
    let file_len = r.seek(SeekFrom::End(0))?;
    r.seek(SeekFrom::Start(0))?;

    let mut track: Option<(u32, IamfTrack)> = None;
    let mut moofs: Vec<(u64, Vec<u8>)> = Vec::new();
    let mut default_flags = 0;

    while let Some(h) = read_header(r, file_len)? {
        let end = h.start.saturating_add(h.size).min(file_len);
        match &h.kind {
            b"moov" => {
                let moov = read_box(r, &h)?;
                if track.is_none() {
                    track = moov_track(&moov);
                    if let Some((id, _)) = &track {
                        default_flags = default_sample_flags(&moov, *id);
                    }
                }
            }
            b"moof" => moofs.push((h.start, read_box(r, &h)?)),
            _ => {}
        }
        if end <= h.start {
            break;
        }
        r.seek(SeekFrom::Start(end))?;
    }

    let Some((track_id, mut track)) = track else {
        return Ok(None);
    };
    for (start, moof) in &moofs {
        moof_samples(moof, *start, track_id, default_flags, &mut track.samples);
    }
    // Drop samples that point past the end of the file (a cut-off download).
    track
        .samples
        .retain(|s| s.offset.checked_add(s.len).is_some_and(|e| e <= file_len));
    Ok(Some(track))
}

/// The IAMF track in a `moov` box, with its track ID.
fn moov_track(moov: &[u8]) -> Option<(u32, IamfTrack)> {
    for (kind, trak) in children(moov) {
        if &kind != b"trak" {
            continue;
        }
        let Some(stbl) = child(trak, b"mdia")
            .and_then(|m| child(m, b"minf"))
            .and_then(|m| child(m, b"stbl"))
        else {
            continue;
        };
        let Some(stsd) = child(stbl, b"stsd") else {
            continue;
        };
        // stsd: version/flags + entry count, then sample entry boxes.
        let Some(entries) = stsd.get(8..) else {
            continue;
        };
        let Some(descriptors) = children(entries)
            .into_iter()
            .find_map(|(k, e)| iamf_descriptors(&k, e))
        else {
            continue;
        };
        let track_id = child(trak, b"tkhd")
            .and_then(|t| {
                let mut f = Fields::new(t);
                let (version, _) = f.version_flags()?;
                // creation + modification times: 4 or 8 bytes each.
                f.take(if version == 1 { 16 } else { 8 })?;
                f.u32()
            })
            .unwrap_or(1);
        let samples = stbl_samples(stbl).unwrap_or_default();
        return Some((
            track_id,
            IamfTrack {
                descriptors,
                samples,
            },
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut v = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(payload);
        v
    }

    fn full(kind: &[u8; 4], flags: u32, payload: &[u8]) -> Vec<u8> {
        let mut p = flags.to_be_bytes().to_vec();
        p.extend_from_slice(payload);
        bx(kind, &p)
    }

    fn u32s(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    fn iamf_entry(descriptors: &[u8]) -> Vec<u8> {
        let mut iacb = vec![1u8, descriptors.len() as u8];
        iacb.extend_from_slice(descriptors);
        let mut entry = vec![0u8; 28];
        entry.extend(bx(b"iacb", &iacb));
        bx(b"iamf", &entry)
    }

    fn trak(track_id: u32, stbl_extra: &[u8], descriptors: &[u8]) -> Vec<u8> {
        let mut tkhd = vec![0u8; 8];
        tkhd.extend(track_id.to_be_bytes());
        tkhd.extend([0u8; 72]);
        let mut stsd = u32s(&[1]);
        stsd.extend(iamf_entry(descriptors));
        let mut stbl = full(b"stsd", 0, &stsd);
        stbl.extend_from_slice(stbl_extra);
        let minf = bx(b"minf", &bx(b"stbl", &stbl));
        let mdia = bx(b"mdia", &minf);
        let mut t = full(b"tkhd", 0, &tkhd);
        t.extend(mdia);
        bx(b"trak", &t)
    }

    #[test]
    fn plain_file_sample_table() {
        // Three samples of 4, 5, 6 bytes in two chunks (2 + 1).
        let mut file = bx(b"ftyp", b"iamfmp41");
        let mdat_payload = b"aaaabbbbbcccccc";
        let mdat_start = file.len() as u32 + 8;
        file.extend(bx(b"mdat", mdat_payload));
        let mut stbl = full(b"stsz", 0, &u32s(&[0, 3, 4, 5, 6]));
        stbl.extend(full(b"stsc", 0, &u32s(&[2, 1, 2, 1, 2, 1, 1])));
        stbl.extend(full(b"stco", 0, &u32s(&[2, mdat_start, mdat_start + 9])));
        stbl.extend(full(b"stss", 0, &u32s(&[2, 1, 3])));
        file.extend(bx(b"moov", &trak(1, &stbl, b"DESC")));

        let track = find_iamf_track(&mut Cursor::new(&file)).unwrap().unwrap();
        assert_eq!(track.descriptors, b"DESC");
        let got: Vec<&[u8]> = track
            .samples
            .iter()
            .map(|s| &file[s.offset as usize..(s.offset + s.len) as usize])
            .collect();
        assert_eq!(got, vec![&b"aaaa"[..], b"bbbbb", b"cccccc"]);
        let keys: Vec<_> = track.samples.iter().map(|s| s.key).collect();
        assert_eq!(keys, [true, false, true]);
    }

    #[test]
    fn fragmented_file_runs() {
        let mut file = bx(b"ftyp", b"iamfmp41");
        file.extend(bx(
            b"moov",
            &trak(7, &full(b"stsz", 0, &u32s(&[0, 0])), b"D"),
        ));
        // moof with one traf: tfhd (track 7, default-base-is-moof),
        // trun with data offset and per-sample sizes 3 and 2, the second
        // sample not a sync sample.
        let tfhd = full(b"tfhd", 0x020020, &u32s(&[7, NON_SYNC]));
        let trun_body = |offset: u32| full(b"trun", 0x000205, &u32s(&[2, offset, 0, 3, 2]));
        let traf_len = 8 + tfhd.len() + trun_body(0).len();
        let moof_len = 8 + traf_len;
        let data_offset = (moof_len + 8) as u32; // past the moof and mdat header
        let mut traf = tfhd.clone();
        traf.extend(trun_body(data_offset));
        let moof_start = file.len();
        file.extend(bx(b"moof", &bx(b"traf", &traf)));
        file.extend(bx(b"mdat", b"xyzuv"));

        let track = find_iamf_track(&mut Cursor::new(&file)).unwrap().unwrap();
        let base = (moof_start as u64) + u64::from(data_offset);
        assert_eq!(
            track.samples,
            vec![
                SampleRange {
                    offset: base,
                    len: 3,
                    key: true,
                },
                SampleRange {
                    offset: base + 3,
                    len: 2,
                    key: false,
                },
            ]
        );
    }

    #[test]
    fn file_without_iamf_track() {
        let file = [bx(b"ftyp", b"isom0000"), bx(b"moov", &bx(b"mvhd", &[0; 4]))].concat();
        assert!(find_iamf_track(&mut Cursor::new(&file)).unwrap().is_none());
        assert!(looks_like_mp4(&file));
        assert!(!looks_like_mp4(b"RIFF\0\0\0\0WAVE"));
    }

    #[test]
    fn samples_past_end_of_file_are_dropped() {
        let mut stbl = full(b"stsz", 0, &u32s(&[10, 2]));
        stbl.extend(full(b"stco", 0, &u32s(&[2, 0, 1_000_000])));
        let file = [bx(b"ftyp", b"iamfmp41"), bx(b"moov", &trak(1, &stbl, b"D"))].concat();
        let track = find_iamf_track(&mut Cursor::new(&file)).unwrap().unwrap();
        assert_eq!(track.samples.len(), 1);
    }
}
