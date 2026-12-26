# Plan: C2 Google Cast stereo-zone sink

## Summary
Google Cast speakers, displays and speaker groups play the system's stereo downmix as stereo
zones, through the HTTP stream from A5. Each device is a sink `cast:<id>`: opening it launches
Google's Default Media Receiver on the device and has it load the device's own stream; closing it
stops the app.

## User Story
As someone with Nest or Chromecast speakers, I want them and their groups to show up in Audio
Ninja and play my room as a stereo zone, with their delay shown and tunable, so that I can hear it
in other rooms too.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: C2, Google Cast stereo-zone sink
- **Branch**: `feat/C2-google-cast-sink`
- **Depends on**: A5 (merged); follows C1's shape

## Sources
- Google's Cast documentation: media messages, Default Media Receiver (`CC1AD845`), supported media.
- The published `cast_channel.proto` (CASTV2 framing and `CastMessage`).
- No code from Chromium, Open Screen or other senders.

## Design
- `crates/core/src/sink/cast/`: `proto` (framing and the seven fields of `CastMessage`, by hand
  instead of a protobuf crate), `channel` (TLS with rustls, any certificate accepted because
  devices sign their own; requests, heartbeat), `session` (launch, load, media events, stop), `mod`
  (`CastServer`, announcements, controller, `CastSink`).
- Discovery: `_googlecast._tcp` over mDNS, followed on a thread; TXT `id`, `fn`, `md`, `ca`.
  Devices without sound are left out. Nothing is sent to a device until it is used.
- One controller thread per device in use holds the connection: it answers `PING`, retries with
  backoff (1 s to 30 s), loads the stream again when it is not fetched for 10 s, and sends `STOP` 3 s
  after the last sink closes.
- **Being taken over**: when another app runs on the device, or ours was stopped from a phone, the
  device is left alone (`taken_over`) until the user asks (`POST /cast/{id}/start`, or the zone off and
  on). A reconnect first checks that nothing else runs there.
- Groups are devices of their own on a port of one member. The address is followed when another
  member takes over. The stream link of a group is not bound to one address.
- Format: WAV unless the user picks FLAC. L16 is not playable by Cast devices.
- Latency: per-device `buffer_ms`, default 3000.
- Daemon, CLI, setup (`[[cast]]`), events: as C1. UI: the devices' delay and trouble in the Room and
  Health views.

## Tests
- Unit: framing against bytes written out by hand, bad messages, announcements, settings.
- `crates/core/tests/cast_tests.rs` against `tests/support/mock_cast.rs`, a CASTV2 device over TLS.
- `crates/daemon/tests/cast_routing_tests.rs`: end to end through the API.
- `persist.rs`: a setup from before Cast loads; `[[cast]]` round-trips.

## Done when (card)
- Tests against a mock CASTV2 endpoint pass.
- Known multi-second latency documented.
