# Plan: Room calibration core (PRD phase 7, part 1)

## Summary
Make the calibration maths real and give routes parametric EQ. Part 1 is pure DSP and
the router; part 2 (engine sweep playback + capture + API) and part 3 (GUI/CLI) build on it.

## User Story
As an enthusiast with a measurement mic, I want each speaker's distance, level and room
modes measured and corrected automatically, so that my mixed speakers sound like one system.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: 7 — Working calibration (part 1 of 3)

## Files to Change
| File | Action | Why |
|---|---|---|
| `crates/core/Cargo.toml` | UPDATE | `rustfft` 6.4 (MIT/Apache) |
| `crates/core/src/dsp.rs` | UPDATE | `PeqBand` (serde), RBJ peaking coefficients in f64, `Biquad` runtime, `response_db` |
| `crates/core/src/router.rs` | UPDATE | `Route.peq` (serde default, skipped when empty), validation, EQ before trim/delay, reset clears state |
| `crates/core/src/calibration.rs` | UPDATE | `convolve`, `deconvolve` (regularised spectral division), real `extract_ir_from_sweep`, f64 sweep phase, `peak_position`, `analyze_ir` (arrival, band level, 1/N-octave smoothed response), `auto_peq` (greedy cuts), `solve_room` |
| `crates/core/tests/room_calibration_tests.rs` | CREATE | Synthetic rooms: known delays, gains, a 60 Hz mode, noise, common chain latency |
| `crates/core/tests/router_tests.rs`, `crates/daemon/src/persist.rs`, `crates/daemon/src/audio_engine/tests.rs` | UPDATE | `Route` literals gain `peq` |
| `crates/daemon/openapi.yaml`, `docs-site/src/api/reference.md` | UPDATE | Route `peq` field |

## Key Decisions
- Deconvolution: H = R·S* / (|S|² + ε), ε tiny where the sweep has energy and large outside,
  so out-of-band noise is not amplified. FFT size ≥ recording + sweep (no wrap of the causal part).
- Arrival = sub-sample IR peak (parabolic). Only *differences* between speakers are used, so
  the unknown output+input latency of the chain cancels.
- Level = power mean of the smoothed response over 500 Hz–2 kHz (LFE: 40–100 Hz).
- Trims and EQ only cut: trims are relative to the quietest speaker; auto-EQ cuts peaks above
  the speaker's own mid-band level (20–500 Hz; LFE 20–150 Hz), up to 5 bands, max −12 dB,
  Q from the half-excess width. Dips are not boosted (room nulls do not fill with boost).
- Delays align every speaker to the farthest one.

## NOT Building (part 1)
- Playing sweeps / recording (part 2), GUI/CLI (part 3), FIR correction, target curves
  (house curve), multi-position averaging.

## Testing Strategy
| Test | Expect |
|---|---|
| deconvolve(sweep ∗ h, sweep) | recovers h (delayed impulse at the right sub-sample spot) |
| PeqBand response | +gain at f0; ≈0 dB far away; matches the Biquad's measured gain |
| Router PEQ | a −6 dB band at 1 kHz attenuates a 1 kHz sine by 6 dB, leaves 100 Hz alone |
| Route serde | old routes without `peq` still load; empty `peq` not written |
| Synthetic room (3 speakers + LFE) | delay corrections within 0.05 ms, trims within 0.5 dB, a cut near 60 Hz, residual ≤ 3 dB |

## Validation Commands
Same as the workspace CI: fmt, clippy (all features / no default features), tests with `--test-threads=1`.
