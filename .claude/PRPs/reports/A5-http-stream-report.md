# Report: A5 HTTP audio stream server

- **Plan**: [A5-http-stream.plan.md](../plans/completed/A5-http-stream.plan.md)
- **Branch**: `feat/A5-http-stream`
- **Status**: built and tested in simulation / loopback only

## What was built

- `crates/core/src/sink/http_stream.rs`: `StreamHub` (installed process-wide), `Stream`
  (broadcast to any number of clients, a pump thread that releases audio at its time and
  fills real-time gaps with silence), `HttpStreamSink` (stereo-zone sink `http:<name>`),
  per-client encoders for WAV (sizes "unknown"), raw `audio/L16` (big-endian) and FLAC
  (reusing `crate::flac`), stream tokens (a stable share token, and renderer tokens bound
  to one address that lapse after 10 minutes unused), `stream_path` and `url_toward` for
  C1/C2.
- Stereo-zone path: `SinkCapabilities.stereo_zone` (every other sink `false`),
  `router::ZoneDownmix` + `stereo_zone_gains` (fronts 1.0, centre and same-side
  surrounds/heights 0.707, LFE dropped; by speaker id until L1 gives positions). Routes to a
  zone stay refused, with a hint to use zones.
- Engine: `zones` (opened after the routed sinks or the auto sink, fed the downmix), a
  `SetZones` command, `zones` in the snapshot. Zone-only setups work without a default
  sink; the auto-mode null fallback keeps the zones.
- Daemon (`crates/daemon/src/streams.rs`, routes registered in `main.rs`):
  `GET/POST /api/v1/streams`, `DELETE /api/v1/streams/{name}`, `GET/POST /api/v1/zones`,
  `GET|HEAD /stream/{file}`. `--http-stream <name>`. The server now passes peer addresses
  (`into_make_service_with_connect_info`). Config: `http_streams`, `zones` (serde defaults).
- Docs: `guide/http-stream.md` (new, in the sidebar), API reference, OpenAPI, configuration
  page, CHANGELOG.

## Latency

`buffer_ms` (default 1000) is the player's expected buffering. Audio is released
`min(buffer, 200 ms)` early (the sink's `lead_ns`); the remainder is reported as the sink's
`device_latency_ms` and as `latency_ms` in `/api/v1/streams`. 200 ms is the most the engine
can send ahead today (it keeps about half a second queued at the master). Delaying the other
outputs by `latency_ms` is left to the router work that consumes it (C1/C2 per-sink delay).

## Decisions and deviations

- **Renderer tokens are reusable until idle for 10 minutes**, not strictly one-time:
  renderers send `HEAD` then `GET`, and reconnect after a drop ("drop/reconnect is
  handled"). They are bound to the renderer's IP and can be revoked.
- **No MP3**: no permissively licensed encoder exists (LAME is LGPL).
- **A sample-rate change ends connections** (WAV/FLAC headers carry the rate); clients
  reconnect and get the new rate.
- **Engine and config were changed beyond the card's Touches list** (zones in
  `audio_engine/{mod,outputs,handle}.rs`, `persist.rs`, `lib.rs` restore, one new field in
  every sink's capabilities). Without them no audio could reach a stereo-zone sink, and the
  PRD makes A5 define the zone path C1/C2 consume. Config change is additive with an
  old-format load test.

## With A3 (auth)

Merged with A3 before landing: `/stream/` is left alone by A3's token check (`auth.rs`
already skips it) and checks its own stream token; `/api/v1/streams` and `/api/v1/zones`
need the API token like the rest of the API. The stream hub takes A3's resolved port, and the
server keeps peer addresses (both features need them). Covered by
`test_stream_routes_and_the_api_token`.

## Tests

- `crates/core/tests/http_stream_tests.rs` (13): WAV, FLAC and L16 streams decode (symphonia)
  and `ffprobe` reads them; idle silence at real-time pace; release by the lead and latency
  reported; flush drops queued audio; reconnect counting; rate change ends connections;
  removed stream ends connections; tokens; registered (C1/C2) streams; `url_toward`; sink
  registry.
- `crates/core/tests/router_tests.rs`: zone gains by id; 7.1.4 downmix keeps every speaker
  but LFE.
- `crates/daemon/tests/http_stream_routing_tests.rs` (3): end to end over a real HTTP
  connection (make stream, zone it, play a file, WAV and FLAC decode with the tone on the
  left, `ffprobe` on the live URL, HEAD, 403/404, reconnect, delete removes the zone);
  saved streams and zones restore; with remote access on, the stream API answers 401 without
  the API token while a device on the network fetches `/stream/` with only its stream token.
- `crates/daemon/src/persist.rs`: a config from before this change loads; streams and zones
  round-trip alongside routes.

## Local checks

- `cargo fmt --all -- --check`, `cargo clippy --workspace --exclude audio-ninja-gui
  --all-targets --all-features -- -D warnings`, `cargo test --workspace --exclude
  audio-ninja-gui --all-features`: pass.
- `make dev` stops at the GUI crate on any checkout: `tauri::generate_context!` needs
  `crates/gui/icons/*.png`, which are git-ignored. CI excludes the GUI, as above.

## Licences

- No new third-party crates. `futures-util` (MIT OR Apache-2.0) moved from the daemon's
  dev-dependencies to its dependencies; it was already in the tree via core. `symphonia`
  (MPL-2.0, unmodified, already a core dependency) added to the daemon's dev-dependencies.

## Needs hardware or a human

- Real players and renderers (VLC, Sonos/DLNA, Cast) are untested; C1/C2 and G2 cover them.
- The 200 ms lead limit means streams with longer buffering play behind by `latency_ms`.
