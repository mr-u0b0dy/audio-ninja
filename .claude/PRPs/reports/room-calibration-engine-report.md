# Implementation Report: Room calibration in the engine (PRD phase 7, part 2)

## Summary
Calibration measures the speakers through the real playback chain and writes the result into
the routes.
- **One recording for all speakers.** The engine plays a `SweepSequence` (each speaker in turn,
  then the first again) while one recording runs. Arrival differences come from known frame
  offsets in a single output stream, so they don't depend on when recording started. The
  repeated first speaker exposes drift between the microphone and output clocks, which is
  removed linearly.
- **Core**:
  - `SweepSequence`, `analyze_sequence` (latency search, per-step windows, SNR, drift, warnings).
  - The `Recorder` trait and `open_recorder` (cpal: by `input_N` id or name, at the output rate,
    channel 0, f32/i16/u16, capped at 10 min; a clear error without `audio-backends`).
  - `ChannelRouter::set_bypass`.
  - `solve_room` rounds its corrections (0.01 ms, 0.1 dB, 0.1 Hz, Q 0.01).
- **Engine**:
  - Signal plans (`play_signal`), with the routes' trim, delay and EQ bypassed while they play.
  - `output_rate`, and progress in `EngineSnapshot.measurement`.
  - An output tap (`set_tap`) for a loopback recorder.
- **Daemon**:
  - `calibrate::CalibrationService` runs in the background with phases, progress, the current
    speaker, warnings, drift and per-speaker results (correction, SNR, smoothed response).
  - The API: `start` (optional body), `status`, `apply` (manual routes, or auto routing turned
    into routes), and a new `cancel`. The placeholder `EngineState.calibration` is removed.

## Assessment vs Reality
| Metric | Predicted | Actual |
|---|---|---|
| Complexity | Large | Large |
| Files | ~14 | 16 |

## Deviations from Plan
- **Routing JSON fix.** `GET/POST /routing` now serialise a typed `RoutingView`. They used
  `json!`, which widens f32 to 17 digits (`-3.0999999046325684`). This bug predates the phase;
  the apply test found it.
- **No real-room run.** It would have played sweeps through the user's speakers and recorded
  the microphone overnight without asking. The cpal recorder compiles and is lint-clean but has
  not been run against hardware.
- **Export to a dspconfig is moved to part 3,** with the CLI and GUI.

## Validation Results
| Level | Status | Notes |
|---|---|---|
| fmt / clippy (all features, no default features) | Pass | `-D warnings` |
| Tests | Pass | 426 in the workspace (+8 this part) |
| Core sequence | Pass | 0.37 s unknown latency, 100 ppm drift and noise → drift found within 5 ppm, delays within 0.05 ms, trims within 1 dB, 60 Hz mode cut; a silent speaker is named; a short recording is refused |
| Daemon end to end | Pass | Loopback through the engine tap and a simulated room on `null:8` (existing route trim −6 dB, delay 1 ms and EQ, which bypass must ignore) → delays within 0.05 ms, trims within 0.5 dB, EQ near 60 Hz; apply writes them and leaves unmeasured routes alone. Auto routing → routes are created. Refusals, recorder failure and cancel are covered |
| Real hardware | Not run | See deviations |

## Files Changed
| File | Action |
|---|---|
| `crates/core/src/calibration.rs` | UPDATED (sequence, analysis, rounding) |
| `crates/core/src/input.rs` | UPDATED (Recorder, open_recorder, cpal recorder) |
| `crates/core/src/router.rs` | UPDATED (bypass) |
| `crates/core/tests/room_calibration_tests.rs`, `router_tests.rs` | UPDATED (+4 tests) |
| `crates/daemon/src/calibrate.rs` | CREATED |
| `crates/daemon/src/audio_engine/{mod,handle}.rs` | UPDATED (signal plans, progress, tap, output rate) |
| `crates/daemon/src/api.rs` | UPDATED (calibration handlers, RoutingView) |
| `crates/daemon/src/{lib,main,engine}.rs` | UPDATED (service on AppState, cancel route, placeholder removed) |
| `crates/daemon/tests/calibration_tests.rs` | CREATED (5 tests) |
| `crates/daemon/tests/api_tests.rs` | UPDATED (new contract) |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATED |

## Next Steps
- [ ] Part 3:
  - a GUI Calibration view (input picker, progress, response plots, apply)
  - CLI `calibrate` commands on the new API
  - dspconfig export
  - a user guide page
