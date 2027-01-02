// SPDX-License-Identifier: Apache-2.0

//! Which part of an MP4 file's audio is the music.
//!
//! An AAC encoder puts some silence before the music and fills its last
//! packet up after it: about 50 ms in all, heard as a gap between two songs of
//! a live album. The file says how much that is: in its edit list (ISO/IEC
//! 14496-12, `elst`), or in the `iTunSMPB` tag that iTunes writes. symphonia
//! 0.6 reads neither for MP4. MP3, Vorbis and Opus files it trims itself.

use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::Path;

use super::boxes::{child, children, read_box, read_header, Fields};

/// The music in a track, in frames at its sample rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Music {
    /// Frames before it.
    pub start: u64,
    pub frames: u64,
}

/// Where the music of track `id` is; `None` if the file doesn't say, or says
/// something that can't be.
pub(super) fn read(path: &Path, id: u32, sample_rate: u32) -> Option<Music> {
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut file = BufReader::new(file);
    while let Some(header) = read_header(&mut file, len).ok()? {
        if &header.kind == b"moov" {
            return music(&read_box(&mut file, &header).ok()?, id, sample_rate);
        }
        let next = header.start.checked_add(header.size)?;
        file.seek(SeekFrom::Start(next)).ok()?;
    }
    None
}

fn music(moov: &[u8], id: u32, sample_rate: u32) -> Option<Music> {
    let boxes = children(moov);
    let trak = boxes
        .iter()
        .filter(|(kind, _)| kind == b"trak")
        .map(|(_, trak)| *trak)
        .find(|trak| track_id(trak) == Some(id))?;
    let (time_scale, duration) = time(child(child(trak, b"mdia")?, b"mdhd")?)?;
    let frames = |ticks: u64, scale: u32| {
        u64::try_from(u128::from(ticks) * u128::from(sample_rate) / u128::from(scale)).ok()
    };
    let all = frames(duration, time_scale)?;

    if let Some((start, length)) = itunes(moov) {
        if start.checked_add(length)? <= all && length > 0 {
            return Some(Music {
                start,
                frames: length,
            });
        }
    }

    let (start, played) = edit(child(child(trak, b"edts")?, b"elst")?)?;
    let (movie_scale, _) = time(child(moov, b"mvhd")?)?;
    let start = frames(start, time_scale)?;
    let rest = all.checked_sub(start)?;
    let length = frames(played, movie_scale)?;
    // The length is often rounded to a millisecond. Then the end of the last
    // packet is the better end.
    let tick = u64::from(sample_rate.div_ceil(movie_scale));
    let frames = if played == 0 || length.abs_diff(rest) <= tick {
        rest
    } else {
        length.min(rest)
    };
    (frames > 0).then_some(Music { start, frames })
}

fn track_id(trak: &[u8]) -> Option<u32> {
    let mut f = Fields::new(child(trak, b"tkhd")?);
    let (version, _) = f.version_flags()?;
    f.take(if version == 1 { 16 } else { 8 })?; // created, changed
    f.u32()
}

/// Time scale and duration, from an `mvhd` or `mdhd` box.
fn time(header: &[u8]) -> Option<(u32, u64)> {
    let mut f = Fields::new(header);
    let (version, _) = f.version_flags()?;
    f.take(if version == 1 { 16 } else { 8 })?; // created, changed
    let scale = f.u32().filter(|&s| s > 0)?;
    let duration = if version == 1 {
        f.u64()?
    } else {
        u64::from(f.u32()?)
    };
    Some((scale, duration))
}

/// Where the one edit begins (in the track's time scale), and how much of it
/// is played (in the movie's). `None` for several.
fn edit(elst: &[u8]) -> Option<(u64, u64)> {
    let mut f = Fields::new(elst);
    let (version, _) = f.version_flags()?;
    let mut found = None;
    for _ in 0..f.u32()? {
        let (played, start) = if version == 1 {
            (f.u64()?, f.u64()? as i64)
        } else {
            (u64::from(f.u32()?), i64::from(f.u32()? as i32))
        };
        f.take(4)?; // speed
                    // An empty edit only makes the track start later than others.
        let Ok(start) = u64::try_from(start) else {
            continue;
        };
        if found.replace((start, played)).is_some() {
            return None;
        }
    }
    found
}

/// Start and length of the music, from iTunes' tag: hexadecimal numbers, of
/// which the second is the frames before it, the third those after it, and the
/// fourth its length.
fn itunes(moov: &[u8]) -> Option<(u64, u64)> {
    let meta = child(child(moov, b"udta")?, b"meta")?;
    let list = child(meta.get(4..)?, b"ilst")?;
    let text = children(list).into_iter().find_map(|(kind, tag)| {
        let named = &kind == b"----" && child(tag, b"name")?.get(4..)? == b"iTunSMPB";
        let data = named.then(|| child(tag, b"data"))??;
        std::str::from_utf8(data.get(8..)?).ok()
    })?;
    let mut numbers = text
        .split_ascii_whitespace()
        .map(|n| u64::from_str_radix(n, 16).ok());
    let start = numbers.nth(1)??;
    let length = numbers.nth(1)??;
    Some((start, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = (payload.len() as u32 + 8).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(payload);
        out
    }

    fn words(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_be_bytes()).collect()
    }

    /// A movie of one track with the ID 7, 44 100 ticks a second and ten AAC
    /// packets, and what `edits` and `tag` say about it.
    fn moov(movie_scale: u32, edits: &[[u32; 3]], tag: Option<&str>) -> Vec<u8> {
        let mut list = words(&[0, edits.len() as u32]);
        list.extend(edits.iter().flat_map(|e| words(e)));
        let trak = [
            bx(b"tkhd", &words(&[0, 0, 0, 7])),
            bx(b"edts", &bx(b"elst", &list)),
            bx(b"mdia", &bx(b"mdhd", &words(&[0, 0, 0, 44_100, 10_240]))),
        ];
        let mut out = bx(b"mvhd", &words(&[0, 0, 0, movie_scale, 0]));
        out.extend(bx(b"trak", &trak.concat()));
        if let Some(tag) = tag {
            let tag = [
                bx(b"mean", b"\0\0\0\0com.apple.iTunes"),
                bx(b"name", b"\0\0\0\0iTunSMPB"),
                bx(b"data", &[&words(&[1, 0]), tag.as_bytes()].concat()),
            ];
            let list = bx(b"ilst", &bx(b"----", &tag.concat()));
            out.extend(bx(b"udta", &bx(b"meta", &[words(&[0]), list].concat())));
        }
        out
    }

    const SPEED: u32 = 0x0001_0000;

    fn found(moov: &[u8]) -> Option<(u64, u64)> {
        music(moov, 7, 44_100).map(|m| (m.start, m.frames))
    }

    #[test]
    fn test_edit_list() {
        // To the frame; the track's start is later than the movie's.
        let exact = moov(44_100, &[[500, u32::MAX, SPEED], [8000, 1024, SPEED]], None);
        assert_eq!(found(&exact), Some((1024, 8000)));
        // In milliseconds: 9216 frames are 208.98 ms.
        let rounded = moov(1000, &[[209, 1024, SPEED]], None);
        assert_eq!(found(&rounded), Some((1024, 9216)));
        // In milliseconds, and the last packet isn't full: 181 ms.
        let cut = moov(1000, &[[181, 1024, SPEED]], None);
        assert_eq!(found(&cut), Some((1024, 7982)));
        // No length is all of it.
        assert_eq!(
            found(&moov(1000, &[[0, 1024, SPEED]], None)),
            Some((1024, 9216))
        );
    }

    #[test]
    fn test_itunes_says_it_better() {
        let tag = " 00000000 00000840 000001C0 0000000000001E00 00000000 00000000";
        let both = moov(1000, &[[174, 2112, SPEED]], Some(tag));
        assert_eq!(found(&both), Some((2112, 7680)));
        // Longer than the track: not believed.
        let wrong = " 00000000 00000840 000001C0 0000000000009E00 00000000";
        let both = moov(1000, &[[174, 2112, SPEED]], Some(wrong));
        assert_eq!(found(&both), Some((2112, 7673)));
    }

    #[test]
    fn test_nothing_to_go_by() {
        // Another track, several edits, an edit after the end, no edit, half a file.
        let good = moov(1000, &[[209, 1024, SPEED]], None);
        assert_eq!(music(&good, 8, 44_100), None);
        let two = [[100, 1024, SPEED], [50, 9000, SPEED]];
        assert_eq!(found(&moov(1000, &two, None)), None);
        assert_eq!(found(&moov(1000, &[[10, 20_000, SPEED]], None)), None);
        assert_eq!(found(&moov(1000, &[], None)), None);
        for cut in 0..good.len() {
            let _ = found(&good[..cut]);
        }
    }
}
