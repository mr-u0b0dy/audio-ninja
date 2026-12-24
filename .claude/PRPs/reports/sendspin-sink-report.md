# Implementation Report: Sendspin sink (PRD phase 8)

## Summary
Audio Ninja is now a Sendspin server for players. Every connected Sendspin player is a
one-channel sink, `sendspin:<client id>`, routed like Snapcast clients and network
speakers. It is implemented from the specification text alone (Community Specification
License 1.0), pinned to commit `5240573c2c18e1ae237c17efba6c6552d1f98111`, core version 1,
and tested against a player written from the same text. **It has not been tried with a
real Sendspin player.**

## What was built
- `crates/core/src/sink/sendspin.rs`:
  - Both connection directions: the WebSocket endpoint `/sendspin`, and server-initiated
    connections to `_sendspin._tcp` players found over mDNS, with reconnect and backoff.
    Loopback and unspecified addresses are refused (also as v4-mapped), as are paths that
    are not RFC 3986 path-absolute.
  - Upgrade rules: 404 for another path; 403 for any `Origin` header; no `Origin` sent
    on outgoing connections; redirects never followed. At most 64 connections.
  - Cleartext `client/init` → `server/init`, or `server/error` with
    `unsupported_version` / `unsupported_suite` / `malformed` (checked in that order).
    Every other handshake failure closes silently.
  - Noise `KKpsk2`, both suites, server as initiator. The prologue is the two raw init
    messages. Sentinel PSK and `psk_id`, both checked against the spec constants.
    Message 2's payload must be exactly `{}`.
  - Transport: JSON (type 0), fragment reassembly (type 1, all sequencing rules, 1 MiB
    limit) and audio chunks (type 4) with saturating `send_ahead`.
  - `server/hello` → `client/hello` → `server/activate` (empty until approved) →
    `group/update`. `client/time` → `server/time`, in µs on the daemon clock;
    `server_transmitted` is stamped just before encryption. `client/state` is tracked.
    No binary data is sent before the player object arrives. `stream/start` /
    `stream/end` (on pause or flush) and `group/update` playing/stopped are sent.
    `client/goodbye` is honoured; after a goodbye that is not `shutdown` or `restart`,
    the server does not reconnect.
  - Approval: routing a speaker to the player (opening its sink) is the operator's
    approval. That activates `playback` + `player@v1` when the player has unpaired access
    enabled; dropping the last sink deactivates it. Without unpaired access the player is
    listed as "needs pairing".
  - PCM 16/24-bit LE, mono preferred, otherwise stereo with the channel duplicated, at
    the engine rate. The player's `client/state` format is honoured when it is one the
    server produces. Buffer accounting runs against `buffer_capacity`, with completion
    adjusted by `output_delay`.
  - `Identity` (Curve25519) stored in `sendspin-key` next to the setup file (mode 0600).
    It is temporary with `--no-config`.
  - `SendspinSink` uses the shared `PacedOutput`, 20 ms chunks and a 300 ms lead.
- `sink/mod.rs`:
  - `SinkKind::Sendspin`, listing, probe and open dispatch.
  - An id that is not 43 base64url characters is refused.
  - Open is refused when the server is off, with a `--sendspin-port` hint.
  - More than one channel is refused.
- Daemon flags `--sendspin-port`, `--sendspin-bind`. `--no-mdns` also turns off the
  player search.
- OpenAPI `kind` enum, `guide/sendspin.md` (sidebar), configuration flags, API reference.

## Engine bug fixed on the way
`Outputs::target_fill()` asked for `lead + block` frames on the master even when that
exceeded the master's capacity (0.5 s ring). With a 500 ms lead, `fill()` never stopped
and decoded the whole file in one burst. The target is now capped at the master's
capacity. Snapcast (250 ms) and RTP (150 ms) leads never triggered it. The Sendspin lead
is 300 ms.

## Deviations from plan
- Lead 500 → 300 ms, because of the fill bug above.
- Approval happens when a sink opens (on load or play), not when routes are saved,
  because the engine opens sinks lazily.

## Validation
| Check | Result |
|---|---|
| `cargo fmt --check` | pass |
| clippy, all features | clean |
| clippy, no default features | clean |
| CI test command | **455 passed, 0 failed** |
| bin tests (cli 7, speaker 3) | pass |
| docs build | pass (35 pages) |
| Sendspin unit tests (7) | pass |
| `sendspin_tests` (4), 3 runs | pass |
| `sendspin_routing_tests` (1), 3 runs | pass |
| Snapcast, RTP, routing and engine regressions | pass |
| Smoke test, real binary, loopback, `--no-mdns` | 404 for a wrong path, 403 with `Origin`, upgrade held for `client/init`; identity kept across restarts, key file 0600 |

## Tests written
| File | Tests | Covers |
|---|---|---|
| `sink/sendspin.rs` (unit) | 7 | Sentinel constants, init order, format choice, PCM and chunk layout, reassembly, address and path rules, identity |
| `core/tests/sendspin_tests.rs` | 4 | Approval by routing, time sync, PCM chunk timing and contents, stream end, deactivation, goodbye; `server/error`; upgrade path and `Origin`; no unpaired access; server-initiated connection with AES-GCM and stereo 24-bit |
| `daemon/tests/sendspin_routing_tests.rs` | 1 | API routing to a player; stream, contiguous chunks, send-ahead, pause → `stream/end` |

## Not done / known gaps
- Never run against a real Sendspin player or the reference implementation.
- No pairing. Players need unpaired access.
- No volume or mute commands, metadata, artwork, controller or visualizer roles.
- Chunk sends take about 4 ms each in debug builds (Noise in debug). Release builds are
  expected to be far faster; not measured.

## Addendum: FLAC (after phase 9)
- New `crates/core/src/flac.rs`, written from RFC 9639:
  - The 42-byte `fLaC` + STREAMINFO header.
  - Variable-block-size frames, with the sample number as the coded number.
  - Constant, fixed-predictor (order 0–4) or verbatim subframes; partitioned Rice
    residuals with 5-bit parameters.
  - CRC-8 and CRC-16 (checked against the "123456789" check values).
  - `crates/core/tests/flac_tests.rs` decodes the output with symphonia (CRCs checked).
    It is bit-exact for mono 16-bit, stereo 24-bit with uneven blocks (down to 17
    samples), silence and full-scale noise.
- Sendspin now produces FLAC as well as PCM:
  - It picks the player's preferred format, or else the **first listed** format it
    produces, as the spec's SHOULD says. It previously preferred mono, a deviation that
    is now fixed.
  - `stream/start` carries the base64 `codec_header`. Chunks under 16 samples are
    dropped, as FLAC requires.
  - A player listing nothing producible is not activated, per the spec's SHOULD NOT,
    and is listed with the reason.
- Tests: a FLAC stream decoded end to end (header + chunks via symphonia), and an
  Opus-only player that is not activated.

## Addendum: player timing needs
- `client/state` `min_buffer_ms`, `required_lead_time_ms` and `output_delay_ms` now set
  the sink's lead: `max(min_buffer, required_lead) + output_delay + 20 ms`, between
  300 and 450 ms. 450 ms is the most the engine's 0.5 s queue allows.
- A stream never starts on a chunk with less than `min_buffer_ms + output_delay_ms` of
  lead (a MUST in the spec); it starts on the next chunk that has enough.
- A player that needs more than 450 ms is listed with the reason. Test:
  `test_player_buffer_needs_set_the_lead`.
