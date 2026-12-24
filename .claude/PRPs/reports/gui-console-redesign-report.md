# Implementation Report: GUI console redesign + Phase 5 GUI wiring

## Summary
The desktop GUI was rebuilt as a console (title bar, 5-view rail, persistent meter
bridge) and wired to the engine features that became real in Phases 1–5:
default output and open outputs (`/sinks`), per-speaker wiring with trim, delay,
live level and test tone (`/routing`), the processing chain applied live
(`/processing`), real meters (`/stats/audio-levels`), latency per output
(`/stats/latency`), and restore warnings from the saved setup (`/config`).
This completes PRD phase 5 (part 2).

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Large | Large |
| Files changed | 10 | 13 (4 created, 9 updated) |
| Scope | Visual redesign, honest states | Redesign plus wiring of sinks, routing, processing, config, latency, per-speaker meters |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Font + tokens | Done | `@fontsource-variable/archivo` 5.3.1, latin wdth file (88 KB) + OFL |
| 2 | Tauri config + capability | Done | `label: main`, min 960×640, `capabilities/default.json` (`core:default`, `dialog:default`); GUI crate builds |
| 3 | index.html | Done | Deviated, see below |
| 4 | style.css | Done | |
| 5 | app.js guard, daemon helpers, quieter feedback | Done | `daemonGet`/`daemonPost` surface the daemon's `{"error"}` text |
| 6 | Views + state migration | Done | Old `activeTab` values map to views |
| 7 | Theme bridge, HiDPI canvases | Done | Layout drag dropped, see below |
| 8 | Meter bridge | Done | Plus per-speaker meters |
| 9 | Honest calibration + connection states | Done | |
| 10 | Tauri 2 file drop | Done in code | Not exercised in a real webview (see Validation) |
| 11 | Docs | Done | design-system.md and gui-quick-reference.md rewritten; design README summary updated |
| 12 | Visual verification | Done | Playwright against a test daemon, 1280×800 and 860×700 |

## Deviations from Plan
- **Processing is live, not "unavailable".** The plan predates `POST /processing`. The chain now
  reads and writes the engine directly (250 ms debounce on the headroom slider); there is no
  Apply button and no "engine doesn't accept" notice. Controls the engine has no setting for
  (headroom lookahead, binaural profile and source position) were removed.
- **Output selection uses sinks.** The legacy output-device select was replaced by the default
  sink (`/sinks/default`) and an open-outputs table.
- **Layout drawing shows the engine's layout.** Positions come from `GET /layout` (Cartesian →
  azimuth/elevation); other presets are drawn as a preview until applied. Dragging speakers,
  canvas keyboard rotation and the "custom" preset were dropped: the daemon's custom layout takes
  UUID speaker ids, which would break routing by name.
- **Monitor shows real data.** The latency-history and bandwidth canvases (no data source)
  became a per-output latency breakdown (block / queue / device) and per-speaker meters.
- **Added beyond the plan:** wiring table, test tone, saved-setup notice and path, label-less
  speaker meters in the wiring table, toasts moved to the top on narrow screens.

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static | Pass | `node --check app.js`; every `getElementById` ID exists exactly once (toast container is created at runtime); no colour literals in app.js; no uppercase/monospace/lift in style.css |
| Build | Pass | `cargo build -p audio-ninja-gui` (capability validated by tauri-build); docs `npm run docs:build` |
| Browser | Pass | Playwright on a static preview + `audio-ninja-daemon --output null --config <scratch> --allow-origin` |
| Real webview | Not run | `cargo tauri dev` (WebKitGTK fonts, file drop) left for a manual smoke test |

Browser checks:
- Monitor, Processing, Speakers, wiring at 1280×800 and 860×700; one scroll container
  after fixing a body scroll.
- Playing a −20 dBFS tone: bridge and speaker meters read −20.0, playing speakers light orange.
- Wiring all 6 speakers of 5.1 to `null:8` with −3 dB on C → saved as manual routes;
  tone on C shows −23.0 on C only.
- Custom loudness −16 LUFS + Cinema compression applied; +5 LUFS rejected with the daemon's
  message and the form reverts.
- Tone on an unwired speaker under auto wiring shows the daemon's reason once.
- Daemon killed → "Reconnecting in 2s/4s/8s", bridge dims; restarted on the same setup file →
  GUI reconnects and shows the restored layout, manual wiring, trim and processing.
- Setup naming a missing output → the restore warning is listed at the top of the workspace.

## Issues Encountered
- Wiring rows rendered before the sink list arrived (empty output selects) → the wiring
  table re-renders when the sink list or open-sink channel counts change, unless mid-edit.
- Peak ticks showed orange at 0 while silent → hidden while the peak is at the floor.
- A stale engine error toasted on every page load → only errors that change while the GUI
  is open are shown.
- Body scrolled under `scrollIntoView` at narrow widths → the shell is `position: fixed`.

## Files Changed

| File | Action |
|---|---|
| `crates/gui/public/fonts/archivo-variable.woff2`, `fonts/OFL.txt` | CREATED |
| `crates/gui/public/tokens.css` | CREATED (62 lines) |
| `crates/gui/capabilities/default.json` | CREATED |
| `crates/gui/public/index.html` | REWRITTEN (483 lines) |
| `crates/gui/public/style.css` | REWRITTEN (610 lines) |
| `crates/gui/public/app.js` | REWRITTEN (1547 lines; 3 files +2106/−2907) |
| `crates/gui/tauri.conf.json` | UPDATED |
| `docs-site/src/design/design-system.md` | REWRITTEN |
| `docs-site/src/guide/gui-quick-reference.md` | REWRITTEN |
| `docs-site/src/design/README.md` | UPDATED |

## Next Steps
- [ ] Smoke test in `cargo tauri dev` (fonts in WebKitGTK, file drop, file dialog)
- [ ] PRD phase 4: Snapcast-server sink
