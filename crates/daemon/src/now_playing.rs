// SPDX-License-Identifier: Apache-2.0

//! What is playing, in one place whatever it comes from: a file's tags, a
//! station's titles, or what a phone, an app or a server says it sends.
//!
//! - `GET /api/v1/now-playing`: title, artist, album and where the cover is.
//! - `GET /api/v1/now-playing/artwork`: the cover itself. It needs the API
//!   token like the rest.
//!
//! The `now_playing` event carries the same [`NowPlaying`]. Anything else
//! that tells people what plays calls [`now_playing`].
//!
//! Covers are never decoded here, and only what [`Artwork`] lets through is
//! served, with headers that keep a browser from taking it for anything
//! but a picture.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tracing::debug;

use audio_ninja::artwork::{self, Artwork};
use audio_ninja::receiver::may_fetch_cover;

use crate::audio_engine::EngineSnapshot;
use crate::netstream::{check_url, client_for, CONNECT_TIMEOUT};
use crate::AppState;

const ARTWORK_PATH: &str = "/api/v1/now-playing/artwork";
/// Longest a cover may take to arrive.
const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// What kind of source plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    /// Internet radio, or a file over HTTP.
    Stream,
    /// An input of this computer.
    Input,
    /// Sent by a phone, an app or a server.
    Receiver,
}

/// What `GET /now-playing` and the `now_playing` event show. Everything is
/// absent (`null`) when nothing is loaded.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NowPlaying {
    pub kind: Option<Kind>,
    /// Never empty: when nothing gives the track a name, it is the file's,
    /// the station's or the input's.
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub artwork: Option<ArtworkLink>,
}

/// Where to get the cover. The address changes with the picture.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ArtworkLink {
    pub id: String,
    pub url: String,
    pub content_type: &'static str,
}

impl From<&Artwork> for ArtworkLink {
    fn from(a: &Artwork) -> Self {
        let id = a.id();
        Self {
            url: format!("{ARTWORK_PATH}?id={id}"),
            content_type: a.mime(),
            id,
        }
    }
}

/// `Artist - Song`, the usual form of a station's title, in two. A title
/// that is not in that form stays whole.
fn split_title(title: &str) -> (Option<String>, String) {
    match title.split_once(" - ") {
        Some((artist, song)) if !artist.trim().is_empty() && !song.trim().is_empty() => {
            (Some(artist.trim().into()), song.trim().into())
        }
        _ => (None, title.trim().into()),
    }
}

/// `song` for `/music/song.flac`.
fn stem(path: &std::path::Path) -> String {
    path.file_stem()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// What `snap` plays, and its cover.
pub fn now_playing(state: &AppState, snap: &EngineSnapshot) -> (NowPlaying, Option<Artwork>) {
    let tags = &snap.tags;
    let mut now = NowPlaying {
        title: tags.title.clone(),
        artist: tags.artist.clone(),
        album: tags.album.clone(),
        ..NowPlaying::default()
    };
    let mut cover = snap.cover.clone();
    if let Some((track, sent)) = state.receivers.playing(snap) {
        // The sender knows best; what it leaves out may be in the audio.
        now.kind = Some(Kind::Receiver);
        if track.title.is_some() {
            now.artist = track.artist;
            now.album = track.album;
        }
        let device = snap.live.as_ref().map(|l| l.device.clone());
        now.title = track.title.or(now.title).or(device);
        cover = sent.or(cover);
    }
    if let Some(s) = &snap.stream {
        now.kind.get_or_insert(Kind::Stream);
        // A station's title is newer than the tags at its start.
        let better = now.kind == Some(Kind::Stream) || now.title.is_none();
        if let Some(title) = s.title.as_ref().filter(|_| better) {
            let (artist, song) = split_title(title);
            (now.artist, now.title, now.album) = (artist, Some(song), None);
        }
        let host = || {
            let url = reqwest::Url::parse(&s.url).ok()?;
            url.host_str().map(str::to_string)
        };
        now.title = now
            .title
            .or_else(|| state.queue.title_of(snap.load_seq))
            .or_else(|| s.station.clone())
            .or_else(host);
    } else if let Some(l) = &snap.live {
        now.kind.get_or_insert(Kind::Input);
        now.title.get_or_insert_with(|| l.device.clone());
    } else if let Some(path) = &snap.file {
        now.kind = Some(Kind::File);
        // The name it was queued under, if someone gave it one.
        now.title = state
            .queue
            .title_of(snap.load_seq)
            .or(now.title)
            .or_else(|| Some(stem(path)));
    } else {
        return (NowPlaying::default(), None);
    }
    now.artwork = cover.as_ref().map(ArtworkLink::from);
    (now, cover)
}

/// GET /api/v1/now-playing
pub async fn get_now_playing(State(state): State<AppState>) -> Json<NowPlaying> {
    let snap = state.engine.read().await.audio().snapshot();
    Json(now_playing(&state, &snap).0)
}

#[derive(Deserialize)]
pub struct ArtworkQuery {
    /// The picture that was meant; `404` once another one plays.
    id: Option<String>,
}

/// GET /api/v1/now-playing/artwork
pub async fn get_artwork(
    State(state): State<AppState>,
    Query(query): Query<ArtworkQuery>,
) -> Response {
    let snap = state.engine.read().await.audio().snapshot();
    let cover = now_playing(&state, &snap).1;
    let Some(cover) = cover.filter(|c| query.id.as_ref().is_none_or(|id| *id == c.id())) else {
        let why = Json(serde_json::json!({ "error": "no such cover" }));
        return (StatusCode::NOT_FOUND, why).into_response();
    };
    // With an id, the address always gives the same picture.
    let cache = if query.id.is_some() {
        "private, max-age=86400, immutable"
    } else {
        "no-store"
    };
    let headers: HeaderMap = [
        (header::CONTENT_TYPE, cover.mime()),
        (header::CACHE_CONTROL, cache),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
    ]
    .into_iter()
    .map(|(name, value)| (name, HeaderValue::from_static(value)))
    .collect();
    (headers, cover.data().to_vec()).into_response()
}

/// Fetch the cover at `url`, which `sender` named for the audio at
/// `audio_url`. Only from where [`may_fetch_cover`] allows, whatever a name
/// resolves to; redirects are not followed.
pub async fn fetch_cover(url: &str, sender: IpAddr, audio_url: &str) -> Result<Artwork, String> {
    let url = check_url(url)?;
    let audio = check_url(audio_url)?;
    let with_audio = url.host_str() == audio.host_str();
    let allowed = Arc::new(move |ip| may_fetch_cover(sender, ip, with_audio));
    let client = client_for(&url, allowed, 0)?;
    let fetch = async {
        let resp = client.get(url).send().await.map_err(|e| e.to_string())?;
        if resp.status() != StatusCode::OK {
            return Err(format!("the server answered {}", resp.status()));
        }
        let too_large = "it is too large";
        if resp
            .content_length()
            .is_some_and(|n| n > artwork::MAX_BYTES as u64)
        {
            return Err(too_large.into());
        }
        let mut data = Vec::new();
        let mut body = resp.bytes_stream();
        while let Some(chunk) = body.next().await {
            data.extend_from_slice(&chunk.map_err(|e| e.to_string())?);
            if data.len() > artwork::MAX_BYTES {
                return Err(too_large.into());
            }
        }
        Artwork::new(&data).ok_or_else(|| "it is not a picture that can be shown".into())
    };
    let result = tokio::time::timeout(CONNECT_TIMEOUT + FETCH_TIMEOUT, fetch)
        .await
        .unwrap_or_else(|_| Err("it took too long".into()));
    if let Err(e) = &result {
        debug!("the cover {sender} named: {e}");
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_station_titles() {
        let two = |a: &str, b: &str| (Some(a.to_string()), b.to_string());
        assert_eq!(split_title("The Band - Song"), two("The Band", "Song"));
        assert_eq!(split_title("A - B - C"), two("A", "B - C"));
        for whole in ["News at ten", "Hi-Fi hour", " - Song", "Band - "] {
            assert_eq!(split_title(whole), (None, whole.trim().into()), "{whole}");
        }
    }
}
