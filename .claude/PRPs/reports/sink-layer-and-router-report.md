# Implementation Report: Sink Layer + Channel Router (PRD Phase 2)

## Summary
Audio now leaves the engine through **sinks**, named by stable ids:
- `null` and `null:<n>`, for headless use and tests
- `cpal:<device name>`, for local devices

A **router** wires each layout speaker to a channel on a sink, with its own trim (−60…+12 dB) and delay (0…500 ms). The engine can drive several sinks at once; the first one is the master and paces playback.

A **test tone** (1 kHz, −20 dBFS) plays on one speaker through its route, to check the wiring.

New endpoints:
- `GET /sinks`
- `POST /sinks/default`
- `GET /routing` and `POST /routing`
- `POST /routing/test-tone`

Behaviour changes to existing endpoints:
- `POST /layout` now prunes stale routes.
- `POST /output/select` now switches the engine's default sink.
- `/stats/audio-levels` reports real per-speaker levels.

Routing has two modes:
- **Auto:** no routes, so the rendered channels go to the default sink by index. This is the Phase 1 behaviour.
- **Manual:** the routes decide which sink channel each speaker plays on.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Confidence | — | Engine and router tests passed first time; real-device testing found four issues (see Issues) |
| Files Changed | ~14 | 17 (11 created, 6 updated, 1 deleted) |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | `core::sink` | Complete | Plus integer sample formats and opening devices wider than their default (see Deviations) |
| 2 | `core::router` | Complete | Plus `reset()` for seeks |
| 3 | Engine restructure | Complete | Split into `mod.rs` (thread), `handle.rs` (API types), `outputs.rs` (sinks), `tests.rs` |
| 4 | API | Complete | |
| 5 | Tests, docs | Complete | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static Analysis | Pass | fmt; clippy `-D warnings` with `--all-features` and `--no-default-features` |
| Unit Tests | Pass | 351 workspace tests, 0 failed (+26 since Phase 1); timing-sensitive daemon suites passed on repeated runs |
| Build | Pass | With and without `audio-backends`; examples build |
| Integration | Pass | 6 HTTP routing tests; live daemon checked against the real devices on this machine (silently) |
| Edge Cases | Pass | Covered by tests; rollback after a failed device open is reasoned, not tested (see Issues) |

Checked against the real devices on this machine, with nothing played:
- `GET /sinks` lists `cpal:default`, `cpal:pipewire`, the ALSA `default/sysdefault` PCMs and 3 HDMI outputs, with their true channel limits (2 to 32).
- `--output auto` opens `cpal:default`.
- Routing a 5.1 layout to `cpal:hdmi:CARD=PCH,DEV=0` opens it with **6 channels**, 0 device errors.
- Switching the routing across five devices kept the paused position (60000).

## Files Changed

| File | Action | Lines |
|---|---|---|
| `crates/core/src/sink/mod.rs` | CREATED | +320 |
| `crates/core/src/sink/null.rs` | CREATED | +94 |
| `crates/core/src/sink/cpal_sink.rs` | CREATED | +225 |
| `crates/core/src/router.rs` | CREATED | +254 |
| `crates/core/tests/router_tests.rs` | CREATED | +184 |
| `crates/core/tests/sink_tests.rs` | CREATED | +89 |
| `crates/core/src/lib.rs`, `crates/core/Cargo.toml` | UPDATED | modules; `rtrb`; dev-dep `serde_json` |
| `crates/daemon/src/audio_engine/mod.rs` | REWRITTEN | 839 (engine thread) |
| `crates/daemon/src/audio_engine/handle.rs` | CREATED | +250 |
| `crates/daemon/src/audio_engine/outputs.rs` | CREATED | +127 |
| `crates/daemon/src/audio_engine/tests.rs` | CREATED | +351 |
| `crates/daemon/src/audio_engine/output.rs` | DELETED | moved into `core::sink` |
| `crates/daemon/src/api.rs`, `main.rs` | UPDATED | 5 handlers, routes, layout/select wiring |
| `crates/daemon/Cargo.toml` | UPDATED | direct `cpal` dependency removed |
| `crates/daemon/tests/routing_tests.rs` | CREATED | +340 |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATED | Routing tag, 4 paths, 4 schemas; Sinks & Routing section |

## Deviations from Plan
1. **Devices open wide enough for their routes.** WHAT: a device opens with at least the highest routed channel + 1. It picks the narrowest supported channel count, and validation checks against `capabilities.max_channels`. WHY: HDMI and many interfaces default to 2 channels, so a 5.1 route to HDMI would otherwise be impossible. HDMI to an AV receiver is the most common way a PC drives 5.1.
2. **Integer sample formats.** WHAT: the cpal sink picks `f32`, then `i32`, then `i16`, whichever the device supports, and converts in the callback using preallocated scratch. WHY: raw ALSA `hw`/`hdmi` devices refuse `f32`, which made them unusable.
3. **Sinks open lazily**, on load or test tone, not when routing is set. WHY: a device is only held when it is needed; routing is validated with `probe_sink` without opening anything.
4. **`TestTone` errors map to 400/404/409** instead of the plan's 404/409. 400 means auto routing has no channel for that speaker; the message suggests adding a route.
5. **Engine split into four files**, not planned. WHY: one 1,500-line file.
6. **`--output null` no longer locks out devices.** It only picks the initial default sink; explicit `/sinks/default`, `/routing` and `/output/select` calls can still use devices.

## Issues Encountered
1. **The default device was missing (regression).** On ALSA, cpal's default device (`default`, i.e. PipeWire) is not part of the device enumeration, so `--output auto` fell back to null. Fixed: the host's default device is always included, and `default_id()` no longer enumerates every device. Listing sinks takes about 180 ms.
2. **Raw HDMI refused `f32`** (`snd_pcm_hw_params_set_format … Invalid argument`). Fixed by deviation 2.
3. **Replies raced the snapshot.** The engine replied before publishing, so `POST /routing` could return the old routing. Fixed: publish, then reply.
4. **A failed sink change could leave the engine silent with stale status.** Fixed in three parts:
   - the rollback now reopens sinks whenever a file or tone needs them
   - `snap.sinks` is cleared when no sinks are open
   - the position is captured once, before the change
   I couldn't make any device fail to open on this machine and null sinks can't simulate it, so this path is reviewed but untested.

## Tests Written

| Test File | Tests | Coverage |
|---|---|---|
| `crates/core/tests/router_tests.rs` | 7 | channel mapping, trim, delay across blocks (exact 480-sample shift), summing, unrouted silence, multi-sink, every validation error, JSON defaults |
| `crates/core/tests/sink_tests.rs` | 8 | null pacing, underruns, halted, flush, channel counts, unknown ids, list, probe matches open |
| `crates/core/src/sink/mod.rs` (unit) | 2 | id parsing, accepted-frame accounting |
| `crates/daemon/src/audio_engine/tests.rs` | 13 (+7) | manual routing levels, routing change mid-play keeps position, invalid routes, layout pruning, tone on one speaker, tone refused while playing + position restore, default sink switch |
| `crates/daemon/tests/routing_tests.rs` | 6 | `/sinks`, `/sinks/default`, routing validation, 5.1 → `null:8` in reversed order with SL −6 dB, test tone on SL only, layout change drops routes |

## Next Steps
- [ ] Manual check by ear: route a 5.1 layout to a multichannel device, test-tone each speaker, play a 5.1 file
- [ ] Code review via `/code-review`
- [ ] Commit / open a PR (nothing is committed yet)
- [ ] Phase 3 (clock & sync) fixes drift between sinks on different clocks
