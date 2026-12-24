# Implementation Report: Room calibration core (PRD phase 7, part 1)

## Summary
The calibration maths is real and routes carry parametric EQ.
- `dsp`: `PeqBand` (serialisable, RBJ peaking coefficients in f64, analytic `response_db`) and a
  stateful f64 `Biquad`.
- `router`: `Route.peq` (up to 10 bands, validated, omitted from JSON/TOML when empty), applied
  per speaker before trim and delay; `reset` clears filter state. Persisted with the routes.
- `calibration`: f64 sweep phase; FFT `convolve`; regularised `deconvolve` (exact in the sweep's
  band, zero outside); real `extract_ir_from_sweep`; sub-sample `peak_position`;
  `smoothed_response` (1/N octave on a log grid); `analyze_ir` (arrival, band level, response);
  cut-only `auto_peq`; `measure_speaker`; `solve_room` (delays to the farthest speaker, trims
  down to the quietest, EQ per speaker).

## Assessment vs Reality
| Metric | Predicted | Actual |
|---|---|---|
| Complexity | Large | Large |
| Files | ~10 | 12 |

## Tasks Completed
All plan tasks: dependency, DSP primitives, router EQ, measurement maths, synthetic-room tests,
Route literals, API docs.

## Deviations from Plan
- Test tolerances, after checking the causes:
  - Parabolic peak interpolation is biased by about 0.12 samples (2.5 µs), so the sub-sample
    check allows 0.25 samples. The room delays still match within 0.05 ms.
  - The LFE trim is checked to the PRD's ±1 dB, and full-range speakers against each other to
    0.5 dB. A reflection's comb sums differently in the LFE band (40–100 Hz) than in the
    mid-range (500 Hz–2 kHz), so cross-band levels differ by about 0.6 dB.
- A fractionally delayed band-limited impulse peaks below its gain, so the deconvolution test
  checks the in-band level (−6.02 dB) instead of the peak height.

## Validation Results
| Level | Status | Notes |
|---|---|---|
| fmt / clippy (all features, no default features) | Pass | `-D warnings` |
| Tests | Pass | 418 workspace tests; new: 3 synthetic-room, 3 router EQ, 1 dsp unit; persistence round-trip now includes an EQ band |
| Synthetic room | Pass | Delays within 0.05 ms (PRD: 0.5 ms); full-range trims within 0.5 dB, LFE within 1 dB (PRD: ±1 dB); a 60 Hz +9 dB mode → a cut at 54–66 Hz of 6–10.5 dB; residual ≤ 3 dB; flat speaker → no EQ |

## Files Changed
| File | Action |
|---|---|
| `crates/core/src/dsp.rs` | UPDATED (+PeqBand, Biquad, response, unit test) |
| `crates/core/src/router.rs` | UPDATED (Route.peq, validation, EQ in process/reset) |
| `crates/core/src/calibration.rs` | UPDATED (measurement and solver) |
| `crates/core/Cargo.toml` | UPDATED (rustfft 6.4) |
| `crates/core/tests/room_calibration_tests.rs` | CREATED |
| `crates/core/tests/router_tests.rs` | UPDATED (+3 tests) |
| `crates/daemon/src/persist.rs`, `crates/daemon/src/audio_engine/tests.rs` | UPDATED (Route literals) |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATED (route `peq`) |

## Next Steps
- [ ] Part 2: play the sweep through each routed speaker, record from an input device, run
  `solve_room`, `/calibration/*` API with real progress, apply to routes, export
- [ ] Part 3: GUI Calibration view and CLI on the real API
