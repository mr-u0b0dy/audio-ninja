// SPDX-License-Identifier: Apache-2.0

//! What is playing: DMAP, the tagged lists senders put titles in. An item
//! is a four-letter code, a 32-bit length and the value.

use crate::receiver::TrackInfo;

/// Longest text kept, in characters.
const MAX_TEXT: usize = 512;
/// Lists inside lists.
const MAX_DEPTH: usize = 4;

/// The title, artist, album and length in a DMAP list.
pub fn read_track(data: &[u8]) -> TrackInfo {
    let mut track = TrackInfo::default();
    read(data, &mut track, 0);
    track
}

fn read(mut data: &[u8], track: &mut TrackInfo, depth: usize) {
    while let Some((head, rest)) = data.split_first_chunk::<8>() {
        let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let Some(value) = rest.get(..len) else { return };
        match &head[..4] {
            b"mlit" if depth < MAX_DEPTH => read(value, track, depth + 1),
            b"minm" => track.title = text(value),
            b"asar" => track.artist = text(value),
            b"asal" => track.album = text(value),
            b"astm" => {
                track.duration_ms = <[u8; 4]>::try_from(value)
                    .ok()
                    .map(|b| u64::from(u32::from_be_bytes(b)))
                    .filter(|ms| *ms > 0);
            }
            _ => {}
        }
        data = &rest[len..];
    }
}

fn text(value: &[u8]) -> Option<String> {
    let s: String = String::from_utf8_lossy(value)
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TEXT)
        .collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// One item, for tests and simulated senders.
#[doc(hidden)]
pub fn item(code: &[u8; 4], value: &[u8]) -> Vec<u8> {
    let mut out = code.to_vec();
    out.extend((value.len() as u32).to_be_bytes());
    out.extend(value);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reads_a_track() {
        let mut list = item(b"mper", &[0; 8]);
        list.extend(item(b"minm", "Señorita".as_bytes()));
        list.extend(item(b"asar", b"The Band"));
        list.extend(item(b"asal", b""));
        list.extend(item(b"astm", &205_000u32.to_be_bytes()));
        let t = read_track(&item(b"mlit", &list));
        assert_eq!(t.title.as_deref(), Some("Señorita"));
        assert_eq!(t.artist.as_deref(), Some("The Band"));
        assert_eq!(t.album, None);
        assert_eq!(t.duration_ms, Some(205_000));
    }

    #[test]
    fn test_a_cut_off_list_gives_what_it_has() {
        let mut list = item(b"minm", b"Song");
        list.extend(b"asar\xff\xff\xff\xffx");
        assert_eq!(read_track(&list).title.as_deref(), Some("Song"));
        assert_eq!(read_track(&[]), TrackInfo::default());
        let mut deep = item(b"minm", b"Deep");
        for _ in 0..50 {
            deep = item(b"mlit", &deep);
        }
        assert_eq!(read_track(&deep).title, None);
    }
}
