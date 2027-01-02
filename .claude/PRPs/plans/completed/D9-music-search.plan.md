# Plan: D9 search, artists and albums

- **Card**: D9 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/D9-music-search`

## Design

- **The index that D7 fills is the source.** It already reads the tags of every file in the background. It now also knows
  each file's library path, and the tags gain the album artist and the disc.
- **It is saved** in a file beside the uploads folder, one line of JSON for each music file. A start then only looks at
  which files are there, their size and time. On a slow drive, reading the tags is what takes long.
- **No file watcher**: it doesn't work on network drives, and needs a handle for each folder. Instead a search, or a list
  of artists or albums, starts a look at the files when the last one is older than 5 minutes, or than 20 times what it
  took. Drives can sleep while nobody searches.
- **Artists and albums are made from the index** in one go when something in it has changed, and kept in memory. A search
  goes through all of it: tens of thousands of short texts take a few milliseconds, so there is no search engine and no
  database.
- **An artist or album is a library path** (`artist:<id>`, `album:<id>`). So listing, queueing and adding to a playlist
  work with the calls there are, and with the clients that use them. The id is made from the name, and stays.
- **A drive that is away** keeps what is known of it, and is left out of every answer.

## Steps

1. Core: album artist and disc number in `Tags`.
2. Daemon: library paths in the index, the saved file, `catalogue.rs` with the search, three calls.
3. `audio-ninja library search|artists|albums`.
4. The app: a search field, folders, artists or albums to browse by, and the results.
5. A test that makes a large library and measures it.
6. Docs, changelog, roadmap, report.
