# Plan: Clock & Sync Foundation (PRD Phase 3)

## Summary
This phase builds the timing layer that network sinks (Snapcast in Phase 4, native RTP in Phase 6) depend on:
- a monotonic engine clock
- presentation-timestamped blocks on a scheduled-start media timeline
- an NTP-style time-sync exchange (4-timestamp, offset + drift estimation, minimum-delay filtering) with a UDP responder and client
- a latency-budget model
- real device-latency measurement in the cpal sink
- a click-track tool, `scripts/measure-sync`, that measures speaker offsets from a recording

## User Story
As the developer of the network sinks, I want every block to carry the time it must be heard and a tested way to agree on time with a remote device, so that speakers on different machines play together.

As a user, I want a tool that tells me how far apart my speakers are, so that I can trust (or correct) the sync.

## Problem → Solution
`PtpClock`/`NtpClock` take a one-shot offset and never estimate drift; nothing is timestamped; `stats/latency` is not real → `ClockEstimator` converges on offset and drift; the engine stamps blocks and reports how far the master is from its timeline; device latency is measured; sync can be measured acoustically.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: Phase 3 — Clock & sync foundation
- **Estimated Files**: ~14

## Design

### Timeline (scheduled start)
- `MediaTimeline { anchor_ns, rate }`: frame `k` of the current run is due at `anchor_ns + k·1e9/rate` on the engine clock.
- Play, seek-while-playing and the test tone:
  1. Set `anchor = now + START_LEAD` (50 ms).
  2. Prefill.
  3. Sleep until `anchor − master device latency`.
  4. Set `running`.
- Every block is written with `write_timed(pts, samples)`. The trait default ignores `pts`; network sinks use it.
- **Sync health:** `timeline_error_ms = (frames due by now − frames the master played) / rate`. Underruns and late starts show up here. Reported per run in the snapshot and `/stats/latency`.

### Time sync (NTP-style)
- Messages are 4-timestamp UDP datagrams with a magic, version and sequence:
  - client sends `t1`
  - server stamps `t2` (receive) and `t3` (send)
  - client stamps `t4` (receive)
- Per sample: `offset = ((t2−t1)+(t3−t4))/2`, `delay = (t4−t1)−(t3−t2)`.
- `ClockEstimator` keeps the last 64 samples and fits `offset = a + b·(t − t_ref)` by least squares on the lowest-delay half. `b` is the drift (reported in ppm). It predicts `remote_time(local)` and `local_time(remote)`.
- `TimeSyncServer` (tokio UDP responder) and `TimeSyncClient` (sends requests, feeds the estimator) run on any `Clock`. The daemon serves only with `--timesync-port <port>`; it is off by default.

### Latency budget
- `LatencyBudget`: named stages (`block`, `queue`, `start_lead`, `device`, `network`, `jitter_buffer`), `total()`.
- `align(paths)` gives each path the extra delay that lines all of them up with the slowest.
- The engine reports a real budget per sink: block + queue target + device latency, with network stages to be added by network sinks.

### Device latency
- In the cpal callback: `info.timestamp().playback − callback` → `SinkShared::device_latency_ns`. This is real-time safe (one atomic store).
- The null sink reports 0.

### measure-sync
- `core::measure`:
  - `click_track(rate, channels, period, clicks)` writes one click per channel in turn (channel `c` clicks at `c·spacing`), so a single mic hears every speaker in sequence.
  - `detect_onsets(samples, rate, threshold)` finds onsets with sub-sample parabolic refinement.
  - `analyze(recording, layout of expected times) → per-channel offset vs. the first channel`, with mean and spread over repeats.
- CLI: `audio-ninja measure-sync generate|analyze`. The `scripts/measure-sync` wrapper calls the CLI.

## Files to Change
| File | Action |
|---|---|
| `crates/core/src/clock.rs` | CREATE: `Clock`, `MonotonicClock`, `ManualClock` (tests), `MediaTimeline`, `SyncSample`, `ClockEstimator` |
| `crates/core/src/timesync.rs` | CREATE: wire codec, `TimeSyncServer`, `TimeSyncClient` |
| `crates/core/src/latency.rs` | UPDATE: `LatencyBudget`, `align` |
| `crates/core/src/measure.rs` | CREATE: click track + onset analysis |
| `crates/core/src/sink/*` | UPDATE: `write_timed`, `device_latency_ns`, cpal measurement |
| `crates/core/src/sync.rs` | UPDATE: docs point to `clock`; kept for compatibility |
| `crates/core/tests/clock_tests.rs`, `timesync_tests.rs`, `measure_tests.rs`, `latency_jitter_tests.rs` | CREATE |
| `crates/daemon/src/audio_engine/*` | UPDATE: timeline, scheduled start, timeline error, latency report |
| `crates/daemon/src/api.rs`, `main.rs` | UPDATE: real `/stats/latency`, `--timesync-port` |
| `crates/cli/src/main.rs`, `crates/cli/Cargo.toml` | UPDATE: `measure-sync` |
| `scripts/measure-sync` | CREATE |
| docs (`reference.md`, `openapi.yaml`, a sync guide page) | UPDATE |

## NOT Building
- PTP / hardware timestamping.
- Rate correction (resampling) of drifting sinks. Drift is *measured* and *reported*; correcting it needs the resampler (later).
- Using the timeline in local sinks (they play ASAP; it matters for network sinks).

## Validation
- Simulated clients with 250 ms offset, ±100 ppm drift and 0.2–5 ms random asymmetric delays converge to < 1 ms prediction error. This is the PRD success signal.
- UDP round trip on localhost with an offset clock converges to < 1 ms.
- Engine on the null sink: `timeline_error_ms` stays within ±10 ms (null pacing granularity 5 ms).
- measure-sync: a synthetic recording with known per-channel delays (incl. noise and gain) is reported within 0.05 ms, the same on repeated runs.
- CI-parity fmt, clippy and tests.
