// SPDX-License-Identifier: Apache-2.0

//! The library by song, artist and album, and the search.
//!
//! Made from the index when something in it has changed, and then only read.
//! Artists and albums are what the tags say:
//!
//! - Capitals, accents and punctuation make no difference to an artist.
//! - An album belongs to its album artist. Without that tag it is what is in
//!   one folder, and belongs to the artist that all its songs begin with
//!   ("Anna" and "Anna feat. Ben"), or else to several artists.
//! - The same songs in two folders, such as FLAC and MP3, are two albums.
//!
//! An artist or album has an id that is the same as long as its name is, also
//! on another day. `artist:<id>` and `album:<id>` can be given wherever a
//! library path can.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use audio_ninja::tags::AudioFile;
use icu_normalizer::DecomposingNormalizerBorrowed;

use super::paths::{natural_cmp, stem};

const ARTIST: &str = "artist:";
const ALBUM: &str = "album:";

/// A file that can be played, as the index has it.
pub struct Found {
    /// Its library path.
    pub path: Arc<str>,
    pub len: u64,
    pub audio: Arc<AudioFile>,
}

/// One song.
pub struct Song {
    pub found: Found,
    /// The title as it is searched.
    title: String,
    /// Everything that is searched: the tags, and what its path adds.
    key: String,
    album: Option<usize>,
}

impl Song {
    /// The file's name.
    pub fn name(&self) -> &str {
        let path = &self.found.path;
        path.rsplit('/').next().unwrap_or(path)
    }
}

pub struct Album {
    /// Names it like a library path.
    pub path: String,
    pub name: String,
    /// `None` when it is by several artists, or no one is named.
    pub artist: Option<String>,
    /// Its songs, in the order they play, as places in [`Catalogue::songs`].
    pub songs: Vec<usize>,
    pub duration_secs: f64,
    title: String,
    key: String,
    by: Option<String>,
}

pub struct Artist {
    /// Names them like a library path.
    pub path: String,
    pub name: String,
    /// Their albums, as places in [`Catalogue::albums`].
    pub albums: Vec<usize>,
    /// Their songs that are in none of these.
    pub songs: Vec<usize>,
    /// How many songs they have with those in the albums.
    pub song_count: usize,
    /// False for a name that is only another artist's with guests, like "Anna
    /// feat. Ben" on an album by Anna. A search finds it; a list leaves it out.
    pub listed: bool,
    key: String,
}

#[derive(Default)]
pub struct Catalogue {
    pub songs: Vec<Song>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
}

/// What a search found, best first, as places in the catalogue.
#[derive(Debug, Default, PartialEq)]
pub struct Hits {
    pub artists: Vec<usize>,
    pub albums: Vec<usize>,
    pub songs: Vec<usize>,
}

/// `text` as it is compared: small letters without accents, single spaces.
/// Apostrophes and full stops go and other punctuation is a space, so "dont
/// stop" finds "Don’t Stop!" and "rem" finds "R.E.M.". A name of nothing but
/// signs, like "!!!", stays.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    let whole = text.replace('&', " and ");
    let whole = DecomposingNormalizerBorrowed::new_nfkd().normalize(&whole);
    for c in whole.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            // Accents of Latin, Greek and Cyrillic letters. The signs that
            // other scripts need, like vowels in Hindi, stay.
            '\u{300}'..='\u{36f}' | '\'' | '’' | '‘' | '`' | '.' => continue,
            // Not seen: joiners and marks for the direction of writing.
            '\u{200b}'..='\u{200f}' => continue,
            'ß' => "ss",
            'æ' => "ae",
            'œ' => "oe",
            'ø' => "o",
            'ł' => "l",
            'đ' | 'ð' => "d",
            'þ' => "th",
            'ı' => "i",
            c if c.is_whitespace() || is_sign(c) => {
                space = true;
                continue;
            }
            _ => "",
        };
        if std::mem::take(&mut space) && !out.is_empty() {
            out.push(' ');
        }
        if plain.is_empty() {
            out.push(c);
        } else {
            out.push_str(plain);
        }
    }
    if out.is_empty() {
        return text.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    out
}

/// Punctuation and symbols. What is neither a letter nor a number but joins
/// letters, like the vowel signs of many scripts, is not one of them.
fn is_sign(c: char) -> bool {
    !c.is_alphanumeric()
        && (c.is_ascii()
            || matches!(c,
                '\u{80}'..='\u{bf}' | '×' | '÷'
                | '\u{2000}'..='\u{2bff}'
                | '\u{3000}'..='\u{303f}' | '・'
                | '\u{1f000}'..='\u{1faff}'))
}

/// An album's title as it tells albums apart: "Live" is not "Live!".
fn plain(text: &str) -> String {
    let text = text.to_lowercase();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Artists are sorted without their "The".
fn sort_key(key: &str) -> &str {
    key.strip_prefix("the ").unwrap_or(key)
}

/// FNV-1a, which stays the same in every version, over `parts`.
fn id(parts: &[&str]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in parts.join("\n").bytes() {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Whether `path` names an artist or an album.
pub fn is_virtual(path: &str) -> bool {
    path.strip_prefix(ARTIST)
        .or_else(|| path.strip_prefix(ALBUM))
        .is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The number of a folder that holds one disc of an album: "CD 2", "Disc 1".
fn disc_of(folder: &str) -> Option<u32> {
    let folder = folder.to_lowercase();
    let number = ["disc", "disk", "cd"]
        .iter()
        .find_map(|word| folder.strip_prefix(word))?;
    number.trim_matches([' ', '-', '_', '.', '#']).parse().ok()
}

/// The folder of a file, above one for a disc, and the number of that disc.
fn folder_and_disc(path: &str) -> (&str, Option<u32>) {
    let folder = path.rsplit_once('/').map_or("", |(f, _)| f);
    if let Some((above, last)) = folder.rsplit_once('/') {
        if let Some(disc) = disc_of(last) {
            return (above, Some(disc));
        }
    }
    (folder, None)
}

/// The spelling that most use, and of these the first.
fn most_used<'a>(spellings: impl Iterator<Item = &'a str>) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for s in spellings {
        *counts.entry(s).or_default() += 1;
    }
    let best = counts.iter().rev().max_by_key(|(_, n)| **n);
    best.map(|(s, _)| s.to_string()).unwrap_or_default()
}

/// Remembers folded names: a library has each of them many times.
#[derive(Default)]
struct Folded(HashMap<String, Arc<str>>);

impl Folded {
    fn get(&mut self, text: &str) -> Arc<str> {
        if let Some(known) = self.0.get(text) {
            return known.clone();
        }
        let folded: Arc<str> = fold(text).into();
        self.0.insert(text.into(), folded.clone());
        folded
    }
}

/// Which songs are an album together.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Group {
    title: String,
    /// The artist it belongs to, folded.
    by: Option<Arc<str>>,
    /// When the artist isn't enough to tell it from another.
    folder: Option<String>,
}

/// The artist that the names of all of `artists` begin with.
fn common_artist(artists: &HashSet<Arc<str>>) -> Option<Arc<str>> {
    let first = artists.iter().min_by_key(|a| a.len())?;
    artists
        .iter()
        .all(|a| a == first || a.strip_prefix(&**first).is_some_and(|r| r.starts_with(' ')))
        .then(|| first.clone())
}

impl Catalogue {
    pub fn new(mut found: Vec<Found>) -> Self {
        found.sort_by(|a, b| natural_cmp(&a.path, &b.path));
        let mut folded = Folded::default();
        let groups = group(&found, &mut folded);

        let mut songs: Vec<Song> = found.into_iter().map(|f| song(f, &mut folded)).collect();
        let mut albums = Vec::with_capacity(groups.len());
        for (group, mut members) in groups {
            members.sort_by_cached_key(|&i| {
                let tags = &songs[i].found.audio.tags;
                let disc = tags.disc_number;
                let disc = disc.or(folder_and_disc(&songs[i].found.path).1);
                Place {
                    disc: disc.unwrap_or(1),
                    number: tags.track_number.unwrap_or(u32::MAX),
                    path: songs[i].found.path.clone(),
                }
            });
            albums.push(album(&group, members, &songs, &mut folded));
        }
        albums.sort_by(|a, b| {
            natural_cmp(&a.title, &b.title)
                .then_with(|| a.by.cmp(&b.by))
                .then_with(|| a.path.cmp(&b.path))
        });
        for (at, album) in albums.iter().enumerate() {
            for &i in &album.songs {
                songs[i].album = Some(at);
            }
        }
        let artists = artists(&songs, &albums, &mut folded);
        Self {
            songs,
            albums,
            artists,
        }
    }

    pub fn album(&self, path: &str) -> Option<&Album> {
        self.albums.iter().find(|a| a.path == path)
    }

    pub fn artist(&self, path: &str) -> Option<&Artist> {
        self.artists.iter().find(|a| a.path == path)
    }

    /// Every song of an album or artist, in the order they play.
    pub fn songs_of(&self, path: &str) -> Option<Vec<&Song>> {
        let places = match (self.album(path), self.artist(path)) {
            (Some(album), _) => album.songs.clone(),
            (_, Some(artist)) => {
                let albums = artist.albums.iter().flat_map(|&a| &self.albums[a].songs);
                albums.chain(&artist.songs).copied().collect()
            }
            _ => return None,
        };
        Some(places.into_iter().map(|i| &self.songs[i]).collect())
    }

    /// What has every word of `query` in it, or the beginning or any other
    /// part of a word. Best first: what is called so, then what begins with
    /// it, then what has its words in the name.
    pub fn search(&self, query: &str) -> Hits {
        let whole = fold(query);
        let words: Vec<&str> = whole.split(' ').filter(|w| !w.is_empty()).collect();
        if words.is_empty() {
            return Hits::default();
        }
        let query = Query {
            whole: &whole,
            words: &words,
        };
        Hits {
            artists: query.best(self.artists.iter().map(|a| (&*a.key, &*a.key))),
            albums: query.best(self.albums.iter().map(|a| (&*a.title, &*a.key))),
            songs: query.best(self.songs.iter().map(|s| (&*s.title, &*s.key))),
        }
    }
}

struct Query<'a> {
    whole: &'a str,
    words: &'a [&'a str],
}

impl Query<'_> {
    /// The places of those that match, best first and otherwise as they come.
    fn best<'k>(&self, keys: impl Iterator<Item = (&'k str, &'k str)>) -> Vec<usize> {
        let mut hits: Vec<(u8, usize)> = keys
            .enumerate()
            .filter_map(|(i, (name, all))| Some((self.rank(name, all)?, i)))
            .collect();
        hits.sort_unstable();
        hits.into_iter().map(|(_, i)| i).collect()
    }

    fn rank(&self, name: &str, all: &str) -> Option<u8> {
        if !self.words.iter().all(|w| all.contains(w)) {
            return None;
        }
        let begins = |text: &str| {
            let begun = |w: &&str| text.split(' ').any(|t| t.starts_with(w));
            self.words.iter().all(begun)
        };
        Some(if name == self.whole || sort_key(name) == self.whole {
            0
        } else if name.starts_with(self.whole) || sort_key(name).starts_with(self.whole) {
            1
        } else if begins(name) {
            2
        } else if begins(all) {
            3
        } else if self.words.iter().all(|w| name.contains(w)) {
            4
        } else {
            5
        })
    }
}

/// Where a song is in its album.
#[derive(PartialEq, Eq)]
struct Place {
    disc: u32,
    number: u32,
    path: Arc<str>,
}

impl Ord for Place {
    fn cmp(&self, other: &Self) -> Ordering {
        self.disc
            .cmp(&other.disc)
            .then(self.number.cmp(&other.number))
            .then_with(|| natural_cmp(&self.path, &other.path))
    }
}

impl PartialOrd for Place {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The songs of each album, as places in `found`.
fn group(found: &[Found], folded: &mut Folded) -> BTreeMap<Group, Vec<usize>> {
    let mut groups: HashMap<Group, Vec<usize>> = HashMap::new();
    for (i, f) in found.iter().enumerate() {
        let tags = &f.audio.tags;
        let Some(title) = &tags.album else { continue };
        let by = tags.album_artist.as_deref().map(|a| folded.get(a));
        let folder = by.is_none().then(|| folder_and_disc(&f.path).0.to_string());
        let title = plain(title);
        groups
            .entry(Group { title, by, folder })
            .or_default()
            .push(i);
    }
    let mut albums: BTreeMap<Group, Vec<usize>> = BTreeMap::new();
    for (mut group, members) in groups {
        if group.by.is_none() {
            let artists: HashSet<Arc<str>> = members
                .iter()
                .filter_map(|&i| found[i].audio.tags.artist.as_deref())
                .map(|a| folded.get(a))
                .collect();
            group.by = common_artist(&artists);
            if group.by.is_some() {
                group.folder = None;
            }
        }
        albums.entry(group).or_default().extend(members);
    }
    // The same album twice: one in each folder.
    let double: Vec<Group> = albums
        .iter()
        .filter(|(group, members)| group.folder.is_none() && has_doubles(found, members))
        .map(|(group, _)| group.clone())
        .collect();
    for group in double {
        for i in albums.remove(&group).unwrap_or_default() {
            let folder = Some(folder_and_disc(&found[i].path).0.to_string());
            let apart = Group {
                folder,
                ..group.clone()
            };
            albums.entry(apart).or_default().push(i);
        }
    }
    albums
}

/// Whether a song is there twice, in two folders.
fn has_doubles(found: &[Found], members: &[usize]) -> bool {
    let mut folders = HashMap::new();
    members.iter().any(|&i| {
        let tags = &found[i].audio.tags;
        let (folder, disc) = folder_and_disc(&found[i].path);
        let (Some(number), Some(title)) = (tags.track_number, &tags.title) else {
            return false;
        };
        let song = (tags.disc_number.or(disc), number, plain(title));
        *folders.entry(song).or_insert(folder) != folder
    })
}

fn song(found: Found, folded: &mut Folded) -> Song {
    let tags = &found.audio.tags;
    let file = found.path.rsplit('/').next().unwrap_or_default();
    let title = fold(tags.title.as_deref().unwrap_or_else(|| stem(file)));
    let mut key = title.clone();
    for name in [&tags.artist, &tags.album_artist, &tags.album] {
        let Some(name) = name else { continue };
        let name = folded.get(name);
        if !key.contains(&*name) {
            key.push(' ');
            key.push_str(&name);
        }
    }
    // Folders and the file's name say what missing tags don't. The folder of
    // the library is left out: everything is in it.
    for part in found.path.split('/').skip(1) {
        let part: Cow<'_, str> = match part == file {
            true => fold(stem(part)).into(),
            false => folded.get(part).to_string().into(),
        };
        for word in part.split(' ') {
            if !key.contains(word) {
                key.push(' ');
                key.push_str(word);
            }
        }
    }
    Song {
        title,
        key,
        album: None,
        found,
    }
}

fn album(group: &Group, members: Vec<usize>, songs: &[Song], folded: &mut Folded) -> Album {
    let tags = || members.iter().map(|&i| &songs[i].found.audio.tags);
    let name = most_used(tags().filter_map(|t| t.album.as_deref()));
    let artist = group.by.as_ref().map(|by| {
        let all = || tags().flat_map(|t| [&t.album_artist, &t.artist]).flatten();
        most_used(all().map(String::as_str).filter(|a| folded.get(a) == *by))
    });
    let title = fold(&name);
    let mut key = title.clone();
    if let Some(by) = &group.by {
        key.push(' ');
        key.push_str(by);
    }
    let parts = [
        group.title.as_str(),
        group.by.as_deref().unwrap_or_default(),
        group.folder.as_deref().unwrap_or_default(),
    ];
    Album {
        path: format!("{ALBUM}{}", id(&parts)),
        name,
        artist,
        duration_secs: members
            .iter()
            .filter_map(|&i| songs[i].found.audio.duration_secs)
            .sum(),
        songs: members,
        title,
        key,
        by: group.by.as_deref().map(str::to_string),
    }
}

/// What is known of an artist while going through the songs.
#[derive(Default)]
struct Draft<'a> {
    spellings: Vec<&'a str>,
    albums: Vec<usize>,
    songs: Vec<usize>,
    listed: bool,
}

fn artists(songs: &[Song], albums: &[Album], folded: &mut Folded) -> Vec<Artist> {
    let mut drafts: HashMap<Arc<str>, Draft<'_>> = HashMap::new();
    for (at, album) in albums.iter().enumerate() {
        let (Some(by), Some(name)) = (&album.by, &album.artist) else {
            continue;
        };
        let draft = drafts.entry(by.as_str().into()).or_default();
        draft.spellings.push(name);
        draft.albums.push(at);
        draft.listed = true;
    }
    for (i, song) in songs.iter().enumerate() {
        let tags = &song.found.audio.tags;
        let on = song.album.map(|a| &albums[a]);
        let mut done: Option<Arc<str>> = None;
        for name in [&tags.artist, &tags.album_artist].into_iter().flatten() {
            let key = folded.get(name);
            if done.as_ref() == Some(&key) {
                continue;
            }
            let draft = drafts.entry(key.clone()).or_default();
            draft.spellings.push(name);
            let by = on.and_then(|a| a.by.as_deref());
            if by != Some(&*key) {
                draft.songs.push(i);
            }
            let guests = by.and_then(|by| key.strip_prefix(by));
            if !guests.is_some_and(|g| g.starts_with(' ')) {
                draft.listed = true;
            }
            done = Some(key);
        }
    }
    let mut artists: Vec<Artist> = drafts
        .into_iter()
        .map(|(key, mut draft)| {
            draft
                .songs
                .sort_by(|&a, &b| natural_cmp(&songs[a].title, &songs[b].title));
            (key, draft)
        })
        .map(|(key, draft)| Artist {
            path: format!("{ARTIST}{}", id(&[&key])),
            name: most_used(draft.spellings.into_iter()),
            song_count: draft.songs.len()
                + draft
                    .albums
                    .iter()
                    .map(|&a| albums[a].songs.len())
                    .sum::<usize>(),
            albums: draft.albums,
            songs: draft.songs,
            listed: draft.listed,
            key: key.to_string(),
        })
        .collect();
    artists.sort_by(|a, b| {
        natural_cmp(sort_key(&a.key), sort_key(&b.key)).then_with(|| a.key.cmp(&b.key))
    });
    artists
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio_ninja::tags::Tags;

    /// `path | title | artist | album | album artist | disc | number`, where
    /// what is empty is missing.
    fn library(lines: &[&str]) -> Catalogue {
        let found = lines.iter().map(|line| {
            let mut parts = line.split('|').map(str::trim);
            let mut next = || parts.next().filter(|p| !p.is_empty()).map(str::to_string);
            let path = next().unwrap();
            let tags = Tags {
                title: next(),
                artist: next(),
                album: next(),
                album_artist: next(),
                disc_number: next().map(|n| n.parse().unwrap()),
                track_number: next().map(|n| n.parse().unwrap()),
            };
            Found {
                path: path.into(),
                len: 1,
                audio: Arc::new(AudioFile {
                    tags,
                    duration_secs: Some(60.0),
                    sample_rate: 48_000,
                    channels: 2,
                    layout: None,
                    codec: "flac".into(),
                }),
            }
        });
        Catalogue::new(found.collect())
    }

    fn files<'a>(songs: impl IntoIterator<Item = &'a Song>) -> Vec<&'a str> {
        songs.into_iter().map(|s| stem(s.name())).collect()
    }

    fn found(c: &Catalogue, query: &str) -> Vec<String> {
        let hits = c.search(query).songs;
        let songs = hits.into_iter().map(|i| &c.songs[i]);
        files(songs).into_iter().map(str::to_string).collect()
    }

    /// `Title by Artist: files`.
    fn albums(c: &Catalogue) -> Vec<String> {
        c.albums
            .iter()
            .map(|a| {
                let by = a.artist.as_deref().unwrap_or("several");
                let songs = files(a.songs.iter().map(|&i| &c.songs[i])).join(" ");
                format!("{} by {by}: {songs}", a.name)
            })
            .collect()
    }

    #[test]
    fn names_are_compared_without_what_people_leave_out() {
        for (name, folded) in [
            ("Björk", "bjork"),
            ("Sigur Rós", "sigur ros"),
            ("MØ", "mo"),
            ("Don’t  Stop!", "dont stop"),
            ("R.E.M.", "rem"),
            ("AC/DC", "ac dc"),
            ("Simon&Garfunkel", "simon and garfunkel"),
            ("Straße", "strasse"),
            ("!!!", "!!!"),
            (" ÷ ", "÷"),
            ("Ｆｕｌｌ", "full"),
            ("Ελλάδα", "ελλαδα"),
            ("किशोर कुमार", "किशोर कुमार"),
            ("", ""),
        ] {
            assert_eq!(fold(name), folded, "{name:?}");
        }
        // Marks that make another word stay, in the same form on both sides.
        assert_eq!(fold("が"), fold("か\u{3099}"));
        assert_ne!(fold("が"), fold("か"));
        assert_ne!(fold("कि"), fold("का"));
    }

    #[test]
    fn search_puts_the_best_first() {
        let c = library(&[
            "m/a/1.flac | Water | Ann | Rivers | | | 1",
            "m/a/2.flac | Low Water | Ann | Rivers | | | 2",
            "m/a/3.flac | Underwater | Ann | Rivers | | | 3",
            "m/a/4.flac | Waterfall | Ann | Rivers | | | 4",
            "m/b/5.flac | Stone | The Waterboys | Ashore | | | 1",
            "m/b/6.flac | Sand | The Waterboys | Ashore | | | 2",
            "m/Wasser/07 untitled.flac",
        ]);
        assert_eq!(found(&c, "water"), ["1", "4", "2", "5", "6", "3"]);
        assert_eq!(found(&c, "  ANN wat "), ["1", "2", "4", "3"]);
        assert_eq!(found(&c, "ashore sand"), ["6"]);
        assert_eq!(found(&c, "wasser"), ["07 untitled"]);
        assert!(found(&c, "ann ashore").is_empty());
        assert!(found(&c, " .' ").is_empty());
        assert_eq!(c.search(""), Hits::default());

        let hits = c.search("waterboys");
        assert_eq!(c.artists[hits.artists[0]].name, "The Waterboys");
        assert_eq!(c.albums[hits.albums[0]].name, "Ashore");
    }

    #[test]
    fn albums_are_what_belongs_together() {
        let c = library(&[
            // One album on two discs, without tags that say so.
            "m/x/CD 1/b1.flac | One | Ann | Both | | | 1",
            "m/x/CD 2/a1.flac | Two | Ann feat. Ben | Both | | | 1",
            "m/x/CD 1/b2.flac | Three | Ann | BOTH | | | 2",
            // By disc and number, not by name; the tags say whose it is.
            "m/y/z.flac | A | Ben | Live | Ann | 1 | 1",
            "m/y/a.flac | B | Ann | Live | Ann | 2 | 1",
            "m/y/b.flac | C | Ann | Live | Ann | 1 | 10",
            // Another album of that name, and a collection.
            "m/w/l.flac | A | Cid | Live | | | 1",
            "m/v/1.flac | A | Cid | Hits | | | 1",
            "m/v/2.flac | B | Ann | Hits | | | 2",
            // Without an album.
            "m/v/3.flac | Alone | Dee",
        ]);
        assert_eq!(
            albums(&c),
            [
                "Both by Ann: b1 b2 a1",
                "Hits by several: 1 2",
                "Live by Ann: z b a",
                "Live by Cid: l"
            ]
        );
        assert_eq!(c.albums[0].duration_secs, 180.0);
    }

    #[test]
    fn the_same_album_in_two_formats_is_two() {
        let c = library(&[
            "m/flac/1.flac | One | Ann | Both | Ann | | 1",
            "m/flac/2.flac | Two | Ann | Both | Ann | | 2",
            "m/mp3/1x.mp3 | One | Ann | Both | Ann | | 1",
            "m/mp3/2x.mp3 | Two | Ann | Both | Ann | | 2",
        ]);
        assert_eq!(albums(&c).len(), 2);
        assert!(albums(&c).contains(&"Both by Ann: 1 2".to_string()));
        assert_ne!(c.albums[0].path, c.albums[1].path);
        assert_eq!(c.artists.len(), 1);
        assert_eq!(c.artists[0].song_count, 4);
    }

    #[test]
    fn artists_have_their_albums_and_their_other_songs() {
        let c = library(&[
            "m/a/1.flac | One | The Ants | Nest | | | 1",
            "m/a/2.flac | Two | the ants feat. Bee | Nest | | | 2",
            "m/b/3.flac | Three | Bee | Meadow | Various Artists | | 1",
            "m/b/4.flac | Four | The Ants | Meadow | Various Artists | | 2",
            "m/5.flac | Five | BEE",
            "m/6.flac | Six | Bee",
        ]);
        let list: Vec<(&str, usize, bool)> = c
            .artists
            .iter()
            .map(|a| (a.name.as_str(), a.song_count, a.listed))
            .collect();
        assert_eq!(
            list,
            [
                ("The Ants", 3, true),
                ("the ants feat. Bee", 1, false),
                ("Bee", 3, true),
                ("Various Artists", 2, true),
            ]
        );
        let ants = c.artists[0].path.as_str();
        assert!(is_virtual(ants), "{ants}");
        assert_eq!(files(c.songs_of(ants).unwrap()), ["1", "2", "4"]);
        let nest = c.albums.iter().find(|a| a.name == "Nest").unwrap();
        assert_eq!(files(c.songs_of(&nest.path).unwrap()), ["1", "2"]);
        // The same on another day, when there is more.
        let later = library(&[
            "m/0.flac | Zero | Ant",
            "m/a/1.flac | One | The  Ants | nest | | | 1",
        ]);
        assert!(later.artist(ants).is_some());
        assert!(later.album(&nest.path).is_some());
        assert!(c.songs_of("artist:0000000000000000").is_none());
        for other in [
            "artist:",
            "artist:x",
            "album",
            "music/a",
            "artist:../0000000000000",
        ] {
            assert!(!is_virtual(other), "{other}");
        }
    }
}
