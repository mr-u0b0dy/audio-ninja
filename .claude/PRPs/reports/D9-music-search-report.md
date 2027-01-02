# Report: D9 search, artists and albums

- **Plan**: [D9-music-search.plan.md](../plans/completed/D9-music-search.plan.md)
- **Branch**: `feat/D9-music-search`
- **Status**: built and tested on one computer with generated files and simulated sound

## What was built

- **Core**: `Tags` has the album artist and the disc number.
- **Daemon**: the index knows library paths and is saved (`library/saved.rs`). `library/catalogue.rs` makes artists and
  albums from it and searches. `GET /library/search`, `/library/artists`, `/library/albums`; `GET /library` lists
  `artist:<id>` and `album:<id>`, and everything that takes a library path takes these.
- **Command line**: `audio-ninja library search|artists|albums`.
- **The app**: a search field in the music library, **Folders**, **Artists** or **Albums** to browse by, and results in
  three groups. The library moved to the top of Sources, so that the field is in sight on a phone.

## Decisions

- **Every word has to be somewhere**, in any order and also as part of a word. Names count before artists and albums, and
  beginnings of words before their middles. Accents, capitals and punctuation don't count; vowel signs of scripts such as
  Devanagari do.
- **The album artist decides whose an album is.** Without one, it is the songs of one folder, and belongs to the artist
  that all their names begin with, else to "several artists".
- **The same songs in two folders are two albums**, so that FLAC and MP3 copies don't play one after the other.
- **A name that is the album's artist with guests isn't listed**, only found.
- **A file is known by size and time**, as before. So a tag editor that keeps both isn't noticed.
- **No new crate in the tree**: `icu_normalizer` was there already, for internet addresses.

## "Done when" check

| Item | Evidence |
|---|---|
| Find tracks, artists and albums | `library_search_tests::test_search_finds_tracks_albums_and_artists`, `catalogue::tests` |
| Queue and save them | `test_albums_and_artists_play_queue_and_save_like_folders`, `e2e_library_and_upload` (command line), `e2e/search.spec.ts` (the app in Chromium on a real daemon) |
| Files that come, go and change | `test_files_that_come_go_or_change_are_noticed` |
| A drive that is away | `test_a_drive_that_is_away_is_not_searched_and_comes_back` |
| Restart without reading again | `test_a_restart_does_not_read_unchanged_files_again`, `saved::tests` |
| A large library | `a_large_library`, by hand: see below |

## Measured

Generated FLAC files of 0.3 s, 10 to an album and 40 to an artist, on a cloud computer with 4 processors and a fast disk,
in an optimised build:

| | 20,000 files | 50,000 files |
|---|---|---|
| Reading all of them | 23 s | 62 s |
| The first search after that | 0.17 s | 0.45 s |
| Every other search | 2 to 8 ms | 4 to 13 ms |
| After a restart, until search works and every file was looked at | 0.3 s | 1.0 s |
| The saved file | 8 MB | 21 MB |

The most memory that the test used with 50,000 files was 143 MB. Most of the reading time is the rest of 1 ms after each
file, which leaves the disk to playback.

## Left out

- **Tags of WAV files.** The decoder (symphonia 0.6.1) reads them and throws them away, so D7's "RIFF tags" never worked.
  Such files are found by their names and folders.
- Covers in the lists, genres, years and composers, corrections of mistyped words.
- Search in Home Assistant and in the terminal screens (`audio-ninja tui`).

## Not tested

A real collection, a network drive or another slow one, a Raspberry Pi, a real phone, real speakers.
