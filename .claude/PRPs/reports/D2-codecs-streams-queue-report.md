# Report: D2 More codecs + network streams + play queue

- **Plan**: [D2-codecs-streams-queue.plan.md](../plans/completed/D2-codecs-streams-queue.plan.md)
- **Branch**: `feat/D2-codecs-streams-queue`
- **Status**: built and tested in simulation / loopback only (a local test HTTP server;
  no real radio station or speaker)

## What was built

- **Formats** (core): symphonia features `mp3`, `aac`, `alac`, `vorbis`, `ogg`, `isomp4`
  (workspace `Cargo.toml`). `codecs.rs`: one `CodecRegistry` (symphonia's codecs + Opus),
  used by `FileDecoder`. `opus.rs`: a symphonia 0.5 `Decoder` over `opus-pure`, written
  from RFC 7845 (`OpusHead`, pre-skip dropped, output gain applied, mapping families 0
  and 1, Vorbis channel order mapped to symphonia's) with the multistream split written
  from RFC 6716 Appendix B. `FileDecoder` learns the channel count from the first packet
  when an MP4 track doesn't declare it (AAC and ALAC in `.m4a` needed this), and gains
  `open_stream` for non-seekable byte streams.
- **Network streams** (core `netstream.rs`): `StreamConnector` trait (core has no HTTP
  client), `IcyReader` (strips ICY blocks, reports `StreamTitle`, Latin-1 fallback),
  `NetStream` (decode thread into an rtrb ring; waits for `buffer_ms`, rebuffers after an
  underrun; reconnects with back-off 0.5 s → 8 s, five failures in a row, one retry before
  any audio; a stream with a length ends at its end; a reconnect at another rate or
  channel count is resampled and fitted to the first), `NetStreamStatus`.
- **Engine**: `Source::Net`, `Command::LoadStream`; snapshot gains `stream`, `load_seq`
  and `track_ends`. A stream refuses seek; Play after it ended asks to load it again.
- **Daemon**: `netstream.rs`: `HttpConnector` (reqwest on the daemon runtime,
  `Icy-MetaData: 1`, 10 s connect timeout, 15 s stall timeout, chunks to the reader thread
  over a bounded channel), `POST /api/v1/transport/load-url` (waits for the buffer before
  answering). `queue.rs`: `PlayQueue`, `/api/v1/queue` (GET/POST/DELETE, `/{id}`,
  `/move`, `/play`, `/next`, `/previous`) and a watcher that plays the next item when one
  the queue loaded ends (by `load_seq` and `track_ends`, so anything loaded by hand is left
  alone). `AppState.queue`; restored from the setup file without playing.
- **Persistence**: `DaemonConfig.queue` (`[queue]`, `[[queue.items]]`), additive, skipped
  when empty; no version bump (stays at L1's version 3). An old file without it loads with
  an empty queue (tested).
- **Events**: new `queue` topic; `transport` carries `stream`, keyed on its state,
  station, title, reconnects and error (not the moving buffer level).
- **Docs**: `guide/streams-and-queue.md` (new, in the sidebar), `processing/codecs.md`,
  API reference (load-url, play queue, playback status, events), `api/events.md`,
  OpenAPI, configuration page, CHANGELOG, PRD row.

## Tests

- `crates/core/tests/codec_tests.rs`: each format's fixture decodes at the right rate,
  length and tone frequencies; Opus pre-skip is dropped; 5.1 Opus comes out in symphonia's
  channel order. Fixtures are half-second generated tones (`tests/fixtures/README.md`).
- `opus.rs` unit tests: `OpusHead` parsing, multistream splitting for frame codes 0–3.
- `crates/core/tests/netstream_tests.rs` (in-memory connections): ICY parsing and
  stripping, a finite stream ending, a live stream reconnecting with titles, a reconnect at
  another rate, failing fast on no answer and on non-audio, waiting for the buffer.
- `crates/daemon/tests/netstream_queue_tests.rs` (a local test HTTP server): an
  Icecast-style stream plays with its station name and ICY title, reconnects after the
  server drops it and shows the next title; load-url refuses bad URLs, bad `buffer_ms`
  and a 404; **the queue plays a file, a URL and another file and advances at the end of
  each track**; queue editing and errors; the queue survives a restart and an old file
  loads without one.
- `queue.rs` unit tests: insert/move/remove keep the current item; config round trip.

Card's "Done when": tests stream from a local test HTTP server ✓; queue advances at end
of track ✓.

## Decisions and deviations

- **Opus decoder**: symphonia 0.5 has none, and `symphonia-opus` needs symphonia 0.6.
  `opus-decoder` (MIT/Apache) was tried first and dropped: its multistream splitter
  rejects real multistream packets and it panicked (shift overflow) on a 5.1 test file.
  `opus-pure` decodes both fixtures cleanly; its own multistream decoder assumes a fixed
  surround mapping, so the split and the mapping from the header are done here.
- **Upgrading to symphonia 0.6** was not done: it would rewrite `decode.rs` under B2.
- **HE-AAC (AAC+)** is not supported: symphonia's AAC decoder is AAC-LC only. Many
  stations offer AAC+; their MP3 streams play. fdk-aac stays out (licence).
- **SHOUTcast v1 servers** that answer `ICY 200 OK` instead of an HTTP status line are not
  supported (hyper rejects them); Icecast and SHOUTcast v2 answer HTTP.
- **Playlists** (`.m3u`, `.pls`) are not read; the guide says to use the address inside.
- **Clock drift**: a station sends at its own clock and the outputs play at theirs; no
  drift correction. Over hours the buffer slowly fills (the station then waits or drops
  the connection, which reconnects) or runs dry (a short rebuffer).
- **Pause**: a stream keeps its buffer while paused; when the buffer is full the reader
  stops reading, and the station may drop the connection after a while, which reconnects.
- **The queue does not repeat or shuffle**, and stays on a radio station until skipped.
  Removing the current item lets it play on without moving the queue on.
- **Transport mode** for a stream is `LiveStream`, as for a live input.
- No CLI commands were added (the card asks for the API); the CLI can follow with J5.

## Dependencies and licences

| Crate | Licence | Why |
|-------|---------|-----|
| symphonia mp3/aac/alac/vorbis/ogg/isomp4 crates 0.5.5 (+ `symphonia-utils-xiph`) | MPL-2.0 | Decoders and containers (symphonia was already used) |
| `opus-pure` 0.2.7 | BSD-3-Clause | Opus decoding, pure Rust |
| `encoding_rs` (via symphonia metadata, reqwest) | (Apache-2.0 OR MIT) AND BSD-3-Clause | Text encodings |
| `lazy_static` (via symphonia) | MIT OR Apache-2.0 | |
| `reqwest` 0.12 with `stream` (daemon; already used by the CLI and GUI), `bytes` | MIT OR Apache-2.0 | HTTP client; TLS through native-tls as in the CLI |

No fdk-aac, LAME, FFmpeg or other GPL/LGPL code. The fixtures were made with FFmpeg, but
only its output is committed.

## Needs a human

- Play a few real internet radio stations (MP3 and AAC-LC, Icecast and SHOUTcast v2) and
  check titles and reconnects over a long listen.
- Real-speaker playback of the new formats is the same path as WAV/FLAC; no separate test
  was made.
