# Implementation Report: Native RTP sink and reference speaker (PRD phase 6)

## Summary
Audio Ninja now has its own network speaker path.
- **Daemon side.** The daemon accepts `audio-ninja-speaker` clients on `--speaker-port`
  (UDP), lists each one as a one-channel sink `rtp:<id>`, and streams RTP L16. Every packet
  carries its presentation time in a header extension.
- **Speaker side.** The speaker keeps its clock in step with the daemon's time-sync service
  and starts its output so the first frame is heard on time. It then checks every 50 ms and
  skips or holds back audio when it is more than 1 ms off.
- **Discovery.** Both directions use mDNS (`_audio-ninja._udp`).

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Files | ~10 | 8 created, 9 updated |
| Scope | part 1, with mDNS in part 2 | parts 1 and 2 together (mDNS was small with `mdns-sd` already in use) |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | `sink/net.rs`: shared pacing for network sinks | done | Snapcast moved onto it; all 11 Snapcast tests and the daemon routing test pass unchanged |
| 2 | `speaker_proto.rs`: control + RTP/extension codec | done | 5 unit tests |
| 3 | `sink/rtp.rs`: `RtpServer`, `RtpSink`, install, mDNS advertise/discover | done | `SinkKind::NetworkSpeaker` |
| 4 | `speaker.rs`: `Playout`, `Speaker`, `OriginClock` | done | |
| 5 | Sink dispatch for `rtp:` ids | done | `--speaker-port` hint when off |
| 6 | Daemon flags `--speaker-port` (requires `--timesync-port`) and `--speaker-bind` | done | time sync follows `--speaker-bind` when speakers are on; the API stays on `--bind` |
| 7 | `crates/speaker` binary | done | `--server`/mDNS, `--id`, `--name`, `--output`, `--list-outputs`, status log |
| 8 | Release/CI workflows ship the speaker binary | done | |
| 9 | Docs: guide page, configuration, API reference, OpenAPI enum | done | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| fmt | pass | |
| clippy (all features; and no default features, including the speaker) | pass | |
| Tests | pass | 443 passed, 0 failed (CI command) + 10 bin unit tests (CLI 7, speaker 3) |
| Docs build | pass | 34 pages |
| Real binaries | pass | daemon + speaker on loopback: listed as `rtp:smoke`, clock in step (0.5 ms round trip), removed on Ctrl-C; `--speaker-port` without `--timesync-port` is refused |

Measured sync in `test_two_speakers_play_in_step_with_the_daemon`:
- Setup: two speakers on null outputs; the daemon clock is offset 3.7 s and runs 50 ppm fast.
- Each speaker's error is judged against the true clock relation.
- Over 5 runs the p95 error was 0.09–0.83 ms per speaker, with 0–1 corrections.

## Deviations from Plan
- **mDNS was done now, not in part 2.** It was a small step, since the Snapcast advertising
  code could be reused.
- **The daemon drives the loopback e2e test directly; no UDP relay drops packets.** Packet
  loss is covered by a Playout unit test instead (gap filled with silence 20 ms before it is
  due; a late duplicate is dropped).
- **New `--speaker-bind` flag.** I added it so remote speakers can reach time sync without
  exposing the HTTP API (default `--bind 127.0.0.1`).

## Issues Encountered
- `#[tokio::test(flavor = "multi_thread")]` needs a tokio feature that core's dev profile does
  not have. The current-thread runtime is enough because the playout and the writer run on
  their own threads.
- The Fact-Forcing Gate denied new files a few times; I stated the facts and retried.

## Tests Written

| Test File | Tests | Coverage |
|---|---|---|
| `crates/core/src/speaker_proto.rs` | 5 | layout, round trips, malformed input, ids, L16 |
| `crates/core/src/sink/mod.rs` | +2 asserts | `rtp:` ids need the server; invalid ids |
| `crates/core/tests/speaker_tests.rs` | 10 | playout order/start, gap fill, late drop at start, waiting for the clock, epoch flush, timestamp wrap, late-start correction, two-speaker loopback sync + bye, bad id, probe |
| `crates/daemon/tests/speaker_routing_tests.rs` | 1 | engine → `rtp:den` via the API: listed, routed (channel 1 refused), plays within 2 ms, pause stops it, resume plays on time |
| `crates/speaker/src/main.rs` | 3 | id from host name, default port and IPv6, status line |

## Not done / open
- **Not measured on real hardware.** The PRD success signal (two Pis within 5 ms p95 wired,
  10 ms on Wi-Fi) is untested.
- **No Opus.** It needs libopus (a C dependency), so payloads are L16 only (0.8 Mbit/s per
  speaker).
- **Corrections are audible.** Drift is corrected by skipping or inserting frames. Smooth
  correction needs a resampler (the same gap as local multi-device drift).
- **No authentication or encryption on the speaker port** (documented).
- **The GUI has no dedicated speaker panel.** Speakers show up in the sinks list and in
  wiring with the kind "network speaker".

## Addendum: drift following (2026-12-24)
- Before, the speaker's only correction was a jump once the heard-minus-due error passed
  1 ms. An output with a 50 ppm clock error therefore skipped or held back about 1 ms of
  audio every 20 s, audibly.
- `Playout::check_timing` now keeps a smoothed error (weight 0.25 per 50 ms check). Once
  it passes `SLIP_TOLERANCE_NS` (0.2 ms), it slips 1–4 frames per check, enough for over
  1600 ppm at 48 kHz, and subtracts the slip from the estimate. Jumps above 1 ms are
  unchanged.
- In the shared ring (`sink::consume_into`), holds of up to 4 frames repeat the next
  frame instead of inserting silence: a 1-sample repeat instead of a 1-sample dropout.
  `hold_continues` keeps long holds silent across buffers.
- `PlayoutStats.slipped_frames` is logged by `audio-ninja-speaker`.
- Tests: ring repeat; playout slips ±0.4 ms errors without a correction and leaves
  0.1 ms alone. The two-speaker drift test (50 ppm skewed daemon clock) runs with 0
  corrections and p95 0.08–0.22 ms. Not measured on a real device with clock drift.
