# Report: C1 DLNA/UPnP stereo-zone sink

- **Plan**: [C1-dlna-sink.plan.md](../plans/completed/C1-dlna-sink.plan.md)
- **Branch**: `feat/C1-dlna-sink`
- **Status**: built and tested in simulation / loopback only (a mock renderer on the same
  machine); no real DLNA or Sonos device has been used

## What was built

- `crates/core/src/sink/dlna/`: SSDP search for MediaRenderers, device description parsing
  (embedded renderer devices as on Sonos, `URLBase`, relative control URLs), a small XML
  reader, a blocking HTTP/SOAP client with UPnP fault decoding, and `DlnaServer` with the
  `dlna:<udn>` stereo-zone sink (`SinkKind::Dlna`, `capabilities.stereo_zone: true`).
- In a zone, a controller thread points the renderer at its own A5 stream (token bound to its
  address, DIDL-Lite metadata) with `SetAVTransportURI` and `Play`; if the first URI is
  refused it sends `Stop` and retries once; it retries failures with backoff, restarts a
  renderer that has not fetched the stream for 10 s, and sends `Stop` 3 s after the zone
  closes. Volume through RenderingControl.
- Daemon: `GET /api/v1/dlna`, `POST /api/v1/dlna/search`, `GET|POST /api/v1/dlna/{udn}`
  (buffering and format), `GET|POST /api/v1/dlna/{udn}/volume`; `--no-dlna-search`;
  `[[dlna]]` in the setup (renderers used in zones or given settings, restored before zones
  so saved zones work before discovery); `warnings` in the zones answer; renderers in A4's
  `speakers.discovered`.
- CLI: `audio-ninja dlna list|search|add|remove|delay|format|volume`; `sinks list` shows
  `(Stereo zone)` after the kind. GUI (`crates/gui/public/app.js`): "Stereo zone" in sink
  labels and the kind field.
- Docs: `guide/dlna.md` (new, in the sidebar), API reference, OpenAPI, configuration page,
  HTTP stream page, CHANGELOG.

## Against the card

- SSDP discovery of MediaRenderers: done (search every 60 s and on request; passive NOTIFY
  listening is not done, because port 1900 is often taken by the OS's own SSDP service).
- AVTransport `SetAVTransportURI`/`Play`/`Stop` and RenderingControl volume: done.
- Points at the A5 stream: done; format from `GetProtocolInfo` (FLAC, WAV, L16) or the user.
- `stereo_zone: true`: done.
- Renderer buffering estimated and exposed as a per-sink delay the user can tune: `buffer_ms`
  per renderer, default 2000 ms (an estimate, not measured); 200 ms is sent early and the rest
  is `latency_ms` and the sink's `device_latency_ms`.
- In `/api/v1/sinks` and discovery: done (`/api/v1/dlna`, and A4 events).
- Done when: mock renderer tests with SOAP fixtures pass; GUI and CLI label "Stereo zone".

## Decisions and deviations

- **Stop on zone removal, not on transport stop.** The engine keeps outputs open while
  stopped, so a renderer in a zone keeps playing A5's silence; it is stopped when its zone
  closes. Engine reconfigures within 3 s do not stop it.
- **Changing the buffering reopens the zone** by taking it out of the zones and back in one
  request (`set_zones` with the same list does not reopen sinks). The renderer is not stopped
  in between.
- **Reachability with A3**: renderers on loopback always work; others need the API to listen
  beyond loopback. The check is made before contacting the renderer, and the reason is the
  renderer's `last_error` and a zones warning.
- **Descriptions only from the host that answered** the search, so an SSDP reply cannot make
  the daemon fetch from another host.
- **Edits outside the new files are additive**: a `Dlna` sink kind and dispatch in
  `sink/mod.rs`; `Deserialize` on A5's `StreamFormat`; `warnings` in `ZonesBody` and DLNA
  bookkeeping in `streams::set_zones`; DLNA restore in `lib.rs`; routes and the flag in
  `main.rs`; renderers added to A4's discovered list; the `[[dlna]]` setup section with an
  old-format load test.

## Tests

- Core unit tests: XML (prefixes, entities, CDATA, rejects bad documents, inline DTDs and deep
  nesting), URLs and joins, HTTP replies (length, chunked, bad), SOAP envelope escaping,
  SSDP replies (Sonos, other devices, byebye, bad UDN), protocol info, format choice, DIDL,
  latency.
- `crates/core/tests/dlna_tests.rs` (8), against the mock renderer and SOAP fixtures.
- `crates/daemon/tests/dlna_routing_tests.rs` (1, end to end): the mock renderer fetches its
  FLAC stream over HTTP; it decodes at 48 kHz with the left tone and a quiet right.
- `crates/daemon/src/persist.rs` (2): setup from before DLNA loads; `[[dlna]]` round-trips.
- `crates/cli` (3): renderer lookup by id, UDN and name; state labels; the "Stereo zone" label.

## Local checks

- `cargo fmt --all -- --check`, `cargo clippy --workspace --exclude audio-ninja-gui
  --all-targets --all-features -- -D warnings`, `cargo test --workspace --exclude
  audio-ninja-gui --all-features`: pass on Linux.

## Licences

- No new dependencies.

## Needs hardware or a human

- Real renderers (Sonos, other DLNA speakers and receivers): whether they accept the HTTP
  stream in each format, how long they buffer (the 2000 ms default is a guess), how they
  handle the endless stream and silence, and grouped Sonos players.
- Multicast SSDP on real networks (the tests search on loopback by unicast).
