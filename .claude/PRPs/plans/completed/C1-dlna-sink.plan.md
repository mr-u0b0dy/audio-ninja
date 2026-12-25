# Plan: C1 DLNA/UPnP stereo-zone sink

## Summary
UPnP AV MediaRenderers (Sonos included) play the system's stereo downmix as stereo zones,
through the HTTP stream from A5. Each renderer is a sink `dlna:<udn>`: opening it registers
an HTTP stream for it, points the renderer at that stream and starts it; closing it stops
the renderer.

## User Story
As someone with Sonos or other DLNA speakers, I want them to show up in Audio Ninja and play
my room as a stereo zone, with their buffering delay shown and tunable, so that I can use
them next to my other speakers.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: C1, DLNA/UPnP stereo-zone sink
- **Branch**: `feat/C1-dlna-sink`
- **Depends on**: A5 (merged)

## Sources
- UPnP Device Architecture 1.1: SSDP `M-SEARCH`, device descriptions, SOAP control.
- UPnP AV: AVTransport:1 (`SetAVTransportURI`, `Play`, `Stop`), RenderingControl:1
  (`GetVolume`, `SetVolume`), ConnectionManager:1 (`GetProtocolInfo`).
- DLNA DIDL-Lite metadata (`res@protocolInfo`).
- No third-party UPnP or XML crate: the XML reader, HTTP client and SSDP code are written
  here from the descriptions above.

## Design
- `crates/core/src/sink/dlna/`: `xml` (elements, attributes, text; prefixes dropped; no
  DTDs), `http` (blocking HTTP/1.1 with timeouts, chunked replies, SOAP envelope and UPnP
  faults), `ssdp` (search request, reply parsing, search with a wait), `mod` (`DlnaServer`,
  description parsing, format choice, DIDL, controller, `DlnaSink`).
- Discovery: a thread searches every 60 s and on request. Descriptions are fetched only from
  the host that answered. Renderers not seen for three searches are marked offline.
- The sink wraps A5's `HttpStreamSink` under its own id and kind `Dlna`, so the engine's
  zone path needs no change. Network calls never run on the engine thread: one controller
  thread per renderer in use calls `SetAVTransportURI` (with DIDL-Lite and a renderer token
  bound to its address) and `Play`, retries with backoff (1 s to 30 s), restarts the
  renderer when it has not fetched the stream for 10 s, and sends `Stop` 3 s after the last
  sink closes (so engine reconfigures don't interrupt it).
- Format: the user's choice, else the best of what `GetProtocolInfo` lists (FLAC, WAV, L16),
  else WAV.
- Latency: per-renderer `buffer_ms` (default 2000) is A5's player buffering: 200 ms sent
  early, the rest reported as the sink's latency. Tunable through the API and CLI.
- Reachability (A3): when the API listens on loopback only, renderers elsewhere cannot fetch
  the stream; the controller reports that as the renderer's error, and `GET /dlna` and the
  zones answer warn, with the `--bind 0.0.0.0` hint.
- Daemon: `install` (before restore), `--no-dlna-search`, `/api/v1/dlna` routes, saved
  `[[dlna]]` renderers (restored before zones), zones remember the renderers they use,
  renderers in A4's `speakers.discovered`.
- CLI: `audio-ninja dlna list|search|add|remove|delay|format|volume`; `sinks list` labels
  stereo zones. GUI (`public/`): "Stereo zone" in sink labels.

## Tests
- Unit: XML, URLs, HTTP replies (chunked), SOAP envelope, SSDP replies, protocol info,
  format choice, DIDL, UDNs, latency.
- `crates/core/tests/dlna_tests.rs` against `tests/support/mock_renderer.rs` (SOAP fixtures in
  `tests/fixtures/dlna/`): Sonos and plain descriptions, discover/play/stop, reopen without
  `Stop`, volume, refused URI retried after `Stop`, restart when not fetching, settings and
  remembered renderers, unreachable renderer.
- `crates/daemon/tests/dlna_routing_tests.rs`: end to end through the API; the mock renderer
  fetches its FLAC stream over HTTP and the tone decodes on the left; volume; delay and
  format changes; saved setup; `Stop` when the zone is removed.
- `persist.rs`: a setup from before DLNA loads; `[[dlna]]` round-trips.

## Done when (card)
- Tests against a mock renderer (SOAP fixtures) pass.
- GUI/CLI label "Stereo zone".
