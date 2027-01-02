// SPDX-License-Identifier: Apache-2.0

//! What the engine plays: a source, what is known about it, and how far it
//! has been played.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use audio_ninja::artwork::Artwork;
use audio_ninja::decode::{DecodeError, FileDecoder, MediaInfo};
use audio_ninja::live::{LiveInput, LiveRead};
use audio_ninja::netstream::{NetRead, NetStream};
use audio_ninja::tags::Tags;
use audio_ninja::{AudioBlock, SpeakerDescriptor};
use tracing::warn;

use super::BLOCK_FRAMES;

/// Where a session's audio comes from.
pub(super) enum Source {
    File(FileDecoder),
    Live(Box<LiveInput>),
    /// A network stream (internet radio, a file over HTTP).
    Net(Box<NetStream>),
}

/// One read from a [`Source`].
pub(super) enum Read {
    Block(AudioBlock),
    /// A live input has nothing yet.
    Wait,
    End,
}

impl Source {
    /// `downstream`: frames already queued at the outputs, at the source's
    /// rate (a live input keeps its latency including them).
    pub(super) fn read_block(&mut self, frames: usize, downstream: usize) -> Result<Read, String> {
        match self {
            Source::File(d) => match d.read_block(frames) {
                Ok(Some(b)) => Ok(Read::Block(b)),
                Ok(None) => Ok(Read::End),
                Err(e) => Err(e.to_string()),
            },
            Source::Live(l) => Ok(match l.read_block(frames, downstream) {
                LiveRead::Block(b) => Read::Block(b),
                LiveRead::Wait => Read::Wait,
            }),
            Source::Net(n) => Ok(match n.read_block(frames) {
                NetRead::Block(b) => Read::Block(b),
                NetRead::Wait => Read::Wait,
                NetRead::End => Read::End,
            }),
        }
    }

    /// Move to `frame`. A live input cannot: it starts again at its target
    /// latency, and the position carries on from `frame`.
    pub(super) fn seek(&mut self, frame: u64) -> Result<u64, String> {
        match self {
            Source::File(d) => d.seek(frame).map_err(|e| e.to_string()),
            Source::Live(l) => {
                l.reset();
                Ok(frame)
            }
            // A stream carries on from what is buffered.
            Source::Net(_) => Ok(frame),
        }
    }

    /// Render for these speakers, or for headphones, from here on (IAMF).
    /// Returns the new properties if that changed the channels.
    pub(super) fn set_room(
        &mut self,
        room: &[SpeakerDescriptor],
        headphones: bool,
    ) -> Option<MediaInfo> {
        let Source::File(d) = self else {
            return None;
        };
        match d.set_room(room, headphones) {
            Ok(true) => Some(d.info().clone()),
            Ok(false) => None,
            Err(e) => {
                warn!("cannot render for this layout: {e}");
                None
            }
        }
    }

    /// The output device a live input hears.
    pub(super) fn captures(&self) -> Option<&str> {
        match self {
            Source::Live(l) => l.captures(),
            Source::File(_) | Source::Net(_) => None,
        }
    }

    /// Why a seek request is refused, for sources that cannot seek.
    pub(super) fn seek_refusal(&self) -> Option<&'static str> {
        match self {
            Source::File(_) => None,
            Source::Live(_) => Some("a live input cannot seek"),
            Source::Net(_) => Some("a network stream cannot seek"),
        }
    }
}

/// A file, a live input or a stream.
pub(super) struct Track {
    /// What [`Next`] called it.
    pub(super) id: Option<String>,
    /// The file played; `None` for anything else.
    pub(super) file: Option<PathBuf>,
    pub(super) media: MediaInfo,
    pub(super) source: Source,
    /// Of a file. A stream's can change.
    tags: (Arc<Tags>, Option<Artwork>),
    /// Position (file frames) the master's frame counter is measured from.
    pub(super) seek_base: u64,
    /// Master `frames_played` at the last seek/stop.
    pub(super) played_base: u64,
}

impl Track {
    pub(super) fn new(source: Source, file: Option<PathBuf>) -> Self {
        let (media, tags) = match &source {
            Source::File(d) => (d.info().clone(), (Arc::new(d.tags()), d.cover())),
            Source::Live(l) => (l.info().clone(), Default::default()),
            Source::Net(n) => (n.info().clone(), Default::default()),
        };
        Self {
            id: None,
            file,
            media,
            source,
            tags,
            seek_base: 0,
            played_base: 0,
        }
    }

    /// `mix`: the IAMF mix presentation to play.
    pub(super) fn open(path: PathBuf, mix: Option<u32>) -> Result<Self, DecodeError> {
        let mut decoder = FileDecoder::open(&path)?;
        if let Some(id) = mix {
            decoder.set_mix(id)?;
        }
        Ok(Self::new(Source::File(decoder), Some(path)))
    }

    pub(super) fn name(&self) -> String {
        match (&self.file, &self.source) {
            (Some(p), _) => p.display().to_string(),
            (None, Source::Live(l)) => format!("live input {}", l.name()),
            (None, Source::Net(n)) => format!("stream {}", n.url()),
            (None, Source::File(_)) => "file".into(),
        }
    }

    pub(super) fn tags(&self) -> (Arc<Tags>, Option<Artwork>) {
        match &self.source {
            Source::Net(n) => n.tags(),
            _ => self.tags.clone(),
        }
    }

    /// File position, from the master's output frames at `out_rate`.
    pub(super) fn position(&self, frames_played: u64, out_rate: u32) -> u64 {
        let played = frames_played.saturating_sub(self.played_base);
        let played = if out_rate == self.media.sample_rate {
            played
        } else {
            (played as u128 * self.media.sample_rate as u128 / out_rate as u128) as u64
        };
        let pos = self.seek_base + played;
        match self.media.total_frames {
            Some(total) => pos.min(total),
            None => pos,
        }
    }

    /// How long it still plays, as far as that is known. `queued`: what the
    /// outputs have and haven't played.
    pub(super) fn remaining(
        &self,
        frames_played: u64,
        out_rate: u32,
        queued: Duration,
    ) -> Option<Duration> {
        let time = |frames| {
            Duration::from_secs_f64(frames as f64 / f64::from(self.media.sample_rate.max(1)))
        };
        match &self.source {
            Source::File(_) => {
                let at = self.position(frames_played, out_rate);
                Some(time(self.media.total_frames?.saturating_sub(at)))
            }
            Source::Live(_) => None,
            Source::Net(n) => Some(time(n.remaining()?) + queued),
        }
    }
}

/// A track that is opened while another one still plays, to follow it without
/// a pause ([`super::AudioEngineHandle::set_next`]).
pub struct Next {
    pub(super) track: Track,
}

impl Next {
    fn new(id: String, mut track: Track) -> Self {
        track.id = Some(id);
        Self { track }
    }

    /// Open a file and decode its beginning. That can take a while: not for
    /// an async task. `id` tells the caller later what follows or has
    /// followed.
    pub fn open(id: String, path: PathBuf) -> Result<Self, String> {
        let mut track = Track::open(path, None).map_err(|e| e.to_string())?;
        if let Source::File(d) = &mut track.source {
            d.prepare(4 * BLOCK_FRAMES).map_err(|e| e.to_string())?;
        }
        Ok(Self::new(id, track))
    }

    pub fn stream(id: String, stream: NetStream) -> Self {
        Self::new(id, Track::new(Source::Net(Box::new(stream)), None))
    }

    pub fn id(&self) -> &str {
        self.track.id.as_deref().unwrap_or_default()
    }
}
