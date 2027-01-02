# Plan: D8 shuffle, repeat and saved playlists

- **Card**: D8 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/D8-shuffle-repeat-playlists`

## Design

- **The queue's items are always in the order they play.** Shuffle moves them, and the queue remembers the ids in their
  old order. So "up next", next, previous, moving an item and every client that counts with `current_index` stay right
  without knowing of shuffle, and what plays next is known before it does, which playing without a gap will need.
- **Shuffle mixes what comes after the current item only.** The queue keeps what has played, often for days, and nobody
  who presses shuffle wants that back.
- **Repeat** is `off`, `all` or `one`. It is decided where the watcher sees a track end. A round that is skipped through
  because nothing loads ends after each item has had one try.
- **A playlist holds queue items**, so what plays from the queue can be in it. Each is a TOML file in `playlists/` beside
  the setup file: the setup is written whole and sent to every client at each change, and a playlist can have 10,000
  items.
- **Playing a playlist replaces the queue**, unlike playing a folder. Otherwise the same evening's music would pile up in
  the queue, and repeat would repeat all of it.
- **Setup file**: optional keys under `[queue]`, so no new version of the format.

## Steps

1. Shuffle, repeat and their place in the setup file, with unit tests. `POST /queue/mode`.
2. Playlists: files, API, event topic. Uploads that are in one stay.
3. Home Assistant: a switch and a select, and both as attributes for the Universal media player.
4. `audio-ninja queue` and `audio-ninja playlist`.
5. The app: two buttons in Now playing and on the queue, **Save**, a section for playlists, and where **+** adds to.
6. Docs, changelog, roadmap, report.
