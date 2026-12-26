# Report: C2 Google Cast stereo-zone sink

- **Plan**: [C2-google-cast-sink.plan.md](../plans/completed/C2-google-cast-sink.plan.md)
- **Branch**: `feat/C2-google-cast-sink`
- **Status**: built and tested in simulation / loopback only; no real Cast device has been used

## Against the card

- mDNS `_googlecast._tcp` discovery: done, devices and groups.
- CASTV2 (TLS + protobuf) launching the Default Media Receiver with the A5 stream URL: done.
- Volume: done (`SET_VOLUME`; a fixed volume is refused with the reason).
- Reconnect: done, with backoff; a lost connection, a player error and a stream that is not
  fetched are each covered by a test.
- Label and latency as C1: done. `buffer_ms` defaults to 3000 ms, an estimate and not a measurement.
- Done when: the mock CASTV2 tests pass, and `docs-site/src/guide/google-cast.md` says that a Cast
  device plays seconds behind.

## Decisions and deviations

- **A device someone else uses is left alone.** The card doesn't ask for it, but a daemon that
  reconnects by itself would otherwise fight a phone for the speaker. State `taken_over`,
  `POST /api/v1/cast/{id}/start`, `audio-ninja cast start`.
- **Certificates are not checked.** Cast devices sign their own and rotate them. The connection is
  encrypted; the device is not authenticated. It is sent its stream link and volume, nothing else.
- **A group's stream link is not bound to one address**, because which members fetch the stream is not
  documented. Links of single devices are bound to theirs.
- **WAV by default.** The Default Media Receiver plays both; WAV has no encoder blocks to wait for.
- **rustls with `ring`**, which rustls marks deprecated because it has no post-quantum key exchange.
  Cast devices don't use it. `aws-lc-rs` would build a large C library on every platform.
- **UI edits are additive**: `cast` next to `dlna` in the Room and Health views, no new view.

## Tests

- Core: 10 unit tests; `cast_tests.rs` (11) against the mock device over TLS.
- Daemon: `cast_routing_tests.rs` (1, end to end; the mock fetches the WAV over HTTP and the tone is
  on the left only); `persist.rs` (2).
- CLI: 2. UI: wiring name, zone taken over, Health reason.
- By hand on Linux: the daemon found and played to the server of the npm package `castv2` (an
  independent implementation on OpenSSL and protobuf.js), announced over real mDNS with python-zeroconf:
  launch, WAV, FLAC, volume, stop.

## Licences

- New dependency of the core crate: `rustls` (Apache-2.0 OR ISC OR MIT) with `ring` (Apache-2.0 AND
  ISC). New test-only dependency: `rcgen` (MIT OR Apache-2.0).

## Needs hardware or a human

- Real devices (Nest speaker, Chromecast, a TV, a group, a stereo pair): whether they play the endless
  WAV and FLAC streams, how long they buffer, how they handle silence, and who fetches a group's
  stream.
- If a device's player sends an `Origin` header when it fetches the stream, the daemon's Origin guard
  refuses it (`403`, and the device is told to load again every 10 s). Google's documentation asks for
  CORS only for adaptive streaming and tracks, so this is not expected.
- The devices on Windows and macOS, and with mDNS filtered by a router.
