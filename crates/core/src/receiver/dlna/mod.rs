// SPDX-License-Identifier: Apache-2.0

//! Audio Ninja as a UPnP/DLNA MediaRenderer: what the protocol says, without
//! any sockets but SSDP's. The daemon serves [`description`]s and the
//! control and event URLs, and keeps the transport state.
//!
//! Written from the public UPnP specifications (Device Architecture 1.1,
//! MediaRenderer:1, AVTransport:1, RenderingControl:1, ConnectionManager:1)
//! and DLNA's DIDL-Lite metadata. The XML reader and the small HTTP client
//! are the ones the sending side uses ([`crate::sink::dlna`]).

pub mod description;
pub mod soap;
pub mod ssdp;

use std::collections::BTreeSet;
use std::sync::Mutex;

use super::TrackInfo;
use crate::sink::dlna::xml;

/// The port the renderer listens on unless told otherwise.
pub const DEFAULT_PORT: u16 = 49210;
/// Where the device description is.
pub const DESCRIPTION_PATH: &str = "/dlna/description.xml";

/// MIME types announced as playable: what `netstream` can decode. Raw
/// `audio/L16` is left out, because it has no header to decode from.
pub const SINK_MIME: &[&str] = &[
    "audio/mpeg",
    "audio/mp3",
    "audio/flac",
    "audio/x-flac",
    "audio/wav",
    "audio/x-wav",
    "audio/wave",
    "audio/mp4",
    "audio/m4a",
    "audio/x-m4a",
    "audio/aac",
    "audio/x-aac",
    "audio/vnd.dlna.adts",
    "audio/ogg",
    "application/ogg",
    "audio/x-ogg",
    "audio/opus",
];

/// `SinkProtocolInfo`: one `http-get` entry per MIME type.
pub fn sink_protocol_info() -> String {
    SINK_MIME
        .iter()
        .map(|m| format!("http-get:*:{m}:*"))
        .collect::<Vec<_>>()
        .join(",")
}

/// UDNs of renderers this process is itself, so its own search for
/// speakers can skip them.
static OWN_UDNS: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Remember that `udn` (without `uuid:`) is this process.
pub fn register_own_udn(udn: &str) {
    OWN_UDNS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(udn.to_string());
}

/// Whether `udn` is a renderer run by this process.
pub fn is_own_udn(udn: &str) -> bool {
    OWN_UDNS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .contains(udn)
}

/// `H:MM:SS.mmm`, as UPnP writes times.
pub fn format_time(ms: u64) -> String {
    let s = ms / 1000;
    format!(
        "{}:{:02}:{:02}.{:03}",
        s / 3600,
        s / 60 % 60,
        s % 60,
        ms % 1000
    )
}

/// Read `H+:MM:SS`, with an optional `.F+` or `.F0/F1` fraction; also
/// `MM:SS`, which some apps send. Milliseconds.
pub fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim();
    let (whole, fraction) = match s.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (s, None),
    };
    let parts: Vec<&str> = whole.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let mut seconds = 0u64;
    for (i, p) in parts.iter().enumerate() {
        if p.is_empty() || p.len() > 6 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let v: u64 = p.parse().ok()?;
        if i > 0 && v > 59 {
            return None;
        }
        seconds = seconds * 60 + v;
    }
    let ms = match fraction {
        None | Some("") => 0,
        Some(f) => {
            let value: f64 = match f.split_once('/') {
                Some((a, b)) => {
                    let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                    if !(a >= 0.0 && a < b) {
                        return None;
                    }
                    a / b
                }
                None if f.bytes().all(|b| b.is_ascii_digit()) => format!("0.{f}").parse().ok()?,
                None => return None,
            };
            (value * 1000.0) as u64
        }
    };
    Some(seconds * 1000 + ms)
}

/// Volume 0–100 as dB: 0 is silent (−80 dB), 100 is full (0 dB, never
/// more), 50 is −12 dB. 1 stays just above silent.
pub fn volume_to_db(volume: u8) -> f32 {
    if volume == 0 {
        return -80.0;
    }
    (40.0 * (volume.min(100) as f32 / 100.0).log10()).max(-79.9)
}

/// The nearest 0–100 volume for a level in dB.
pub fn db_to_volume(db: f32) -> u8 {
    if db <= -80.0 || !db.is_finite() {
        return 0;
    }
    // Anything audible shows as at least 1.
    (100.0 * 10f32.powf(db.min(0.0) / 40.0)).round().max(1.0) as u8
}

/// What DIDL-Lite metadata says about a track, and whether it is a live
/// broadcast (a radio station) rather than a track with an end.
pub fn read_metadata(didl: &str) -> (TrackInfo, bool) {
    let Ok(root) = xml::parse(didl) else {
        return (TrackInfo::default(), false);
    };
    let Some(item) = root.find("item") else {
        return (TrackInfo::default(), false);
    };
    let text = |name: &str| item.child_text(name).map(|t| shorten(&t));
    let info = TrackInfo {
        title: text("title"),
        artist: text("artist").or_else(|| text("creator")),
        album: text("album"),
        duration_ms: item
            .elements()
            .filter(|e| e.name == "res")
            .find_map(|e| e.attr("duration").and_then(parse_time))
            .filter(|ms| *ms > 0),
    };
    let live = item
        .child_text("class")
        .is_some_and(|c| c.contains("audioBroadcast"));
    (info, live)
}

/// Where the sender says the cover is: `upnp:albumArtURI`, the first that is
/// not a thumbnail (its DLNA profile then ends in `_TN`), or else the first.
pub fn album_art_uri(didl: &str) -> Option<String> {
    let root = xml::parse(didl).ok()?;
    let addresses: Vec<_> = root
        .find("item")?
        .elements()
        .filter(|e| e.name == "albumArtURI")
        .collect();
    addresses
        .iter()
        .find(|e| !e.attr("profileID").is_some_and(|p| p.ends_with("_TN")))
        .or(addresses.first())
        .map(|e| e.text().trim().to_string())
        .filter(|a| !a.is_empty())
}

/// Names from the network are kept to a displayable length.
fn shorten(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_times() {
        assert_eq!(format_time(0), "0:00:00.000");
        assert_eq!(format_time(3_723_045), "1:02:03.045");
        for (s, ms) in [
            ("0:00:00", 0),
            ("00:03:25", 205_000),
            ("1:02:03.5", 3_723_500),
            ("0:00:01.1/4", 1_250),
            ("03:25", 205_000),
            ("100:00:00", 360_000_000),
        ] {
            assert_eq!(parse_time(s), Some(ms), "{s}");
        }
        for bad in [
            "",
            "NOT_IMPLEMENTED",
            "12",
            "0:60:00",
            "0:00:61",
            "-1:00:00",
            "0:00:00.x",
            "0:00:00.4/0",
            "9999999:00:00",
        ] {
            assert_eq!(parse_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn test_volume_curve() {
        assert_eq!(volume_to_db(0), -80.0);
        assert_eq!(volume_to_db(100), 0.0);
        assert_eq!(volume_to_db(255), 0.0, "never above full");
        assert!((volume_to_db(50) + 12.04).abs() < 0.01);
        for v in 0..=100 {
            assert_eq!(db_to_volume(volume_to_db(v)), v, "{v}");
        }
        assert_eq!(db_to_volume(6.0), 100);
        assert_eq!(db_to_volume(-79.0), 1);
    }

    #[test]
    fn test_metadata() {
        let didl = r#"<DIDL-Lite xmlns:dc="d" xmlns:upnp="u"><item id="1"><dc:title>Song &amp; Dance</dc:title><dc:creator>Someone</dc:creator><upnp:artist>The Band</upnp:artist><upnp:album>LP</upnp:album><upnp:class>object.item.audioItem.musicTrack</upnp:class><res duration="0:03:25.000" protocolInfo="http-get:*:audio/mpeg:*">http://x/1.mp3</res></item></DIDL-Lite>"#;
        let (info, live) = read_metadata(didl);
        assert_eq!(info.title.as_deref(), Some("Song & Dance"));
        assert_eq!(info.artist.as_deref(), Some("The Band"));
        assert_eq!(info.album.as_deref(), Some("LP"));
        assert_eq!(info.duration_ms, Some(205_000));
        assert!(!live);
        let radio = didl.replace("musicTrack", "audioBroadcast");
        assert!(read_metadata(&radio).1);
        for bad in ["", "NOT_IMPLEMENTED", "<a/>", "<DIDL-Lite>"] {
            assert_eq!(read_metadata(bad), (TrackInfo::default(), false));
        }
    }

    #[test]
    fn test_album_art() {
        let didl = |art: &str| {
            format!(
                r#"<DIDL-Lite xmlns:dc="d" xmlns:upnp="u" xmlns:dlna="n"><item id="1"><dc:title>Song</dc:title>{art}</item></DIDL-Lite>"#
            )
        };
        let small =
            r#"<upnp:albumArtURI dlna:profileID="JPEG_TN">http://x/s.jpg</upnp:albumArtURI>"#;
        let large = "<upnp:albumArtURI> http://x/l.jpg?a=1&amp;b=2 </upnp:albumArtURI>";
        let get = |art: &str| album_art_uri(&didl(art));
        assert_eq!(get(small).as_deref(), Some("http://x/s.jpg"));
        let both = get(&format!("{small}{large}"));
        assert_eq!(both.as_deref(), Some("http://x/l.jpg?a=1&b=2"));
        assert_eq!(get(""), None);
        assert_eq!(get("<upnp:albumArtURI/>"), None);
        assert_eq!(album_art_uri("NOT_IMPLEMENTED"), None);
    }

    #[test]
    fn test_own_udns() {
        assert!(!is_own_udn("own-udn-test"));
        register_own_udn("own-udn-test");
        assert!(is_own_udn("own-udn-test"));
    }

    #[test]
    fn test_every_announced_type_is_decodable() {
        for m in SINK_MIME {
            assert!(crate::netstream::extension_for(m).is_some(), "{m}");
        }
    }
}
