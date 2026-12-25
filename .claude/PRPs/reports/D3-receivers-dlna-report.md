# Report: D3 Receiver framework + UPnP/DLNA renderer

- **Plan**: [D3-receivers-dlna.plan.md](../plans/completed/D3-receivers-dlna.plan.md)
- **Branch**: `feat/D3-receivers-dlna`
- **Status**: built and tested in simulation / loopback only; no real phone or app has been
  used

## What was built

- **Framework**. Core `receiver/`: `SenderInfo`, `TrackInfo`, `TakeoverPolicy`, the
  local-network and may-fetch address rules. Daemon `receivers/mod.rs`: the `Receiver` trait
  (`start`, `stop`, `running`) and `ReceiverHub` in `AppState`, which starts and stops
  receivers, keeps their settings and applies the policy. `ReceiverHub::load` takes a
  `NetStream` or a `LiveInput` and makes it the active source.
- **DLNA renderer**. Core `receiver/dlna/`: SSDP announcements and search answers on every
  IPv4 interface, device and service descriptions from one table, SOAP requests, answers and
  faults, LastChange events, DIDL-Lite titles, times, the volume curve. Daemon
  `receivers/dlna.rs`: its own HTTP server, AVTransport, RenderingControl and
  ConnectionManager, GENA subscriptions, and a task that follows the engine, so what is done
  on Audio Ninja shows in the app.
- **Stream reader** (D2's `NetStream`): `finite` (a track without a length ends at its end,
  and one that drops carries on where it was) and `start_ms` (skip to a time), which gives
  DLNA Seek. `HttpConnector::for_sender` checks literal addresses, resolved names and
  redirects.
- **API** `/api/v1/receivers`, `/api/v1/receivers/{id}`; event topic `receivers`; CLI
  `audio-ninja receivers list|enable|disable|policy`; `[receivers]` in the setup file.
- **Docs**: `guide/receivers.md` (new, in the sidebar), configuration, API reference, events,
  OpenAPI, `SECURITY.md`, CLI README, CHANGELOG.

## Against the card

- A `Receiver` abstraction that becomes the active source when a sender starts: done. Policy
  `last_wins` (default) or `keep_playing`: done.
- Enable/disable each receiver in config: done, also live through the API and CLI. All are
  **off by default**.
- UPnP MediaRenderer with SSDP, AVTransport and RenderingControl, pulling the URL with D2's
  reader: done.
- Done when "tests drive it with SOAP requests and see playback start": done, over real HTTP.

## How it fits A3

UPnP apps cannot send a token. Turning a receiver on is its own opt-in, like the Snapcast,
Sendspin and speaker ports; it opens one port (49210, plus UDP 1900) that serves only the
renderer. The API keeps its address and token rule. The renderer answers private and
link-local addresses only, and refuses `Origin` headers and host names in `Host`. A URL from
another device may not lead to loopback or link-local addresses. Event callbacks go only to
the subscriber's own address (CVE-2020-12695). While it is on, any device on the local network can play to it and
change the volume; the docs, the CLI and `SECURITY.md` say so.

**Not its own speaker**: C1's search skips UDNs registered by this process's receivers.

## Decisions and deviations

- **No setup-file version bump**: `[receivers]` is additive, with an old-format load test. It
  stays at version 3.
- **Seek fetches the track again** and decodes up to the place, because the stream reader
  cannot seek. Simple and works for every format; a jump far into a long track takes a moment.
- **The app's volume is the engine's volume** (`processing.volume_db`): 100 is 0 dB, 50 is
  −12 dB, 0 is silent. It is saved once it has settled. Mute is not saved and is undone when
  the receiver is turned off.
- **A track that cannot be fetched** stops playback and shows `ERROR_OCCURRED`; `Play` itself
  answers at once, because apps give up on slow answers.
- **`SetNextAVTransportURI` is not offered** (gapless); apps then send the next track when one
  ends. Raw `audio/L16` is not announced: it has no header for the stream reader.
- **IPv4 only**, like C1's search. Networks that use public addresses are refused.
- **Search answers go out at once** instead of spread over `MX` seconds; there is one device.
- If port 1900 cannot be shared, the renderer still runs, with a `warning` that apps cannot
  find it.

## For D4, D5 and D6

Implement `Receiver`, add it to `ReceiverHub::new`, and hand PCM to `ReceiverHub::load` as a
`LiveInput` (`audio_ninja::live::channel`). Settings go in `[receivers.<id>]`
(`ReceiverConfig`); `identity` is made once for you. `ReceiverHub::is_active` says whether
something else has taken over.

## Tests

- Core: receiver and DLNA unit tests (descriptions read by C1's own parser, every argument
  declared, SOAP, times, volume, SSDP found by C1's search); `netstream_tests.rs`: `finite`
  ends, carries on after a drop without losing or repeating audio, `start_ms`.
- Daemon `receivers_dlna_tests.rs` (7): found, described and played to with SOAP; pause, seek,
  volume, mute, stop; end of track; change of track; missing file; Stop during a fetch; both
  policies; events in order; refusals; off frees the port; settings, identity and restart;
  URLs into this computer refused, redirects included.
- `persist.rs`: a version 3 file from before receivers loads; `[receivers]` round-trips.
- By hand, not in CI: the daemon and `async_upnp_client` (the library Home Assistant uses for
  DLNA) in two Linux network namespaces: found by multicast, subscribed, played an MP3,
  seeked, changed the volume, paused and stopped.

## Dependencies and licences

| Crate | Licence | Why |
|-------|---------|-----|
| `if-addrs` 0.13 | MIT OR BSD-3-Clause | The interfaces to announce on. Already in the tree through `mdns-sd` |

## Needs a human

- Real apps (BubbleUPnP, Windows "Cast to device", others) on a real network, and Windows and
  macOS firewalls, which may ask about port 49210.
