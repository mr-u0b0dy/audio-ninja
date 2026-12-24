# Implementation Report: Calibration GUI, CLI and export (PRD phase 7, part 3)

## Summary
- **CLI** (`crates/cli/src/calibrate.rs`):
  - `calibration start` takes `--speakers`, `--input`, `--sweep-seconds`, `--level-db` and
    `--no-wait`. It waits with a progress line, cancels on Ctrl-C, and prints a results table.
  - `status` (with `--json` for the raw result), `cancel`, `apply`, and `export [--sink] [-o]`.
- **Export**:
  - `dspconfig::routes_to_camilladsp` writes `Biquad`/`Peaking`, `Gain` (dB) and `Delay` (ms,
    subsample) filters, and a `Filter` pipeline step per speaker with `channels: [n]`.
  - `GET /calibration/export?sink=` builds it from the routes with the corrections written in;
    the default sink is the one most measured speakers play on. `apply` shares the same
    route-correction code.
- **GUI**: the simulated calibration preview is replaced with the real flow:
  - microphone picker, sweep length and level
  - live progress naming the speaker being swept, with warnings
  - a corrections table, and a per-speaker frequency-response plot with the predicted response
    after EQ (RBJ formula, same as the engine)
  - Apply to routes, and Show/Copy CamillaDSP config
  - the fake target-curve, FIR/taps and impulse-response controls are removed
- **Docs**: `processing/calibration.md` is rewritten to describe what exists (the old page
  documented commands that were never built); the GUI quick reference and the API reference
  are updated.

## Plan
No separate plan file: part 2's plan listed this scope under "NOT Building (this part)".

## Validation Results
| Level | Status | Notes |
|---|---|---|
| fmt / clippy | Pass | `--all-features`, and `--no-default-features` including the CLI |
| Tests | Pass | 427 workspace tests (CI command) + 7 CLI bin unit tests (`cargo test -p audio-ninja-cli --bins`, which the CI command does not run) |
| Export | Pass | Exact YAML for a route with EQ, trim and delay; routes on other sinks and routes with nothing to correct are left out; daemon endpoint returns `application/yaml`, 404 for a sink with no routes, 409 before a run |
| CamillaDSP syntax | Partial | Checked line by line against the official README (v4.1.3: `channels` list, `Delay` `unit`/`subsample`, `Gain` `scale: dB`, `Peaking`, `F32_LE`). Validating with the `camilladsp --check` binary was not possible: downloading it was blocked |
| GUI | Pass | Playwright against the real page, with `/calibration/*` mocked (a real run would record the user's microphone). The measuring → done flow, results table, warnings, drift line, response plot with EQ curve and export all render; no JS errors (only the expected CORS refusals from the test origin) |
| Docs build | Pass | 33 pages |

## Files Changed
| File | Action |
|---|---|
| `crates/cli/src/calibrate.rs` | CREATED |
| `crates/cli/src/main.rs` | UPDATED |
| `crates/core/src/dspconfig.rs` | UPDATED (`routes_to_camilladsp`) |
| `crates/core/tests/room_calibration_tests.rs` | UPDATED (export test) |
| `crates/daemon/src/api.rs`, `main.rs` | UPDATED (export endpoint, shared route correction) |
| `crates/daemon/tests/calibration_tests.rs` | UPDATED (export) |
| `crates/gui/public/{index.html,app.js,style.css}` | UPDATED |
| `docs-site/src/processing/calibration.md` | REWRITTEN |
| `docs-site/src/guide/gui-quick-reference.md` | UPDATED |

## Not done
- No run with a real microphone and real speakers (it needs the user present).
- TUI: the calibration screen still shows the raw status fields (`running`, `progress`), which
  still exist.
