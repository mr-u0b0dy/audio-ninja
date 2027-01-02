// SPDX-License-Identifier: Apache-2.0

//! The playlist files that radio stations link to: `.m3u`, `.m3u8` and
//! `.pls`. They hold the address of the stream, or several that send the
//! same.
//!
//! An M3U file has one address in a line, and `#` starts a comment. A PLS
//! file is an INI file whose section `[playlist]` has `File1=`, `File2=` and
//! so on. An `.m3u8` is either an M3U file in UTF-8 or the index of an HLS
//! stream (RFC 8216), whose `#EXT-X-` tags tell it apart.
//!
//! The playlists that people make of their own music are in
//! `saved_playlists.rs`.
//!
//! What a playlist says comes from strangers: [`addresses`] only reads it,
//! and whoever opens an address checks it like one that a person typed.

/// Most bytes read of a playlist.
pub const MAX_BYTES: usize = 64 * 1024;
/// Most addresses taken from one.
const MAX_ADDRESSES: usize = 8;

/// Whether an answer is a playlist, going by its `Content-Type` and, if that
/// doesn't tell, the path of its address.
pub fn is_playlist(content_type: Option<&str>, path: &str) -> bool {
    let mime = content_type
        .and_then(|c| c.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "audio/x-mpegurl"
        | "audio/mpegurl"
        | "application/x-mpegurl"
        | "application/mpegurl"
        | "application/vnd.apple.mpegurl"
        | "audio/x-scpls"
        | "audio/scpls"
        | "application/pls+xml" => true,
        m if m.starts_with("audio/") || m.starts_with("video/") || m == "application/ogg" => false,
        _ => path.rsplit_once('.').is_some_and(|(_, e)| {
            ["m3u", "m3u8", "pls"]
                .iter()
                .any(|p| e.eq_ignore_ascii_case(p))
        }),
    }
}

/// The addresses in a playlist, in its order, as they are written there: they
/// may be relative to the playlist's own.
pub fn addresses(body: &[u8]) -> Result<Vec<String>, String> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.starts_with('<') {
        return Err("the address leads to a web page, not to a playlist".into());
    }
    if text.contains("#EXT-X-") {
        return Err("this station sends HLS, which Audio Ninja can't play".into());
    }
    let lines = text.split(['\r', '\n']).map(str::trim);
    let found: Vec<String> = if text
        .get(..10)
        .is_some_and(|t| t.eq_ignore_ascii_case("[playlist]"))
    {
        let mut files: Vec<(u32, &str)> = lines.filter_map(pls_file).collect();
        files.sort_by_key(|(n, _)| *n);
        files.into_iter().map(|(_, f)| f.to_string()).collect()
    } else {
        lines
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect()
    };
    if found.is_empty() {
        return Err("the playlist is empty".into());
    }
    Ok(found.into_iter().take(MAX_ADDRESSES).collect())
}

/// `File3=http://…`: the number and the address.
fn pls_file(line: &str) -> Option<(u32, &str)> {
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    let number = key
        .get(4..)
        .filter(|_| key.get(..4).is_some_and(|k| k.eq_ignore_ascii_case("file")))?;
    let value = value.trim();
    (!value.is_empty()).then_some((number.parse().ok()?, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u_has_an_address_in_a_line() {
        let plain = b"http://a.example/one\nhttp://b.example/two\n";
        let extended = b"\xef\xbb\xbf#EXTM3U\r\n#EXTINF:-1,Radio \xe9t\xe9\r\n\r\n \
            http://a.example/one \r\n#EXTINF:-1,Two\r\nhttp://b.example/two";
        for list in [&plain[..], &extended[..]] {
            assert_eq!(
                addresses(list).unwrap(),
                ["http://a.example/one", "http://b.example/two"]
            );
        }
    }

    #[test]
    fn pls_goes_by_its_numbers() {
        let list = b"[Playlist]\nNumberOfEntries=3\nFile10=http://c/\nfile2 = http://b/?x=1\n\
            Title1=File3=no\nFile1=http://a/\nFile4=\nFilex=http://no/\nLength1=-1\nVersion=2\n";
        assert_eq!(
            addresses(list).unwrap(),
            ["http://a/", "http://b/?x=1", "http://c/"]
        );
    }

    #[test]
    fn says_what_is_no_station() {
        let hls = b"#EXTM3U\n#EXT-X-TARGETDURATION:10\n#EXTINF:9.9,\nseg1.ts\n";
        assert!(addresses(hls).unwrap_err().contains("HLS"));
        let page = b"\n<!DOCTYPE html><title>Sign in</title>";
        assert!(addresses(page).unwrap_err().contains("web page"));
        for empty in [&b""[..], b"#EXTM3U\n", b"[playlist]\nNumberOfEntries=0\n"] {
            assert!(addresses(empty).unwrap_err().contains("empty"));
        }
    }

    #[test]
    fn takes_only_the_first_few_of_a_long_one() {
        let long = "http://a/\n".repeat(5_000);
        assert_eq!(addresses(long.as_bytes()).unwrap().len(), MAX_ADDRESSES);
    }

    #[test]
    fn nothing_in_a_playlist_makes_it_panic() {
        for cut in [
            "[playlist",
            "é[playlist]",
            "[playlisté",
            "[playlist]\nfilé=x\n=\nFile=",
        ] {
            let _ = addresses(cut.as_bytes());
        }
        let bytes: Vec<u8> = (0..=255).cycle().take(4_096).collect();
        let _ = addresses(&bytes);
    }

    #[test]
    fn the_type_tells_first_and_then_the_name() {
        for (mime, path, want) in [
            (Some("audio/x-mpegurl"), "/listen", true),
            (Some("Audio/X-Scpls; charset=utf-8"), "/listen", true),
            (Some("application/vnd.apple.mpegurl"), "/a.m3u8", true),
            (Some("text/plain"), "/listen.M3U", true),
            (Some("application/octet-stream"), "/a.pls", true),
            (None, "/a.m3u8", true),
            // Some servers name the stream itself like that.
            (Some("audio/mpeg"), "/live.m3u", false),
            (Some("text/plain"), "/live", false),
            (None, "/m3u", false),
        ] {
            assert_eq!(is_playlist(mime, path), want, "{mime:?} {path}");
        }
    }
}
