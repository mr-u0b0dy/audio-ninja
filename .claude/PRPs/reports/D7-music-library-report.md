# Report: D7 Music library folders + upload from device

- **Plan**: [D7-music-library.plan.md](../plans/completed/D7-music-library.plan.md)
- **Branch**: `feat/D7-music-library`
- **Status**: built and tested in simulation / loopback only (null output, local requests).
  API, CLI and setup file; UI pending J5 and J8

## What was built

- **Core**: `tags.rs`: `Tags` (title, artist, album, track number) and `AudioFile` (tags,
  length, rate, channels, layout name from L3's channel labels, codec). `FileDecoder::tags()`
  has the tags read when a file opens (ID3, Vorbis comments, MP4, RIFF); I2 can use it.
- **Daemon** (`crates/daemon/src/library/`):
  - `paths.rs`: library paths (`<folder id>/<sub folder>/<file>`) and the checks on them, the
    accepted extensions, safe names for uploads, natural sort order.
  - `index.rs`: the in-memory tag index, the background scan, folder listing.
  - `uploads.rs`: storing an upload as it arrives, the folder's marker file, cleanup.
  - `mod.rs`: `Library` on `AppState`, the settings and the `/api/v1/library` handlers.
- **Queue**: items can name a library track (`library`) instead of a file or URL; it is
  resolved and checked again each time it plays. `add_all` queues a folder at once.
- **Setup file**: optional `[library]` section; still version 3, with an old-file test.
- **CLI**: `audio-ninja library list|queue|upload|delete|folders|add|remove|uploads|rescan`.
- **UI**: no new screen. Now playing and "Up next" (J4) name library tracks properly, and the
  API types are regenerated.
- **Docs**: new guide "Music library and uploads", API reference, OpenAPI, configuration, CLI
  guide, SECURITY.md, CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence |
|---|---|
| Browse a fixture library | `library_tests::test_browse_shows_folders_and_tagged_tracks` |
| Reject `..` and symlink escapes | `test_paths_cannot_leave_the_folders` (browse, queue and delete), `paths::tests` |
| Play an uploaded file end to end | `test_an_uploaded_file_plays_to_its_end` (sent in pieces without a length, stored byte for byte, played to its last frame) |
| Size and type limits, zip bombs | `test_uploads_stop_at_the_limit` (declared length, endless body), `test_uploads_that_are_not_playable_files_are_refused` (archives, renamed archives, compressed bodies, forms) |
| Auth as A3 | `test_other_devices_need_the_token_and_web_pages_are_refused` |
| Cleanup | `uploads::tests`, `test_a_folder_with_other_files_is_never_used_for_uploads` |

## Decisions and deviations

- **Library paths, not file paths**: clients never send or get a path of the daemon's file
  system while browsing, and an escape through a link answers like a missing file.
- **The body is the file, not a form**: a browser can send a `File` as it is with `fetch`, it
  needs no multipart parser, and a page of another origin can't send it without a preflight.
- **"Zip bombs"**: nothing is unpacked anywhere. Archives are refused by name and by content,
  compressed bodies by header, and a body is cut off at the limit as it arrives.
- **Limits** (all can be changed): 500 MB a file, 5 GB together, 30 days. Four uploads at a
  time; 30 s without data ends one. Files in the queue or in the player are never cleaned up.
- **The daemon deletes only in a folder it made**, marked with a file. The uploads folder can
  be moved only in the setup file, because files are deleted there.
- **Anyone with the API token can add a folder**, as they can already play any file by path
  (`load-file`). Whole drives are refused. SECURITY.md says so.
- **The index is in memory**, read again at each start (1 ms rest per file); a listing reads
  what is missing for up to 0.4 s. No file watcher: a listing always reads the folder itself,
  so new files show at once.
- **No live event of its own**: the `config` event carries changes to the folders. A client
  asks again while `index.scanning` is true.
- **Not included**: search, artwork (I2), playlist files, tags of IAMF files (they have none).

## For later phases

- **J5 (Sources)**: `GET /library?path=` for browsing, `POST /library/queue` for "add" and "play
  now", `POST /library/upload?name=` with the `File` as the body. Check the size against
  `uploads.max_file_mb` from `GET /library/folders` first: a daemon that refuses a large body
  closes the connection, which a browser reports as a network error. Use `uploads.extensions`
  for the file picker. `fetch` has no upload progress; `XMLHttpRequest` does.
- **J8 (Settings)**: `GET|POST /library/folders`, `DELETE /library/folders/{id}`,
  `POST /library/uploads`. The desktop app on the daemon's computer can offer a folder dialog;
  elsewhere the path has to be typed. Say there that uploads are deleted after a while.

## Not tested

- Real phones or browsers sending files; real speakers; large libraries (thousands of files) or
  network drives.
- The symlink tests run on Linux and macOS; on Windows, where making a link needs extra
  rights, junctions are not covered.

## Licensing

No new crates. The CLI turns on reqwest's `stream` feature, which the daemon already used.
The four tagged fixtures are generated tones made with FFmpeg.
