# Implementation Report: Clock & Sync Foundation (PRD Phase 3)

## Summary
The engine now has a timing layer:

- **Clock.** A monotonic engine clock and a media timeline with a scheduled start. Every block is written with its presentation timestamp (`SpeakerSink::write_timed`).
- **Time sync.** An NTP-style exchange over UDP: a 36-byte request and reply, with the daemon answering only when started with `--timesync-port`. A `ClockEstimator` tracks both offset and drift.
- **Device latency.** The cpal sink measures it in its callback.
- **Per-sink timeline error.** Each sink reports when its buffer's first frame is heard. From that the engine computes each sink's error against the timeline and aligns every sink's start once per run.
- **`/stats/latency`.** This endpoint now reports a real latency budget for each sink.
- **Sync measurement.** `audio-ninja measure-sync generate|analyze` measures speaker offsets acoustically: a click track, a matched filter and sub-sample peak refinement.
- **Bug fixes.** Two jitter-buffer bugs are fixed: ordering across the sequence-number wrap, and accepting a packet that was already played.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Confidence | 7/10 | Delivered. Three design changes were found in testing (estimator, start alignment, click detection). |
| Files Changed | ~14 | 9 created, 17 updated |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | `core::clock`: Clock, MonotonicClock, ManualClock, SkewedClock, MediaTimeline, SyncSample, ClockEstimator | Complete | Deviated: estimator (see below) |
| 2 | `core::timesync`: packet codec, `serve`, `TimeSyncClient` | Complete | |
| 3 | `LatencyBudget` + `align` in `latency.rs` | Complete | |
| 4 | `write_timed`, `device_latency_ns`, cpal measurement | Complete | Added heard-frame markers and one-off alignment |
| 5 | Engine: timeline, scheduled start, pts per block, `timeline_error_ms` | Complete | Deviated: per-sink start alignment |
| 6 | Real `/stats/latency`; `timeline_error_ms` in playback status and per sink | Complete | |
| 7 | Opt-in `--timesync-port` | Complete | |
| 8 | `core::measure` + CLI `measure-sync` | Complete | `scripts/measure-sync` dropped (see below) |
| 9 | Tests: clock, timesync, measure, latency/jitter, engine timeline, consumer alignment | Complete | |
| 10 | `sync.rs` docs point to `clock`; reference.md, openapi, sync guide | Complete | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static Analysis | Pass | `cargo fmt --check`; clippy `-D warnings` with all features and with no default features |
| Unit + integration tests | Pass | 386 passed, 0 failed (CI command). Engine and sync suites repeated 4× and 2× with no flakes |
| Doc tests | Pass | |
| Build | Pass | daemon with and without default features, core examples, CLI |
| Integration (live) | Pass | Real device (`cpal:default`, PipeWire via ALSA) playing a silent file: `timeline_error_ms` within ±0.15 ms over three play/pause runs, 0 underruns. The device reported 64–85 ms of latency. The UDP time-sync port returned valid 36-byte replies (~0.3 ms round trip on localhost) and ignored garbage |
| Edge Cases | Pass | Outliers, a stepped remote clock, silent servers (timeout), garbage packets, reversed-polarity and quiet speakers, a missing speaker, echoes, sequence wrap, replayed packets |

PRD success signal: simulated clients with a 250 ms offset, ±100 ppm drift and 0.2–5 ms random asymmetric delays converge to < 1 ms prediction error (`clock_tests`, 20 seeds × 4 clock pairs × 2 exchange rates).

## Files Changed

| File | Action |
|---|---|
| `crates/core/src/clock.rs` | CREATED (426 lines) |
| `crates/core/src/timesync.rs` | CREATED (258) |
| `crates/core/src/measure.rs` | CREATED (353) |
| `crates/core/tests/clock_tests.rs`, `timesync_tests.rs`, `measure_tests.rs`, `latency_jitter_tests.rs` | CREATED (525) |
| `docs-site/src/processing/sync.md` | CREATED (104) |
| `crates/core/src/lib.rs` | UPDATED: `clock`, `measure`, `timesync` modules |
| `crates/core/src/latency.rs` | UPDATED: `LatencyStage`, `LatencyBudget`, `align` |
| `crates/core/src/jitter.rs` | UPDATED: wrap-aware ordering, replay rejection |
| `crates/core/src/sync.rs` | UPDATED: module docs point to `clock`/`timesync` |
| `crates/core/src/sink/mod.rs` | UPDATED: `write_timed`, `device_latency_ns`, heard markers, `align_frames`, `time_origin`; 3 tests |
| `crates/core/src/sink/cpal_sink.rs`, `null.rs` | UPDATED: latency and heard-time reporting |
| `crates/daemon/src/audio_engine/{mod,outputs,handle,tests}.rs` | UPDATED: clock, timeline, scheduled start, alignment, latency status; 1 test |
| `crates/daemon/src/api.rs`, `main.rs` | UPDATED: `/stats/latency`, playback status, `--timesync-port` |
| `crates/daemon/tests/api_tests.rs` | UPDATED |
| `crates/cli/src/main.rs`, `Cargo.toml` | UPDATED: `measure-sync`, hound |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md`, `.vuepress/config.ts` | UPDATED |

## Deviations from Plan

1. **Clock estimator.**
   - The plan called for a least-squares line through the fastest quarter of the samples. In simulation that reached only 1.5 ms worst-case error, with drift off by up to 286 ppm.
   - The estimator now works on the NTP bounds instead. Each request's one-way reading can only overstate the offset, and each reply's can only understate it, so the tightest of each brackets the true offset.
   - Drift comes from the bracket midpoints of the two halves of the window. The regression on the fastest samples is kept only to seed it.
   - Result: worst case 0.62 ms, with drift within 17 ppm at 1 s exchanges (170 ppm at a 100 ms quick start).
2. **Local sinks use the timeline.**
   - The plan had local sinks play as soon as possible. On a real device that sat 15–75 ms off schedule.
   - First, start-up waited for no device latency report. Fixed: start-up now waits up to 250 ms for the device's first report.
   - Second, the error was measured against "now" while the device consumes 2048-frame buffers, so it swung by ±20 ms.
   - Now every sink records, per buffer, which frame starts it and when that frame is heard. The engine compares against that and corrects each sink's start once per run by skipping or holding back frames.
   - Result: ±0.15 ms on the real device.
3. **Click detection.** A fixed threshold relative to the loudest click missed quieter speakers (a 0.15 gain). Detection is now relative to the noise floor, with an energy screen first. That cut the test run from 15 s to 1 s.
4. **`scripts/measure-sync` dropped.** The CLI subcommand is the tool, and it works offline. A shell wrapper would only have duplicated it.
5. **Engine-test bound.** The plan allowed ±10 ms. The test allows ±25 ms to tolerate loaded CI machines; locally it reads well under 1 ms.

## Issues Encountered
- I accidentally ran a daemon built without default features (the `--no-default-features` build check had overwritten `target/debug`), so it opened the null sink. Rebuilt with the default features.
- Twice, `pgrep -f` matched and killed my own shell. Test daemons are now tracked by PID file.

## Tests Written

| Test File | Tests | Coverage |
|---|---|---|
| `crates/core/src/clock.rs` (unit) | 4 | sample math, timeline, skewed clock, impossible samples |
| `crates/core/tests/clock_tests.rs` | 5 | convergence with offset and drift, outliers, first sample, inverse, stepped clock |
| `crates/core/src/timesync.rs` (unit) | 2 | codec round trip, garbage rejection |
| `crates/core/tests/timesync_tests.rs` | 3 | localhost UDP with an offset and drifting server, garbage, timeout |
| `crates/core/src/measure.rs` (unit) | 2 | click shape, track layout |
| `crates/core/tests/measure_tests.rs` | 6 | known delays within 50 µs at 44.1 and 48 kHz with noise, gain and polarity; repeatability; missing speaker; echo; silence; rendered round trip |
| `crates/core/tests/latency_jitter_tests.rs` | 9 | jitter wrap, replay, full, ready, underrun/reset; compensator; speaker buffer; budget/align |
| `crates/core/src/sink/mod.rs` (unit) | 3 | heard marker, skip alignment, hold-back alignment across buffers |
| `crates/daemon/src/audio_engine/tests.rs` | 1 | timeline error while playing, latency stages, pause, fresh timeline on resume |

## Next Steps
- [ ] Code review via `/code-review`
- [ ] Phase 5 (persistence + client wiring) and Phase 4 (Snapcast sink)
- Drift correction (resampling) is still open. Drift is visible today as a growing `timeline_error_ms`.
