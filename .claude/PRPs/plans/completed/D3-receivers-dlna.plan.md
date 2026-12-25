# Plan: D3 Receiver framework + UPnP/DLNA renderer

## Summary
Let phones and apps send audio to Audio Ninja. A small receiver framework (turn each
receiver on or off, one active sender, a takeover policy) and its first receiver: a
UPnP/DLNA MediaRenderer that music apps find on the network and drive with
`SetAVTransportURI`, `Play`, `Pause`, `Stop`, `Seek` and volume. It plays the URL through
D2's stream reader. D4 (AirPlay), D5 (Spotify Connect) and D6 (Snapcast/Sendspin) build on
the same framework.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase D3
- **Branch**: `feat/D3-receivers-dlna`

## Sources
Public specifications only: UPnP Device Architecture 1.1 (SSDP, description, SOAP control,
GENA eventing), MediaRenderer:1, AVTransport:1, RenderingControl:1, ConnectionManager:1.
No code copied.

## Security: how this fits A3
UPnP control points cannot send a token, and A3 keeps the API on this computer unless remote
access is turned on. So:

- **Receivers are off by default.** Turning one on (`POST /api/v1/receivers/dlna`, the CLI,
  or `[receivers.dlna] enabled = true`) is its own opt-in, as for the Snapcast, Sendspin and
  speaker ports.
- **Own port** (default 49210, on all IPv4 addresses) that serves only the renderer's
  description, control and event URLs. It never serves the API, and the API's bind address
  and token rule do not change.
- **Local network only**: requests from public addresses get 403; so do requests with an
  `Origin` header or a `Host` that is a name (web pages, DNS rebinding).
- **No reaching into this computer**: a URL sent by another device may not lead to loopback,
  link-local, unspecified or multicast addresses, checked for literal addresses, resolved
  names and every redirect. A sender on this computer may use loopback.
- **Event callbacks** go only to the address that subscribed (CallStranger, CVE-2020-12695).
- Bodies, subscriptions and queued events are bounded.
- What a sender can do: play a URL, pause, stop, seek, set the volume (never above 0 dB).

## Framework
- `crates/core/src/receiver/`: `SenderInfo`, `TrackInfo`, `TakeoverPolicy`
  (`last_wins` default, `keep_playing`), `is_local_network`.
- `crates/daemon/src/receivers/mod.rs`: the `Receiver` trait (id, start, stop, status) and
  `ReceiverHub` in `AppState`: settings, start/stop, and
  `claim` / `load` for the active source. `load` takes a `NetStream` or a `LiveInput` (what
  D4 to D6 need), checks the policy, loads it into the engine and remembers the engine's
  `load_seq`, so a receiver knows when something else was loaded.
- API: `GET|POST /api/v1/receivers` (policy), `GET|POST /api/v1/receivers/{id}` (`enabled`,
  `name`, `port`). Event topic `receivers`. CLI `audio-ninja receivers`.
- Setup file: `[receivers]`, additive with defaults and an old-format test; no version bump.
  The renderer's UDN is made once and kept there.

## DLNA renderer
- Core `receiver/dlna/`: SSDP responder and announcer (`ssdp:alive`, answers to `M-SEARCH`,
  `ssdp:byebye`) on every IPv4 interface; device description and service descriptions made
  from one table of actions; SOAP requests, answers and faults; DIDL-Lite titles; times;
  the volume curve. XML and the HTTP client are C1's.
- Daemon `receivers/dlna.rs`: the HTTP routes, transport state, GENA subscriptions, and a
  task that follows the engine (end of track, another source, local pause or volume).
- `NetStream` gains two options: `finite` (a track ends when its body ends, even without a
  length, and a dropped connection carries on where it was) and `start_ms` (skip to a time,
  which gives DLNA Seek).
- **Not its own speaker**: C1's search ignores UDNs that belong to this process's receivers.

## Tests first
- Core: descriptions parse and list every handled action; SOAP parsing and faults; times;
  volume curve; SSDP answers over loopback found by C1's search; netstream `finite` and
  `start_ms`; local-network rule.
- Daemon (`tests/receivers_dlna_tests.rs`): over real HTTP, SOAP requests start playback of a
  tone from a test server; pause, seek, stop, end of track; events reach a subscriber;
  callback to another host refused; loopback URL from another device refused; both policies;
  local load takes over; enable/disable and what is saved; old setup loads.

## Not in scope
Gapless `SetNextAVTransportURI`, pictures and video, playlists as URIs, GUI (J5).
