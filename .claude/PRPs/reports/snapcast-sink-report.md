# Implementation Report: Snapcast-server sink (PRD phase 4)

## Summary
The daemon can act as a Snapcast server (`--snapcast-port 1704`). Every snapclient that
connects becomes a one-channel sink `snapcast:<client id>` that the router can wire a speaker
to, next to local cpal and null sinks. The server clock is the engine clock: each wire chunk
is stamped `pts − bufferMs`, so the client plays it at the moment the timeline has it due.
Audio is mono 16-bit PCM, sent 250 ms ahead. The server is announced over mDNS as
`_snapcast._tcp`. Implemented from the Snapcast protocol document only (no GPL code).

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Files | 12 | 13 (4 created, 9 updated) |
| Confidence | — | High for the protocol (a real client decodes it exactly); sync accuracy on hardware unmeasured |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Protocol codec | Done | `sink::snapcast::proto`: base header, settings, PCM codec header, wire chunk, time reply, Hello; 1 MiB payload cap |
| 2 | Server + registry | Done | One writer task per socket stamps `sent` at write time; 64-connection cap; 10 s Hello timeout; a client not reading time replies is dropped |
| 3 | `SnapcastSink` | Done | Pacing thread derives played frames, heard markers and underruns from the schedule; flush re-sends the codec header |
| 4 | Sink id dispatch | Done | `SinkKind::Snapcast`; ids work before the client connects (restored setups); > 1 channel refused |
| 5 | Engine lead | Done | `SpeakerSink::lead_ns()`; start lead and fill target cover it |
| 6 | Daemon flags + mDNS | Done | `--snapcast-port`, `--snapcast-bind` (0.0.0.0), `--no-mdns`; server installed before `restore()` |
| 7 | Docs | Done | `guide/snapcast.md` (+ nav), configuration flags, API reference, openapi `kind` enum |

## Deviations from Plan
- **Pause flushes when a network sink is open** (not in the plan; found in live testing).
  Pause used to stop consumption and keep queues. Snapcast clients keep playing what was
  already sent, and on resume the full local queue meant nothing was refilled before the
  start wait, so Snapcast blocks arrived late (63 underruns). Pause now seeks to the heard
  position when any sink has `lead_ns > 0`: every sink is flushed, clients restart their
  stream at once, and resume refills ahead of time. Local-only setups behave as before.
- **mDNS instance name** uses `$HOSTNAME`/`$COMPUTERNAME`/`/etc/hostname`, since daemons
  rarely inherit `$HOSTNAME`.
- `tracing` and `serde_json` became core dependencies, and tokio gained `io-util`.

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Format / lint | Pass | `cargo fmt --check`; clippy `--all-features` and `--no-default-features`, `-D warnings` |
| Unit + integration | Pass | 411 workspace tests (`--test-threads=1`); new: 11 protocol/server tests, 1 engine test, 2 unit tests |
| Regression guard | Pass | The engine test fails without the pause fix ("flushed on pause") and passes with it |
| Docs | Pass | `npm run docs:build`, 33 pages |
| Real client | Pass | Stock **snapclient 0.35.0** (Alpine, podman, `--player file`) — see below |
| Hardware sync | Not run | Needs speakers and a mic (`audio-ninja measure-sync`) |
| ESP32 client | Not run | No device here |

Real-client run (daemon `--output null --snapcast-port 17040`, stereo layout, FL → null,
FR → `snapcast:test-r`, an 8 s file with L = 1 kHz at 0.1 and R = 440 Hz at 0.5):
- The client accepted the settings and the codec header (`pcm 48000:16:1`) and synced time.
- Decoded output: 440 Hz, peak 0.5000, RMS −9.03 dBFS (expected −9.03), 7.97 s, no 10 ms
  window dropped out. The right channel reached the right speaker at the right level.
- After a seek to 2 s: exactly 6.00 s of tone, no dropouts.
- Pause / resume / seek: 0 underruns on both sinks; queues back at ~270 ms after each.
- Client restarted mid-play: it reconnected, the open sink resumed, and it played on to the end without gaps.
- mDNS: a query on the LAN answered `Audio Ninja on …` with port 17040 in the SRV record.

## Issues Encountered
- The pause/resume underruns above (fixed, with a regression test).
- mdns-sd 0.11 does not answer legacy unicast queries (from ports other than 5353). Avahi and
  snapclient use proper mDNS, so this doesn't affect discovery.

## Files Changed

| File | Action |
|---|---|
| `crates/core/src/sink/snapcast.rs` | CREATED (881 lines) |
| `crates/core/tests/snapcast_tests.rs` | CREATED (11 tests) |
| `crates/daemon/tests/snapcast_routing_tests.rs` | CREATED (1 end-to-end engine test) |
| `docs-site/src/guide/snapcast.md` | CREATED |
| `crates/core/src/sink/mod.rs` | UPDATED (kind, `lead_ns`, dispatch, unit test) |
| `crates/core/Cargo.toml` | UPDATED (serde_json, tracing, tokio io-util) |
| `crates/daemon/src/audio_engine/mod.rs` | UPDATED (start lead, `pause()`) |
| `crates/daemon/src/audio_engine/outputs.rs` | UPDATED (`lead_ns`, `target_fill`) |
| `crates/daemon/src/main.rs` | UPDATED (flags, `start_snapcast`, `host_name`) |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md`, `docs-site/src/guide/configuration.md`, `docs-site/src/.vuepress/config.ts` | UPDATED |

## Next Steps
- [ ] Measure sync with two real speakers (cpal + Pi snapclient) using `measure-sync`; target ≤ 5 ms p95
- [ ] Test an ESP32 Snapcast port
- [ ] FLAC wire codec (Wi-Fi bandwidth)
- [ ] Code review before committing
