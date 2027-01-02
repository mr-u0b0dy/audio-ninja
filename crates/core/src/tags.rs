// SPDX-License-Identifier: Apache-2.0

//! What an audio file says about itself: title, artist, album, length and
//! channels, for a music library.
//!
//! [`Tags`] are read by [`FileDecoder`] when it opens a file (ID3, Vorbis
//! comments, MP4 and RIFF tags; IAMF files carry none). [`read`] opens a
//! file and returns the tags with the audio properties.

use std::path::Path;

use serde::{Deserialize, Serialize};
use symphonia::core::meta::{MetadataContainer, StandardTag, StandardVisualKey};

use crate::artwork::Artwork;
use crate::decode::{DecodeError, FileDecoder, MediaInfo};
use crate::layout::{Label, Layer};

/// Longest tag kept, in characters.
const MAX_TAG: usize = 512;

/// The tags of a track. Only what the file says; nothing is made up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tags {
    pub title: Option<String>,
    /// Who plays the track; the album's artist when only that is given.
    pub artist: Option<String>,
    /// Who the whole album is by, when the file says so.
    pub album_artist: Option<String>,
    pub album: Option<String>,
    pub disc_number: Option<u32>,
    pub track_number: Option<u32>,
}

impl Tags {
    /// Fill what is still missing from `metadata`.
    pub(crate) fn fill(&mut self, metadata: &MetadataContainer) {
        for tag in &metadata.tags {
            match &tag.std {
                Some(StandardTag::TrackTitle(text)) => set(&mut self.title, text),
                Some(StandardTag::Artist(text)) => set(&mut self.artist, text),
                Some(StandardTag::AlbumArtist(text)) => set(&mut self.album_artist, text),
                Some(StandardTag::Album(text)) => set(&mut self.album, text),
                Some(StandardTag::TrackNumber(n)) if self.track_number.is_none() => {
                    self.track_number = u32::try_from(*n).ok();
                }
                Some(StandardTag::DiscNumber(n)) if self.disc_number.is_none() => {
                    self.disc_number = u32::try_from(*n).ok();
                }
                _ => {}
            }
        }
    }

    /// Both say that they are of the same album.
    pub fn same_album(&self, other: &Tags) -> bool {
        let by = |t: &Tags| t.album_artist.clone().or_else(|| t.artist.clone());
        self.album.is_some()
            && self.album == other.album
            && (self.album_artist.is_none() && other.album_artist.is_none()
                || by(self) == by(other))
    }

    /// Once every source of tags has been read: a track without an artist is
    /// by the album's.
    pub(crate) fn finish(&mut self) {
        if self.artist.is_none() {
            self.artist.clone_from(&self.album_artist);
        }
    }
}

/// The cover in `metadata`: the front cover, or else the first picture that
/// can be shown.
pub(crate) fn cover(metadata: &MetadataContainer) -> Option<Artwork> {
    use StandardVisualKey::{FileIcon, FrontCover, OtherIcon};
    let pictures = &metadata.visuals;
    let front = pictures.iter().filter(|v| v.usage == Some(FrontCover));
    let others = pictures
        .iter()
        .filter(|v| !matches!(v.usage, Some(FrontCover | FileIcon | OtherIcon)));
    front.chain(others).find_map(|v| Artwork::new(&v.data))
}

fn set(slot: &mut Option<String>, value: &str) {
    if slot.is_some() {
        return;
    }
    let text: String = value
        .trim_matches(|c: char| c.is_whitespace() || c == '\0')
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_TAG)
        .collect();
    if !text.is_empty() {
        *slot = Some(text);
    }
}

/// An audio file: its tags and what it holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioFile {
    #[serde(flatten)]
    pub tags: Tags,
    /// Absent when the file does not say.
    pub duration_secs: Option<f64>,
    pub sample_rate: u32,
    pub channels: usize,
    /// `mono`, `stereo`, `5.1`, `7.1.4`, …; absent when nothing says what
    /// the channels are.
    pub layout: Option<String>,
    /// Codec short name, e.g. `flac` or `iamf/opus`.
    pub codec: String,
}

/// Open `path` and read its tags and properties.
pub fn read(path: &Path) -> Result<AudioFile, DecodeError> {
    let decoder = FileDecoder::open(path)?;
    let info = decoder.info();
    Ok(AudioFile {
        tags: decoder.tags(),
        duration_secs: info
            .total_frames
            .filter(|_| info.sample_rate > 0)
            .map(|f| f as f64 / f64::from(info.sample_rate)),
        sample_rate: info.sample_rate,
        channels: info.channels,
        layout: layout_name(info),
        codec: info.codec.clone(),
    })
}

/// How people write a layout: ear-level speakers, subwoofers, and heights.
fn layout_name(info: &MediaInfo) -> Option<String> {
    let labels = &info.channel_labels;
    if labels.is_empty() || labels.len() != info.channels {
        return None;
    }
    let count = |f: &dyn Fn(&Label) -> bool| labels.iter().filter(|l| f(l)).count();
    let subs = count(&|l| l.is_lfe());
    let ear = count(&|l| matches!(l, Label::Position { layer, .. } if *layer == Layer::Middle));
    let heights = labels.len() - subs - ear;
    Some(match (ear, subs, heights) {
        (1, 0, 0) => "mono".into(),
        (2, 0, 0) => "stereo".into(),
        (_, _, 0) => format!("{ear}.{subs}"),
        _ => format!("{ear}.{subs}.{heights}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name)
    }

    #[test]
    fn reads_tags_and_properties() {
        for (name, codec) in [
            ("tagged.flac", "flac"),
            ("tagged.mp3", "mp3"),
            ("tagged.m4a", "aac"),
            ("tagged.ogg", "vorbis"),
        ] {
            let f = read(&fixture(name)).unwrap();
            assert_eq!(f.tags.title.as_deref(), Some("Low Water"), "{name}");
            assert_eq!(f.tags.artist.as_deref(), Some("The Lowlands"), "{name}");
            assert_eq!(f.tags.album.as_deref(), Some("Tidal Lines"), "{name}");
            assert_eq!(f.tags.track_number, Some(7), "{name}");
            assert_eq!((f.channels, f.codec.as_str()), (2, codec), "{name}");
            assert_eq!(f.layout.as_deref(), Some("stereo"), "{name}");
            let secs = f.duration_secs.unwrap();
            assert!((0.2..0.4).contains(&secs), "{name}: {secs}");
        }
    }

    #[test]
    fn finds_the_front_cover() {
        let cover = Artwork::new(&std::fs::read(fixture("cover.png")).unwrap());
        assert!(cover.is_some());
        for name in ["cover.flac", "cover.mp3", "cover.m4a", "cover.ogg"] {
            let decoder = FileDecoder::open(&fixture(name)).unwrap();
            assert_eq!(decoder.cover(), cover, "{name}");
            assert_eq!(decoder.tags().title.as_deref(), Some("Low Water"), "{name}");
        }
        let plain = FileDecoder::open(&fixture("tagged.flac")).unwrap();
        assert_eq!(plain.cover(), None);
    }

    #[test]
    fn a_file_without_tags_has_none() {
        let f = read(&fixture("tone-5.1.opus")).unwrap();
        assert_eq!(f.tags.title, None);
        assert_eq!(f.layout.as_deref(), Some("5.1"));
    }

    #[test]
    fn layouts_are_named_by_their_channels() {
        let name = |labels: &[&str], channels| {
            layout_name(&MediaInfo {
                sample_rate: 48_000,
                channels,
                total_frames: None,
                codec: "x".into(),
                channel_labels: labels.iter().filter_map(|l| Label::parse(l)).collect(),
                iamf: None,
            })
        };
        let front = ["M+030", "M-030", "M+000", "LFE1"];
        assert_eq!(name(&["M+000"], 1).as_deref(), Some("mono"));
        assert_eq!(name(&front, 4).as_deref(), Some("3.1"));
        let bed = [&front[..], &["M+110", "M-110", "U+030", "U-030"]].concat();
        assert_eq!(name(&bed, 8).as_deref(), Some("5.1.2"));
        assert_eq!(name(&[], 8), None);
    }

    #[test]
    fn tags_are_cleaned() {
        let mut slot = None;
        set(&mut slot, " \0a\u{1b}b\n ");
        assert_eq!(slot.as_deref(), Some("ab"));
        set(&mut slot, "later");
        assert_eq!(slot.as_deref(), Some("ab"), "the first one stays");
        let mut empty = None;
        set(&mut empty, "  ");
        assert_eq!(empty, None);
    }
}
