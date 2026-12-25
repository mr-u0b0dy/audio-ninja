# Plan: D2 More codecs + network streams + play queue

## Summary
Internet radio and common file formats. Turn on symphonia's MP3, AAC-LC, Vorbis and
ALAC decoders (with the Ogg and MP4 containers), add Opus, play HTTP(S)/Icecast streams
through `POST /api/v1/transport/load-url` with ICY titles, a buffer and reconnects, and
keep a persisted play queue at `/api/v1/queue` that moves on at the end of a track.

## User Story
As someone listening on Audio Ninja, I want to play my MP3/AAC/Ogg/Opus files and my
favourite internet radio stations, and line up a few things to play one after another,
so that I don't have to start each one by hand.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: D2
- **Branch**: `feat/D2-codecs-streams-queue`

## Sources
- Opus in Ogg: RFC 7845 (`OpusHead`, pre-skip, output gain, mapping families 0 and 1);
  multistream self-delimiting framing: RFC 6716 Appendix B. Written from the RFCs.
- ICY (SHOUTcast/Icecast) metadata: the de-facto protocol: request header
  `Icy-MetaData: 1`, response header `icy-metaint: N`, then after every N audio bytes one
  length byte L and `16 × L` bytes of `StreamTitle='…';` padded with NULs. Response
  headers `icy-name`, `icy-genre`. No code copied.
- HTTP: reqwest (already used by the CLI and GUI).

## Design

### Formats (core)
- Workspace `symphonia` features: add `mp3`, `aac`, `alac`, `vorbis`, `ogg`, `isomp4`.
  AAC is symphonia's own pure-Rust AAC-LC decoder; fdk-aac is not used.
- `codecs.rs`: one `CodecRegistry` = symphonia's enabled codecs + Opus.
- `opus.rs`: symphonia `Decoder` over `opus-pure` (pure Rust, BSD-3-Clause), splitting
  multistream packets itself so the header's mapping is used; Vorbis channel order mapped
  to symphonia's.
- `FileDecoder` uses the registry and learns the channel count from the first packet when
  MP4 doesn't declare it.

### Network stream (core `netstream.rs`)
- `StreamConnector` trait: `connect(stop) -> Connection { reader, content_type,
  icy_metaint, icy_name, length }`. Core stays free of an HTTP client; the daemon
  implements it with reqwest; tests implement it in memory.
- `IcyReader`: strips metadata blocks, publishes `StreamTitle`.
- `NetStream`: a thread connects, probes (hint from the content type), decodes into an
  rtrb ring. Reconnects with back-off (0.5 s doubling to 8 s, gives up after 5 failures
  in a row) when the connection fails or a live stream (no length) ends; a stream with a
  length ends normally at EOF (so URLs work as queue items). After a reconnect at a
  different rate or channel count the audio is resampled and fitted to the first one.
- Engine side: `read_block` → Block / Wait / End. Starts once `buffer_ms` (default
  2000) is buffered; on an underrun it buffers again before going on. Can't seek.
- `NetStreamStatus` (url, state, station, title, codec, buffered_ms, reconnects,
  underruns, last_error) in the engine snapshot as `stream`.

### Daemon
- Engine: `Source::Net`, `Command::LoadStream`.
- `netstream.rs`: `HttpConnector` (reqwest, `Icy-MetaData: 1`, connect timeout, stall
  timeout), `POST /api/v1/transport/load-url {url, buffer_ms?}` (http/https only).
- `queue.rs`: `PlayQueue` (items: id, file path or URL, title; current index), routes
  `GET/POST/DELETE /api/v1/queue`, `DELETE /api/v1/queue/{id}`, `POST
  /api/v1/queue/move`, `/next`, `/previous`, `/play`. A runner task watches the engine:
  when a queue item finishes naturally it loads and plays the next one.
- Persisted in the setup file as `queue` (additive field; older files load with an empty
  queue, no version bump), test with an old-format file.
- Events: new `queue` topic; `transport` gains `stream` (title/state changes only).

### Docs
`guide/streams-and-queue.md` (new), API reference + OpenAPI, CHANGELOG, PRD row,
report.

## Tasks
1. Formats + fixtures + tests. ✓
2. ✓ `netstream.rs` core with in-memory connector tests (ICY parsing, reconnect, end of a
   finite stream, rebuffer).
3. ✓ Engine source + `load-url` + HTTP connector; daemon test against a local test HTTP
   server (Icecast-style headers and ICY metadata, a dropped connection).
4. ✓ Queue model, API, persistence, runner; test that it advances at end of track.
5. ✓ Events, docs, report.

## Done when (card)
- tests stream from a local test HTTP server;
- queue advances at end of track.
