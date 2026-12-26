# Plan: D7 Music library folders + upload from device

## Summary
The daemon shows music folders of its own computer through the API, with tags, and any track
or folder can be queued. A phone or browser can send it a file, which lands in an uploads
folder the daemon looks after and shows beside the others.

## User Story
As someone on a phone or a web page, I want to play music that is on the daemon's computer,
or on my phone, so that I don't need the desktop app's file dialog.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: D7, Music library folders + upload from device
- **Branch**: `feat/D7-music-library`
- **Depends on**: D2 (merged)

## Design
- **Library paths**: clients never see or send paths of the daemon's file system. A library
  path is `<folder id>/<sub folder>/<file>`; `uploads` is the id of the uploads folder. Every
  component must be one plain name (no `..`, separators, drive or stream names, hidden
  names), and the result, with symlinks resolved, must still be inside the folder. Queue
  items keep the library path and resolve it again when they play.
- **Folders** (`crates/daemon/src/library/`): absolute, existing, readable, not a whole
  drive, not inside or around one another. Read-only: nothing there is ever written.
- **Tags** (core `tags.rs`): title, artist, album, track number, duration, channels and
  layout, read with symphonia (IAMF through `FileDecoder`). A background scan fills an
  in-memory index at start and after a folder is added; a listing reads what the scan has
  not reached yet, for a limited time, and says which tracks are still unread.
- **Uploads**: `POST /api/v1/library/upload?name=` with the file as the body, streamed to a
  `.part` file. Checked in order: extension, declared length, content encoding, bytes as
  they arrive (size limit, stall timeout), then that it opens as audio. Only then does it get
  its name. The folder carries a marker file; the daemon refuses to manage (and so to clean
  up) a folder with other files in it that lacks the marker.
- **Cleanup**: uploads older than 30 days go, and the oldest go when the folder would pass
  5 GB. Files in the queue or loaded in the player stay.
- **Setup file**: optional `[library]` section (`[[library.folders]]`,
  `[library.uploads]`), like the sections before it, so no version bump. The uploads folder
  can be moved only there, not through the API.
- **API**: `GET /library?path=`, `POST /library/queue`, `POST /library/upload`,
  `DELETE /library/uploads/{name}`, `GET|POST /library/folders`,
  `DELETE /library/folders/{id}`, `POST /library/uploads` (settings),
  `POST /library/rescan`. All behind the API token like the rest (A3).
- **CLI**: `audio-ninja library list|queue|upload|delete|folders|add|remove|uploads|rescan`.
- **UI**: pending J5 (Sources) and J8 (Settings).

## Tests
Browse a fixture library with tags; refuse `..`, encoded separators, absolute paths, hidden
names and symlinks that lead out (files and folders); refuse wrong extensions, archives,
compressed bodies, files that are not audio, and bodies past the limit with and without a
declared length, leaving nothing behind; upload, queue and play a file to its end; cleanup
by age and size spares queued files; no token from another device means `401`; an older setup
file loads without the section.

## Validation
`cargo fmt`, `cargo clippy --all-targets -D warnings`, daemon, core and CLI tests,
`make ui-types` after the OpenAPI change.
