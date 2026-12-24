# Plan: A5 HTTP audio stream server

## Summary
One daemon-side HTTP audio stream that pull-based renderers (DLNA/UPnP in C1, Google
Cast in C2, and any player such as VLC, ffplay or `curl`) consume. The engine's stereo
downmix of the whole layout goes to a **stereo-zone sink**; the sink encodes it as WAV,
raw LPCM (`audio/L16`) or FLAC and serves it at `/stream/<sink-id>.<ext>`.

## User Story
As someone with a speaker that can only pull a URL, I want Audio Ninja to offer the
system's sound as an HTTP stream, so that the speaker can play it as a stereo zone, with
its delay reported so the rest of the system can be lined up with it.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: A5, HTTP audio stream server
- **Branch**: `feat/A5-http-stream`

## Sources
- WAV: the RIFF/WAVE `fmt ` + `data` layout (Microsoft multimedia programming reference),
  sizes set to `0xFFFFFFFF` for a stream of unknown length, as players expect.
- L16: RFC 2586 / RFC 3551 (`audio/L16;rate=…;channels=…`, network byte order).
- FLAC: the public format description (xiph.org, RFC 9639): STREAMINFO, fixed-blocksize
  frames, FIXED predictor subframes, Rice residual coding, CRC-8 / CRC-16. Written here
  from the spec; no encoder library copied or linked.
- MP3: no permissively licensed encoder exists (LAME is LGPL), so MP3 is not offered.

## Design

### Core: `crates/core/src/sink/http_stream.rs` (new)
- `StreamHub` (installed once, like the AES67 stream): the streams by sink id, the
  daemon's HTTP port (for URLs given to renderers), and the clock.
  - `add_stream(name, buffer_ms)` makes a user stream with sink id `http:<name>`;
    `register(sink_id, buffer_ms)` lets C1/C2 make a stream for their own sink ids.
  - `share_token(sink_id)`: a stable token for URLs listed by the API.
  - `issue_token(sink_id, Some(renderer_ip))`: a token only that address may use, for
    renderers the daemon instructs; it lapses after 10 minutes unused. Reusable until
    then, because renderers send `HEAD` then `GET` and reconnect after a drop.
  - `stream_path(sink_id, format, token)` and `url_toward(renderer_ip, …)` (picks this
    machine's address on the route to the renderer).
  - `subscribe(file, token, peer)` checks the token and returns a `Subscription`.
- `Stream`: rate, buffering, a broadcast of PCM chunks to every client, a pump thread that
  releases audio at its time and keeps connected clients fed with silence while nothing
  plays (so renderers don't drop the connection; silence only fills real-time gaps, so it
  never adds delay), client counters (connects, drops).
- `HttpStreamSink` (`SpeakerSink`, `PacedOutput`): 2 channels, not discrete,
  `stereo_zone: true`. Audio due at `pts` is released to clients at `pts − lead`, where
  `lead = min(buffer, 200 ms)`; the rest of the client's buffering is reported as the
  sink's device latency, so `/api/v1/output` and the router see it. Flush (seek, stop)
  drops queued audio. A sample-rate change ends current client connections (headers carry
  the rate); clients reconnect.
- Encoders: `StreamFormat::{Wav, L16, Flac}`, each a small per-client encoder from
  interleaved `i16` to bytes. FLAC: 16-bit, fixed 1152-frame blocks, FIXED predictor of
  the best order 0–4 per subframe (VERBATIM when smaller), one Rice partition.
- Sink ids `http:<name>` added to `list_sinks`, `probe_sink`, `open_sink_with_channels`.

### Core: stereo-zone path (`sink/mod.rs`, `router.rs`)
- `SinkCapabilities.stereo_zone: bool` (new field; every existing sink says `false`).
- `router::ZoneDownmix`: folds every layout speaker into L/R with ITU-R BS.775-style
  gains by speaker id (fronts 1.0, centre and same-side surrounds/heights 0.707, LFE
  dropped, unknown ids to the centre). Allocation-free once sized. Positions replace the
  id rule when L1 lands.
- Routes to a zone sink stay refused (`NotDiscrete`), with a hint to use zones.

### Daemon
- Engine: `zones: Vec<String>`; zone sinks are opened after the routed sinks (or after
  the default sink in auto mode) and fed `ZoneDownmix` of the bed. `SetZones` command,
  `zones` in the snapshot.
- API (additive): `GET/PUT /api/v1/zones`; `GET/POST /api/v1/streams`,
  `DELETE /api/v1/streams/{name}`; `GET|HEAD /stream/{file}` (outside `/api/v1`; checks
  the stream token in `?t=`, no bearer token, so A3's auth must leave `/stream/` to it).
- CLI flag `--http-stream <name>` (repeatable). Config: `zones` and `http_streams`
  (serde defaults; a test loads the previous format).
- OpenAPI, API reference, a docs page `guide/http-stream.md`, CHANGELOG.

## Tasks (tests first)
1. FLAC/WAV/L16 encoders + tests (decode the output with symphonia; `ffprobe` when present).
2. Hub, tokens, subscriptions, pump + tests (silence fill, release timing, rate change).
3. Sink + `sink/mod.rs` wiring + tests (latency reported, flush, reconnect).
4. `ZoneDownmix` + router tests.
5. Engine zones + daemon routes + integration test: play a file to `null` with an
   `http:` zone, `GET /stream/http:test.wav` reads a valid stream; a dropped client can
   reconnect; wrong token is 403.
6. Config, CLI flag, docs, CHANGELOG, PRD status row.

## Validation
- `make dev` (fmt + clippy + tests).
- Hardware: none needed; tested in simulation / loopback only. Real renderers are C1/C2
  and G2.
