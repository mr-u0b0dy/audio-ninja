# Plan: GUI console redesign ("Evolved Magma")

## Summary
Redesign the Audio Ninja Tauri GUI (`crates/gui/public/`) from a 7-tab stack of identical orange-gradient cards into a pro-audio console. The new layout has a left navigation rail with 5 views, a persistent **meter bridge** (transport, seek and 4-channel LED meters) that stays visible on every view, and a disciplined token system. Magma orange is kept, but used the way hardware uses LEDs: only for live, armed or active signal. Along the way the plan fixes the GUI bugs the redesign touches and removes simulated data that is presented as real.

## User Story
As an audio engineer running Audio Ninja,
I want transport and levels always in view, settings grouped by task, and honest status,
So that I can monitor and adjust a session without hunting through tabs or trusting fake numbers.

## Problem → Solution
**Now:** 7 tabs. Transport is only on tab 4 and meters only on tab 1. Every section is the same hover-glowing card under an orange gradient header with ALL-CAPS labels. Canvas colours are hard-coded and blurry on HiDPI screens. Meters map linear amplitude to width, so -20 dB shows as 10%. Several controls can never work (`apply_config`, `process_audio` and `initialize_renderer` are not registered Tauri commands), so every launch shows an error toast. Calibration shows random-noise IRs and hard-coded "2.3 ms / 0.42 s" values as if measured.
**After:** 5 views in a rail. A persistent bridge with dB-scaled, segmented, peak-holding meters. One type family (Archivo variable) with a real scale. CSS tokens shared by the canvases. HiDPI canvases. Honest empty, offline, draft and preview states.

## Metadata
- **Complexity**: Large
- **Source PRD**: N/A
- **PRD Phase**: N/A
- **Estimated Files**: 10 (3 rewritten, 4 created, 3 updated)
- **Decisions confirmed with user (2026-12-23)**: scope = full redesign; direction = evolve Magma.

---

## Design System (frontend-design skill, pass 1 + review)

### Subject, audience, job
- **Subject**: a control surface for an immersive or networked speaker audio engine (DRC, loudness, VBAP layouts, room calibration, speaker sync).
- **Audience**: technical audio users at a desk, often with audio playing. Glanceable levels matter more than prose.
- **Primary job**: "Is signal flowing, is it healthy, and is it going where I expect?"

### Colour tokens (`crates/gui/public/tokens.css`)
| Token | Hex | Role |
|---|---|---|
| `--bed` | `#161311` | Window background. Bronze-black, not neutral #0B0B0B |
| `--plate` | `#201B18` | Module surface (evolved Deep Bronze) |
| `--plate-raised` | `#2B2521` | Inputs, buttons, bridge |
| `--seam` | `#3A322C` | Hairlines between modules and table rows |
| `--ink` | `#EDE6DE` | Primary text |
| `--ink-muted` | `#A39A90` | Secondary text (≈5.9:1 on `--plate`) |
| `--signal` | `#E8590C` | **Magma signal.** Only for: play-state LED, active rail item, primary button fill, dragged speaker, filter curve. Text on it is `--bed` (≈5:1; white fails AA at ≈3.6:1) |
| `--ember` | `#FFB15C` | Focus ring, peak-hold tick, hover on signal elements |
| `--meter-safe` | `#9BBF4A` | Meter below -18 dBFS, "on" status LED |
| `--meter-hot` | `#F2B33D` | Meter from -18 to -6 dBFS, warning state, preview badge |
| `--meter-clip` | `#E5484D` | Meter above -6 dBFS, clip LED, error state |
| `--tone-height` | `#7FA7C9` | Height speakers, bandwidth graph |
| `--tone-lfe` | `#C98A4B` | LFE speaker |

Radius hierarchy (not one radius everywhere): `--r-control: 3px` (inputs, buttons), `--r-module: 6px` (modules), `0` (bridge, rail, title bar, which are window chrome). **No drop shadows** on modules. Depth comes from the `--bed`/`--plate`/`--plate-raised` lightness steps plus `--seam` hairlines.

### Typography
- **One family: Archivo variable** (SIL OFL; axes `wdth` 62–125, `wght` 100–900), bundled locally because the CSP is `default-src 'self'`.
- The **width axis is the personality**: condensed widths for console-engraving labels and readouts, normal width for prose.

| Role | Size/line | `wght` | `wdth` (font-stretch) | Notes |
|---|---|---|---|---|
| Meter ticks / dB readouts | 11/1 | 500 | 75% | tabular-nums |
| Labels (control, table header) | 12/1.3 | 500 | 80% | **sentence case**, no tracking, no uppercase |
| Body / controls | 14/1.5 | 400 | 100% | |
| Module title | 16/1.3 | 600 | 100% | |
| View title | 20/1.2 | 700 | 112% | |
| Big readouts (Monitor) | 28/1 | 600 | 87.5% | tabular-nums |

- Readouts use `font-variant-numeric: tabular-nums`. **No monospace anywhere**: the current `Monaco` data labels are replaced.
- Line length: help and notice text capped at `max-width: 64ch`.

### Layout concept
App shell: a CSS grid with 3 rows (title bar 44px / workspace / bridge 88px) and a workspace of 2 columns (rail 176px / view).

```
┌────────────────────────────────────────────────────────────────────┐
│ [logo] Audio Ninja                 48 kHz   Up 2h 14m   ● Connected │ title bar
├──────────┬─────────────────────────────────────────────────────────┤
│ Monitor 1│ Monitor                                                 │
│ Sources 2│ ┌ Engine ─────────────┐ ┌ Speaker sync ───────────────┐ │
│ Process 3│ │ 6/6 online  12.4 ms │ │      (radar canvas)         │ │
│ Speakers4│ │ CPU 3.1%   41.0 MB  │ │                             │ │
│ Calibr. 5│ └─────────────────────┘ └─────────────────────────────┘ │
│          │ ┌ Latency ───────────────────────────────────────────┐ │
│          │ └────────────────────────────────────────────────────┘ │
├──────────┴─────────────────────────────────────────────────────────┤
│ ▶  ❚❚  ■ │ mix_v3.wav  File   0:42 ━━━━━━●───────── 3:10 │ In  L ▮▮▮▮▮▮▮▯▯▯ -12.3 │
│          │                                               │     R ▮▮▮▮▮▮▮▯▯▯ -11.8 │
│          │                                               │ Out L ▮▮▮▮▮▮▯▯▯▯ -14.0 │
│          │                                               │     R ▮▮▮▮▮▮▯▯▯▯ -13.7 │ ◉ clip
└────────────────────────────────────────────────────────────────────┘
```
- **Alignment**: left-aligned everywhere. Numbers are right-aligned in tables and readouts. Nothing is centred except canvas content.
- **Modules** inside a view sit on a 12-column grid with 16px gaps. Sizes differ by content (the radar is square, the graphs are full width), so this is not a uniform card grid.
- **Below 900px**: the rail becomes a horizontal strip under the title bar, and the bridge becomes 2 rows (transport row, meters row). **Below 640px**: modules go to one column.

### View map (IA)
| New view (`data-view`) | Key | Absorbs old tab(s) | Contents |
|---|---|---|---|
| `monitor` | 1 | Status + Stats | Engine readouts (speakers online, avg latency, CPU, memory, bandwidth, transport), speaker sync radar, latency graph, network graph, speaker status table |
| `sources` | 2 | I/O + Transport (file/mode part) | Playback source (file picker, transport mode), input device, output device |
| `processing` | 3 | Config | Signal chain in engine order **1 DRC → 2 Loudness → 3 Headroom → 4 Binaural** (verified: `crates/core/src/render.rs:179-204`; headroom is always on) |
| `speakers` | 4 | Layout | Layout preset, draggable layout canvas, positions table, apply / test VBAP |
| `calibration` | 5 | Calibration | Sweep settings, measurement, IR, filter design |
| *bridge (global)* | — | Transport controls + Audio Levels | Play/pause/stop, file name, mode, state, seek, time, In/Out L/R meters, clip LED |

### Principles
1. **Orange means "live".** If nothing is playing or armed, the screen should be almost free of orange.
2. **The meter bridge is the one bold element.** Everything else stays quiet: no hover glow, lift, ripple or gradient on modules or buttons.
3. **Never show invented numbers as measurements.** Simulated data is badged "Simulated preview". Missing data is shown as `—` with a reason.
4. **Motion only answers state.** Meter ballistics, the play LED and view switches are instant. No entrance animations. Under `prefers-reduced-motion`, meters skip release smoothing.

### Review against generic defaults (what I changed and why)
- *Draft 1 used near-black `#0B0B0B` with an orange accent.* That is calibration tell #2. Changed to bronze-black `--bed #161311` with three visible plate steps, and orange limited to live state, so the screen reads as anodised hardware rather than "dark mode + accent".
- *Draft 1 kept a card per section with shared radius and shadow* (tell #4). Changed to flat modules on a seam grid, a radius hierarchy, and no shadows.
- *Draft 1 used ALL-CAPS tracked labels and Monaco readouts* (tell #5, and the current UI). Changed to sentence-case condensed Archivo with tabular numerals.
- *Draft 1 numbered every module.* Numbering is now only on the processing chain, which is a real sequence.
- *Considered* Inter / Space Grotesk / JetBrains Mono. Rejected as defaults. Archivo's width axis ties the type to console panel engraving.

---

## UX Design

### Before
```
┌──────────────────────────────────────────┐
│ ███████ ORANGE GRADIENT HEADER █████████ │
│ STATUS[1] CONFIG[2] I/O[3] TRANSPORT[4]… │
│ ┌ SYSTEM STATUS ───────────────────────┐ │
│ │ [DAEMON] [SAMPLE RATE] [DRC] [LOUD.] │ │  same card ×8, hover glow
│ └──────────────────────────────────────┘ │
│ ┌ AUDIO LEVELS (tab 1 only) ───────────┐ │
│ │ INPUT L ▬▬▬▬────────── -inf          │ │  linear amplitude, polled every 3s
│ └──────────────────────────────────────┘ │
│ ┌ RESULTS (monospace log) ─────────────┐ │
│ Play/Stop only on tab 4                  │
└──────────────────────────────────────────┘
Launch → red toast "Renderer init: … not found"
```

### After
See the layout wireframe above. Transport and meters are on every view. The title bar carries connection, sample rate and uptime.

### Interaction Changes
| Touchpoint | Before | After | Notes |
|---|---|---|---|
| Navigation | 7 horizontal tabs, keys 1–7 | 5-item vertical rail, keys 1–5, arrow keys / Home / End within rail | Saved `activeTab` is migrated (Task 6) |
| Transport | Tab 4 only | Bridge, always visible. Space / Esc unchanged | |
| Meters | Tab 1, linear width, 3s updates, random values when offline | Bridge, dB-scaled −60…0 dBFS, 100 ms polling while connected and playing, rAF ballistics, peak hold 1.5s, latched clip LED (click to reset) | Offline: meters dimmed, readout `—`, no fake motion |
| File load | Browse on tab 4; drag-drop only over tab 4 and broken in Tauri 2 | Browse in Sources and by clicking the bridge file name; drop anywhere in the window | Tauri 2 `onDragDropEvent` |
| Processing apply | "Apply configuration" always fails; "Process audio" always fails | Chain is editable and saved locally. A notice says the engine doesn't accept processing settings yet. "Apply to engine" is disabled with that reason; "Process audio" is removed | Re-enable when `apply_config` exists |
| Feedback | Every action and auto-load toasts, plus a monospace Results log | Toast only for user-initiated actions and errors; background loads are silent. Results panel removed | |
| Calibration results | Random IR, hard-coded RT60/delay shown as real | Canvases show a "Simulated preview" badge. RT60 and delay show `—`, "Not measured by the engine yet" | |
| Connection | Pill in the orange header | Title-bar LED + "Connected" / "Reconnecting in 8s" / "Offline" | |

---

## Mandatory Reading

| Priority | File | Lines | Why |
|---|---|---|---|
| P0 | `crates/gui/public/app.js` | 60–80 | Init order: which draws and polls start |
| P0 | `crates/gui/public/app.js` | 82–112 | Keyboard shortcuts (tabs 1–7 → views 1–5) |
| P0 | `crates/gui/public/app.js` | 154–222 | `saveState`/`loadState`/`setupTabNavigation`: tab model to replace |
| P0 | `crates/gui/public/app.js` | 863–973, 997–1178 | Layout canvas drawing (duplicated in two functions) + drag hit-testing in canvas-pixel space |
| P0 | `crates/gui/public/app.js` | 1553–1629 | Meters + polling intervals |
| P1 | `crates/gui/public/app.js` | 352–390 | Connection state machine (dot / text classes, backoff) |
| P1 | `crates/gui/public/app.js` | 402–566 | Renderer/config/process calls (unregistered commands), `showToast`/`showResult` |
| P1 | `crates/gui/public/app.js` | 778–849 | Transport + playback status (`#playbackProgress` bug at 805) |
| P1 | `crates/gui/public/app.js` | 1180–1488 | Sync, IR, filter, latency, bandwidth canvases (hard-coded colours) |
| P1 | `crates/gui/src/main.rs` | 322–336 | Registered Tauri commands: the real list |
| P1 | `crates/gui/tauri.conf.json` | all | CSP (`default-src 'self'`, so fonts must be local), window size |
| P2 | `crates/daemon/src/api.rs` | 415–457, 699–712 | `/stats/audio-levels` fields (`input_db_left`, `input_db_right`, `output_db_left`, `output_db_right`, `per_speaker_db`, `clipping`) and `/transport/playback-status` fields (`mode`, `file`, `position`, `total_samples`, `sample_rate`, `transport_state`) |
| P2 | `crates/daemon/src/main.rs` | 42–45 | `--allow-origin <ORIGIN>` flag (repeatable) for browser preview |
| P2 | `docs-site/src/design/design-system.md` | all | Brand doc to update |

## External Documentation

| Topic | Source | Key Takeaway |
|---|---|---|
| Archivo variable font | `@fontsource-variable/archivo` (npm), upstream `github.com/Omnibus-Type/Archivo` (OFL-1.1) | Use a woff2 that carries the `wdth` axis, and declare `font-stretch: 62% 125%` and `font-weight: 100 900` in `@font-face` |
| Tauri 2 file drop | `window.__TAURI__.webview.getCurrentWebview().onDragDropEvent(cb)` with `withGlobalTauri: true` | Payload `{ type: 'enter' \| 'over' \| 'drop' \| 'leave', paths?: string[] }`. HTML5 `File.path` does not exist in Tauri 2, and the native handler swallows HTML5 drops. Needs `core:default` (includes event + webview defaults) via a capability file |
| Tauri 2 capabilities | `crates/gui/capabilities/default.json` | No capabilities dir exists today. App commands from `generate_handler!` stay allowed, but core APIs (event/webview) need a capability with `"windows": ["main"]` |
| HiDPI canvas | MDN `devicePixelRatio` | Size the backing store to `css × dpr`, then `ctx.setTransform(dpr,0,0,dpr,0,0)` and draw in CSS px |
| Canvas + web fonts | MDN `document.fonts.ready` | Draw text on canvases only after fonts load, or they silently fall back |

KEY_INSIGHT: The Tauri window label defaults to `"main"`, but set it explicitly so the capability's `windows` match is obvious.
APPLIES_TO: Task 2.
GOTCHA: If drop events never fire, run `cargo tauri dev` and read the devtools console for "not allowed" permission errors.

---

## Patterns to Mirror

### NAMING_CONVENTION
```js
// SOURCE: crates/gui/public/app.js:225-230, 863
document.getElementById('drcPreset').addEventListener('change', (e) => { ... });
function drawLayoutCanvas(presetKey) { ... }
```
camelCase functions and DOM IDs, `setupXxx()` for wiring, `drawXxxCanvas()` for canvases, `updateXxx()` for pollers. CSS uses kebab-case classes. Section banners use `// ===== Name =====` in JS and `/* ===== Name ===== */` in CSS. Keep this.

### ERROR_HANDLING
```js
// SOURCE: crates/gui/public/app.js:681-702
try {
    const response = await fetch(`${DAEMON_API}/input/select`, { method: 'POST', headers: {...}, body: JSON.stringify(...) });
    if (response.ok) { ...; showResult('Input device selected: ' + name, 'success'); saveState(); }
} catch (error) {
    showResult('Failed to select input: ' + error.message, 'error');
}
```
Keep try/catch + toast. **Fix**: a non-OK response is currently silent, or a false success in `transportPlay/Pause/Stop`. Add this helper and use it for every POST:
```js
async function daemonPost(path, body) {
    const res = await fetch(`${DAEMON_API}${path}`, {
        method: 'POST',
        headers: body ? { 'Content-Type': 'application/json' } : undefined,
        body: body ? JSON.stringify(body) : undefined,
    });
    if (!res.ok) throw new Error(`${path} returned ${res.status}`);
    return res;
}
```

### STATE_PATTERN
```js
// SOURCE: crates/gui/public/app.js:514-519
function setStatusIndicator(id, active, onText, offText) {
    const el = document.getElementById(id);
    el.textContent = active ? onText : offText;
    el.classList.toggle('status-on', active);
    el.classList.toggle('status-off', !active);
}
```
Keep this function and the `status-on`/`status-off` classes. Restyle them as LED + text (`::before` 8px dot).

### CANVAS_PATTERN (current → new)
```js
// SOURCE: crates/gui/public/app.js:1325-1331
function drawIRCanvas(hasData) {
    const canvas = document.getElementById('irCanvas');
    if (!canvas) return;
    const ctx = canvas.getContext('2d');
    const w = canvas.width; const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
```
In every draw function, replace those lines with `const f = fitCanvas('irCanvas'); if (!f) return; const { ctx, w, h } = f;` (Task 7).

### LOGGING_PATTERN
There's no logging in the frontend. User-visible feedback goes through `showToast`. Don't add `console.log`. Use `console.warn` only in catch blocks that currently swallow errors silently (e.g. `updateSyncViz` at 1191).

### TEST_STRUCTURE
There are no frontend tests, and CI excludes `audio-ninja-gui` (`.github/workflows/ci.yml:103,147,208`). Validation is static checks plus a browser preview with Playwright MCP screenshots and a `cargo tauri dev` smoke test (see Validation).

---

## DOM Contract (IDs app.js depends on)

**Keep these IDs** (move them into the new structure, unchanged):
- Title bar / Monitor: `connDot connText statusDaemon statusUptime statusSampleRate statusSpeakers statusTransport`
- Processing: `drcPreset drcInfo loudnessTarget loudnessInfo headroomDb headroomDbValue headroomLookahead headroomLookaheadValue binauralEnabled binauralControls binauralProfile binauralAzimuth binauralAzimuthValue binauralElevation binauralElevationValue binauralDistance binauralDistanceValue soundSource applyConfigBtn resetBtn`
- Sources: `inputDevice inputSource inputChannels inputSampleRate inputType inputAvailability inputStatus outputDevice outputChannels outputSampleRate outputType outputIsDefault outputAvailability outputStatus refreshDevicesBtn audioFile selectFileBtn currentFile transportMode transportModeHelp`
- Bridge: `playBtn pauseBtn stopBtn seekSlider playbackPosition playbackDuration playbackState playbackSampleRate playbackMode meterInputL meterInputR meterOutputL meterOutputR meterInputLDb meterInputRDb meterOutputLDb meterOutputRDb`
- Speakers: `layoutPreset layoutCanvas layoutSpeakerCount layoutName layoutLFE layoutHeight applyLayoutBtn testVBAPBtn speakerTableBody`
- Calibration: `sweepType sweepStartFreq sweepEndFreq sweepDuration sweepDurationValue calMicDevice calTargetCurve calStatus calProgress calProgressText startCalBtn stopCalBtn applyCalBtn irCanvas irDelay irRT60 irMeasurements filterType filterTaps filterTapsValue exportFormat filterCanvas designFilterBtn exportFilterBtn`
- Monitor: `statCpu statMemory statLatency statBandwidth latencyCanvas speakerStatsBody syncCanvas syncOverall syncMaxDrift bandwidthCanvas netSent netReceived netSyncError`

**Remove these IDs** and their JS references:
| ID | JS reference | Reason |
|---|---|---|
| `resultsContent` | `showResult` 559–566 | Results log removed. `showResult` becomes toast-only |
| `processAudioBtn` | listener 279, `processAudio` 443–463 | `process_audio` isn't a registered command |
| `statusDRC` `statusLoudness` `statusBinaural` | `updateStatusDisplay` 506–512 | Only set after `apply_config` succeeds, which never happens. Chain state is shown in Processing instead |
| `statsPacketLoss` `statsBuffer` | none | Never populated |
| `playbackProgress` | `transportStop` 805 | Element doesn't exist, so `transportStop` throws after stopping (bug) |

**Add these IDs**: `meterBridge` (bridge root, toggles `.is-offline`), `meterClip` (clip LED button), `bridgeFile` (file-name button in bridge), `processingNotice`, `irPreviewBadge`, `filterPreviewBadge`, plus `rail-<view>` / `view-<view>` for the 5 views.

---

## Files to Change

| File | Action | Justification |
|---|---|---|
| `crates/gui/public/fonts/archivo-variable.woff2` | CREATE | Local font (CSP blocks remote fonts) |
| `crates/gui/public/fonts/OFL.txt` | CREATE | Font licence must ship with the font |
| `crates/gui/public/tokens.css` | CREATE | Design tokens + `@font-face`, the single source of truth |
| `crates/gui/public/style.css` | REWRITE | New shell, modules, controls, chain, bridge, meters |
| `crates/gui/public/index.html` | REWRITE | New IA: title bar, rail, 5 views, bridge |
| `crates/gui/public/app.js` | UPDATE | Views, meters, theming, HiDPI, honest states, bug fixes |
| `crates/gui/capabilities/default.json` | CREATE | Permissions for webview drag-drop |
| `crates/gui/tauri.conf.json` | UPDATE | `label: "main"`, `minWidth: 960`, `minHeight: 640` |
| `docs-site/src/design/design-system.md` | UPDATE | Document the evolved tokens, type and principles |
| `docs-site/src/guide/gui-quick-reference.md` | UPDATE | Views and shortcuts 1–5 |

## NOT Building
- No framework, bundler or npm dependency in the app. It stays vanilla JS with no build step (README promise; CSP `script-src 'self'`).
- No light theme.
- No new daemon endpoints and no Rust wiring of `apply_config`/`process_audio`/`initialize_renderer`. The UI shows those as unavailable instead.
- No real IR, RT60 or filter computation. These stay simulated and are labelled as such.
- No per-speaker meters (`per_speaker_db` exists but is out of scope).
- No speaker stats table population from `/speakers/{id}/stats`. The table keeps its empty state.
- No changes to daemon CORS, the CSP or the security model.

---

## Step-by-Step Tasks

### Task 1: Bundle the font and create tokens
- **ACTION**: Add Archivo variable and `tokens.css`.
- **IMPLEMENT**:
  ```bash
  SCR=/tmp/claude-1000/s/444709710811/scratchpad/fontpkg   # any empty temp dir
  mkdir -p "$SCR" && cd "$SCR" && npm pack @fontsource-variable/archivo && tar xzf *.tgz
  ls package/files | grep -E 'latin-(wdth|full)-normal'      # confirm the exact filename
  mkdir -p crates/gui/public/fonts
  cp package/files/archivo-latin-wdth-normal.woff2 crates/gui/public/fonts/archivo-variable.woff2
  cp package/LICENSE crates/gui/public/fonts/OFL.txt
  ```
  `tokens.css`:
  - `@font-face { font-family: 'Archivo'; src: url('fonts/archivo-variable.woff2') format('woff2'); font-weight: 100 900; font-stretch: 62% 125%; font-display: block; }`
  - `:root` holds every colour token from the Design System table, plus:
    - radii: `--r-control: 3px; --r-module: 6px;`
    - spacing: `--s-1:4px; --s-2:8px; --s-3:12px; --s-4:16px; --s-6:24px; --s-8:32px;`
    - type: `--t-tick:11px; --t-label:12px; --t-body:14px; --t-title:16px; --t-view:20px; --t-readout:28px;`
    - shell: `--rail-w:176px; --titlebar-h:44px; --bridge-h:88px;`
- **MIRROR**: The existing `:root` var block in `style.css:2-13`.
- **GOTCHA**: If `npm pack` names the file differently, pick the latin `normal` file that contains the `wdth` axis (`full` contains both axes and is also fine). Check that changing `font-stretch` visibly narrows the text in the preview. `font-display: block` avoids a fallback flash, which matters for canvas text in a local app.
- **VALIDATE**: `ls -l crates/gui/public/fonts/` shows the woff2 (roughly 50–150 KB) and OFL.txt.

### Task 2: Tauri config + capability
- **ACTION**: Allow webview drag-drop events and set the window floor.
- **IMPLEMENT**: In `tauri.conf.json`, add `"label": "main", "minWidth": 960, "minHeight": 640` to `app.windows[0]`. Create `crates/gui/capabilities/default.json`:
  ```json
  {
    "$schema": "../gen/schemas/desktop-schema.json",
    "identifier": "default",
    "description": "Main window",
    "windows": ["main"],
    "permissions": ["core:default", "dialog:default"]
  }
  ```
- **GOTCHA**: Custom `generate_handler!` commands stay allowed. `select_file` calls `tauri-plugin-dialog` from Rust; keep `dialog:default` anyway and smoke-test Browse. Don't touch the CSP.
- **VALIDATE**: `cargo build -p audio-ninja-gui` succeeds (`tauri-build` validates capabilities against `gen/schemas`).

### Task 3: Rewrite `index.html` (new IA)
- **ACTION**: Replace the body structure. Keep `<script src="app.js"></script>`, and add `<link rel="stylesheet" href="tokens.css">` before `style.css`. Title: `Audio Ninja`.
- **IMPLEMENT**:
  - `<div class="app">` grid containing `<header class="titlebar" title="Audio Ninja v0.1.0">`:
    - logo `<img>` at 24px, alt `""` since the text sits next to it
    - "Audio Ninja"
    - `<span id="statusSampleRate">`
    - `Up <span id="statusUptime">—</span>`
    - `.conn` containing `#connDot` (class `conn-dot conn-offline`) + `#connText`
    - a visually hidden `<span id="statusDaemon" class="sr-only">` (JS writes "Connected (v…)" there)
  - `<nav class="rail" role="tablist" aria-orientation="vertical" aria-label="Views">` holds 5 buttons of the form `<button class="rail-btn" role="tab" id="rail-monitor" data-view="monitor" aria-controls="view-monitor" aria-selected="true">Monitor <kbd>1</kbd></button>`: sources 2, processing 3 ("Processing"), speakers 4, calibration 5. Inactive buttons get `tabindex="-1"` (roving tabindex) and `aria-selected="false"`.
  - `<main class="workspace">` holds 5 `<section class="view" id="view-<name>" role="tabpanel" aria-labelledby="rail-<name>">`. Each has a `<header class="view-head"><h1 class="view-title">…</h1>[view actions]</header>`, then `<div class="view-grid">` of `<section class="module span-N">` blocks, each with `<h2 class="module-title">`.
  - **Monitor**:
    - "Engine" `span-5`: readouts `#statusSpeakers` ("speakers online"), `#statLatency` ("average latency"), `#statCpu`, `#statMemory`, `#statBandwidth`, `#statusTransport`, in a `<dl class="readouts">`
    - "Speaker sync" `span-7`: `.canvas-wrap.square` > `<canvas id="syncCanvas" aria-label="Speaker sync error by speaker">`, plus `#syncOverall` and `#syncMaxDrift`
    - "Latency" `span-12`: `#latencyCanvas`
    - "Network" `span-12`: `#bandwidthCanvas`, `#netSent #netReceived #netSyncError`
    - "Speakers" `span-12`: table, columns Speaker / Status / Latency / Jitter / Packets sent / Packet loss / Buffer, body `#speakerStatsBody` with the empty-state row: "No speakers on the network yet. They appear here once they announce themselves to the daemon."
  - **Sources**: the view header holds `#refreshDevicesBtn` "Refresh devices".
    - "Playback source" `span-12`: `#audioFile` (readonly, placeholder "No file chosen") + `#selectFileBtn` "Choose file…", "Loaded: `#currentFile`", `#transportMode`, `#transportModeHelp`
    - "Input" `span-6`: `#inputDevice`, `#inputSource`, a `<dl class="device-info">` with `#inputChannels #inputSampleRate #inputType`, and a status row with `#inputAvailability` + `#inputStatus`
    - "Output" `span-6`: the same pattern with `#outputDevice`, `#outputChannels #outputSampleRate #outputType #outputIsDefault`, `#outputAvailability`, `#outputStatus`
    - Option text is unchanged.
  - **Processing**:
    - `<ol class="chain">` with 4 `<li class="chain-stage">`:
      - DRC: `#drcPreset`, `#drcInfo`
      - Loudness: `#loudnessTarget`, `#loudnessInfo`
      - Headroom: sliders + value spans, with a status line "Always on"
      - Binaural: `#binauralEnabled` switch with label "Render binaural for headphones", then `#binauralControls` (class `hidden` toggled by JS) holding the profile select, sliders, help text, and the existing SVG with `fill`/`stroke` literals replaced by classes `.viz-head .viz-ear .viz-axis` and `#soundSource` given class `.viz-source`
    - Then `<p id="processingNotice" class="notice" role="status">The engine doesn't accept processing settings yet. Your changes are saved on this computer and will apply once it does.</p>`.
    - Footer: `#resetBtn` "Reset to defaults" (`.btn`), then `#applyConfigBtn` "Apply to engine" (`.btn btn-primary`, `disabled`, `aria-describedby="processingNotice"`).
  - **Speakers**:
    - "Layout" `span-7`: `#layoutPreset`, `.canvas-wrap.square` > `<canvas id="layoutCanvas" tabindex="0" aria-label="Speaker layout. Use left and right arrows to rotate the selected speaker, brackets to select another.">`, legend (Ear level / Height / LFE swatches), `<p class="sr-only" id="layoutAnnounce" aria-live="polite"></p>`
    - "Summary" `span-5`: readouts `#layoutSpeakerCount #layoutName #layoutLFE #layoutHeight`, buttons `#applyLayoutBtn` "Apply layout" (primary) and `#testVBAPBtn` "Play test signal"
    - "Positions" `span-12`: table, columns Name / Azimuth / Elevation / Distance / Role, body `#speakerTableBody`
  - **Calibration**:
    - "Sweep" `span-6`: `#sweepType`, `#sweepStartFreq`, `#sweepEndFreq`, `#sweepDuration`, `#sweepDurationValue`
    - "Measurement" `span-6`: `#calMicDevice`, `#calTargetCurve`, `#calStatus`, `<div class="progress"><div id="calProgress" class="progress-fill"></div></div>`, `#calProgressText`, buttons `#startCalBtn` "Start measurement" (primary), `#stopCalBtn` "Stop" (`btn-danger`, disabled), `#applyCalBtn` "Apply filters" (disabled)
    - "Impulse response" `span-12`: `.canvas-wrap` > `#irCanvas` + `<span id="irPreviewBadge" class="badge" hidden>Simulated preview</span>`, readouts `#irDelay #irRT60 #irMeasurements`
    - "Filter" `span-12`: `#filterType #filterTaps #filterTapsValue #exportFormat`, `.canvas-wrap` > `#filterCanvas` + `#filterPreviewBadge`, buttons `#designFilterBtn` "Design filter", `#exportFilterBtn` "Export config" (both disabled initially)
  - `<footer class="bridge" id="meterBridge">`:
    - `.transport`: `#playBtn` (`aria-label="Play (Space)"`), `#pauseBtn` (`aria-label="Pause (Space)"`), `#stopBtn` (`aria-label="Stop (Esc)"`), each holding an inline SVG icon (`aria-hidden="true"`, `fill="currentColor"`). No Unicode glyph text.
    - `.track`: `<button id="bridgeFile" class="bridge-file" title="Choose a file">No file loaded</button>`, `#playbackMode` badge, `#playbackState` (LED text), `#playbackSampleRate`.
    - `.seek`: `#playbackPosition`, `#seekSlider` (`min=0 max=1000 value=0 aria-label="Seek"`), `#playbackDuration`.
    - `.meters`: 4 rows of the form `<div class="meter" data-channel="inputL"><span class="meter-label">In L</span><div class="meter-track"><div class="meter-fill" id="meterInputL"></div><div class="meter-peak"></div></div><output class="meter-db" id="meterInputLDb">—</output></div>`. Use labels "In L", "R", "Out L", "R" to echo console strips; give each row an `aria-label` with the full channel name. Add a `.meter-scale` row with ticks −60 −40 −30 −20 −12 −6 −3 0, absolutely positioned at `dbToPct` percentages (Task 8 formula), and `<button id="meterClip" class="clip-led" aria-pressed="false" aria-label="Clip indicator, click to reset">Clip</button>`.
  - Remove the old `<footer>` (version goes into the title bar tooltip) and the Results panel.
- **MIRROR**: The existing ARIA tab attributes (`index.html:24-31`).
- **GOTCHA**: No inline `style=""` attributes (the old `style="margin-top:15px"` caused inconsistent spacing). Every ID in "Keep" must appear exactly once; the ID script in Testing checks this. Don't put `width`/`height` attributes on canvases; CSS sizes them.
- **VALIDATE**: `npx --yes html-validate crates/gui/public/index.html` shows 0 errors. The ID contract script prints nothing.

### Task 4: Rewrite `style.css`
- **ACTION**: Replace the file. Order: reset → base → shell grid → titlebar → rail → views/modules → controls → chain → tables → canvases → bridge/meters → toasts/overlay → utilities → media queries → reduced motion.
- **IMPLEMENT (key rules)**:
  - Base: `body { margin:0; font: 400 var(--t-body)/1.5 'Archivo', system-ui, sans-serif; font-stretch: 100%; background: var(--bed); color: var(--ink); }`. `.sr-only` is the standard visually-hidden utility. `[hidden] { display:none !important; }`.
  - Shell: `.app { display:grid; grid-template-rows: var(--titlebar-h) 1fr var(--bridge-h); grid-template-columns: var(--rail-w) 1fr; grid-template-areas: "title title" "rail work" "bridge bridge"; height:100vh; }`. `.workspace { grid-area: work; overflow:auto; padding: var(--s-6) var(--s-8); }`.
  - Title bar: `--bed` background, 1px `--seam` bottom border, flex, 16px gap, title 14px weight 600. Right cluster (`margin-left:auto`) uses `--ink-muted` with tabular-nums. `.conn-dot` is 8px: online `--meter-safe`, retry `--meter-hot`, offline `--meter-clip`. No pulse animation.
  - Rail: `--bed` background, 1px `--seam` right border, padding `--s-3 0`. `.rail-btn` is a full-width flex row with `justify-content:space-between`, 36px tall, padding `0 var(--s-4)`, transparent background, `--ink-muted` text, weight 500. `kbd` is unstyled `font: inherit; font-stretch:75%; font-size: var(--t-label)`. `.rail-btn:hover { color: var(--ink); }`. `.rail-btn.is-active { color: var(--ink); background: var(--plate); box-shadow: inset 3px 0 var(--signal); }`.
  - Views: `.view { display:none } .view.is-active { display:block }`. **No animation.** `.view-head` is a flex row with `align-items: baseline`, actions on the right, `margin-bottom: var(--s-4)`. `.view-title { font-size: var(--t-view); font-weight:700; font-stretch:112%; margin:0; }`.
  - Modules: `.view-grid { display:grid; grid-template-columns: repeat(12, minmax(0,1fr)); gap: var(--s-4); }`, with `.span-5 { grid-column: span 5 }`, plus `.span-6`, `.span-7` and `.span-12`. `.module { background: var(--plate); border:1px solid var(--seam); border-radius: var(--r-module); padding: var(--s-4) var(--s-6) var(--s-6); }`. **No `:hover` rule, no margin.** `.module-title { font-size: var(--t-title); font-weight:600; margin: 0 0 var(--s-4); }`, with no border-bottom.
  - Fields: `.field { display:grid; gap: var(--s-1); margin-bottom: var(--s-4); }`. `.field-label { font-size: var(--t-label); font-weight:500; font-stretch:80%; color: var(--ink-muted); }`. `.help { font-size: var(--t-label); color: var(--ink-muted); max-width:64ch; }`.
  - Readouts: `dl.readouts { display:grid; grid-template-columns: repeat(auto-fill, minmax(140px,1fr)); gap: var(--s-4) var(--s-6); margin:0; }`, with `dt` as `.field-label` style and `dd { margin:0; font-size: var(--t-readout); font-weight:600; font-stretch:87.5%; font-variant-numeric: tabular-nums; line-height:1; }`. `.device-info` uses the same `dl` styling at body size (`dd { font-size: var(--t-body); }`).
  - Buttons:
    - `.btn`: `--plate-raised` background, `--ink` text, 1px `--seam` border, `--r-control` radius, 32px height, `0 14px` padding, weight 600, `font: inherit`.
    - `.btn:hover:not(:disabled) { background:#352E29; }`
    - `.btn-primary { background: var(--signal); color: var(--bed); border-color: transparent; }` with hover `--ember`.
    - `.btn-danger { background: transparent; color: var(--meter-clip); border-color: var(--meter-clip); }`
    - `.btn:disabled { opacity:.45; cursor:not-allowed; }`
    - Keep the `.btn.loading` spinner (from the old style.css:430-454), recoloured to `currentColor`.
    - **No transform, ripple, shadow or uppercase.**
  - Inputs/selects: `width:100%; height:32px; padding:0 var(--s-3); background: var(--plate-raised); color: var(--ink); border:1px solid var(--seam); border-radius: var(--r-control); font: inherit;`. For selects, use `appearance:none` + a chevron as a `background-image` SVG data URI (allowed by `img-src data:`), filled with `%23A39A90`.
  - Range: `accent-color: var(--signal)`, 4px `--seam` track via `::-webkit-slider-runnable-track`, 14px `--ink` thumb, and `::-moz-range-*` equivalents. Values beside sliders: `.slider-row { display:grid; grid-template-columns: 1fr 56px; gap: var(--s-3); align-items:center; }` with the value right-aligned and in tabular-nums.
  - Switch (`#binauralEnabled`): `appearance:none; width:32px; height:18px; border-radius:9px; background: var(--seam); position:relative;`, with a `::before` 14px knob in `--ink-muted` that moves to `left:16px` and turns `--bed` on `:checked`, while the track turns `--signal`. It's still a native checkbox, so the label `for` and keyboard behaviour keep working.
  - Chain:
    - `.chain { list-style:none; margin:0 0 var(--s-4); padding:0; display:grid; grid-template-columns: repeat(4, minmax(0,1fr)); gap: var(--s-4); counter-reset: stage; }`
    - `.chain-stage` uses the module styling, plus `position:relative`
    - `.chain-stage::before { counter-increment: stage; content: counter(stage); display:inline-grid; place-items:center; width:20px; height:20px; border:1px solid var(--seam); border-radius:50%; font-size: var(--t-label); color: var(--ink-muted); margin-bottom: var(--s-2); }`
    - Connector: `.chain-stage + .chain-stage::after { content:''; position:absolute; top:30px; left:calc(-1 * var(--s-4)); width: var(--s-4); height:1px; background: var(--seam); }`
    - Below 1100px: 2 columns, connector hidden. Below 640px: 1 column.
  - Status LEDs: `.status-on::before, .status-off::before { content:''; display:inline-block; width:8px; height:8px; border-radius:50%; margin-right:6px; vertical-align:middle; }`, with on = `--meter-safe` and off = `--seam`. `.is-playing::before { background: var(--signal); }`. `.io-availability.available` uses `--meter-safe` and `.unavailable` uses `--meter-clip`.
  - `.notice { max-width:64ch; border-left:2px solid var(--meter-hot); padding: var(--s-2) var(--s-3); color: var(--ink-muted); margin: 0 0 var(--s-4); }`.
  - `.badge { position:absolute; top: var(--s-2); right: var(--s-2); font-size: var(--t-tick); font-stretch:80%; border:1px solid var(--meter-hot); color: var(--meter-hot); border-radius:2px; padding:1px 6px; background: var(--bed); }`.
  - Tables: `width:100%; border-collapse:collapse;`, `th` uses `.field-label` style, left-aligned, no uppercase, `border-bottom:1px solid var(--seam)`. `td` has `padding: var(--s-2) var(--s-3)` and `border-bottom:1px solid var(--seam)`. Numeric cells use `.num { text-align:right; font-variant-numeric: tabular-nums; }`. `tr:hover td { background: var(--plate-raised); }`. The empty row uses `--ink-muted`, is centred, with `padding: var(--s-6)`. `.role-chip` is a 2px-radius pill with a 6px swatch dot (height / LFE / ear level colours).
  - Canvases: `.canvas-wrap { position:relative; }`, `.canvas-wrap canvas { display:block; width:100%; height:220px; background: var(--bed); border:1px solid var(--seam); border-radius: var(--r-control); }`, `.canvas-wrap.square canvas { height:auto; aspect-ratio:1; max-width:440px; margin-inline:auto; }`.
  - Progress: `.progress { height:6px; background: var(--bed); border:1px solid var(--seam); } .progress-fill { height:100%; width:0; background: var(--ink); }`. Calibration progress is not orange because it isn't signal.
  - **Bridge**:
    - `.bridge { grid-area: bridge; background: var(--plate-raised); border-top:1px solid var(--seam); display:grid; grid-template-columns: auto minmax(180px,1fr) minmax(220px,1.4fr) minmax(340px,1.6fr); gap: var(--s-6); align-items:center; padding: 0 var(--s-6); }`
    - Transport buttons: 36×36 `.btn` with a 16px SVG. `#playBtn.is-active { background: var(--signal); color: var(--bed); }`
    - `.bridge-file` is a text button: no background, `--ink`, weight 600, `max-width:100%`, `overflow:hidden; text-overflow:ellipsis; white-space:nowrap`
    - `.bridge.is-offline .meters, .bridge.is-offline .seek { opacity:.4; }`
  - **Meters (the bold element)**: use `clip-path` so the colour zones never squash:
    ```css
    .meters { display:grid; grid-template-columns: 1fr auto; column-gap: var(--s-3); align-items:center; }
    .meter { display:grid; grid-template-columns: 36px 1fr 44px; align-items:center; gap: var(--s-2); height:13px; }
    .meter-label { font-size: var(--t-tick); font-stretch:75%; color: var(--ink-muted); text-align:right; }
    .meter-track { position:relative; height:7px; background: var(--bed); }
    .meter-fill { position:absolute; inset:0;
      background: linear-gradient(90deg, var(--meter-safe) 0 70%, var(--meter-hot) 70% 90%, var(--meter-clip) 90% 100%);
      clip-path: inset(0 calc(100% - var(--level, 0%)) 0 0);
      -webkit-mask: repeating-linear-gradient(90deg, #000 0 3px, transparent 3px 4px);
              mask: repeating-linear-gradient(90deg, #000 0 3px, transparent 3px 4px); }
    .meter-peak { position:absolute; top:-1px; bottom:-1px; width:2px; left:0; background: var(--ember); }
    .meter-db { text-align:right; font-size: var(--t-tick); font-stretch:75%; font-variant-numeric: tabular-nums; }
    .meter-scale { position:relative; height:12px; margin-left: calc(36px + var(--s-2)); margin-right: calc(44px + var(--s-2)); font-size:10px; font-stretch:75%; color: var(--ink-muted); }
    .meter-scale span { position:absolute; transform: translateX(-50%); }
    .clip-led { grid-row: 1 / span 4; width:28px; height:14px; border-radius:2px; border:1px solid var(--seam); background: var(--bed); font-size:0; }
    .clip-led[aria-pressed="true"] { background: var(--meter-clip); border-color: var(--meter-clip); }
    ```
    The zone stops follow from the linear-in-dB mapping −60…0: −18 dB = 70%, −6 dB = 90%.
  - Toasts: `.toast-container { position:fixed; right: var(--s-4); bottom: calc(var(--bridge-h) + var(--s-4)); display:flex; flex-direction:column; gap: var(--s-2); z-index:20; }`. `.toast` has a `--plate-raised` background, 1px `--seam` border, a 2px left border by type (success `--meter-safe`, error `--meter-clip`, warning `--meter-hot`, info `--tone-height`), `--ink` text, `max-width:360px`, and a 120ms opacity-only fade-in. **No gradients.**
  - Drop overlay: see Task 10.
  - Focus: `:focus-visible { outline:2px solid var(--ember); outline-offset:2px; }`, including canvas and rail.
  - `@media (max-width:900px)`: `.app { grid-template-rows: var(--titlebar-h) auto 1fr auto; grid-template-columns: 1fr; grid-template-areas: "title" "rail" "work" "bridge"; }`. The rail becomes a flex row with `overflow-x:auto` and `border-right:0; border-bottom:1px solid var(--seam)`, and the active indicator becomes `box-shadow: inset 0 -3px var(--signal)`. The bridge becomes `grid-template-columns: auto 1fr; grid-template-rows: auto auto; padding: var(--s-3) var(--s-4);` with `.seek` spanning the second column and `.meters` spanning both columns in row 2. `.span-5, .span-6, .span-7 { grid-column: span 12; }`.
  - `@media (max-width:640px)`: `kbd` is hidden, `.workspace` padding is `var(--s-4)`, and the chain is 1 column.
  - `@media (prefers-reduced-motion: reduce) { *, *::before, *::after { transition:none !important; animation:none !important; } }`.
- **MIRROR**: Section-comment headers like `/* ===== Tab Navigation ===== */` (style.css:456).
- **GOTCHA**: Specificity. Use component classes only, with no element selectors inside components (the old `.control-group span:not(.label)` coloured every span amber). Spacing between modules comes only from grid `gap`, never module margins (the old `.panel { margin-bottom }` + grid gap doubled up). Classes JS toggles that must still exist: `status-on`, `status-off`, `hidden` (on `#binauralControls`, so define `.hidden { display:none; }`), `loading`, `conn-dot conn-online|conn-retry|conn-offline`, `io-availability available|unavailable`, `toast toast-success|error|warning|info`, `drop-overlay active`, plus the new `is-active`, `is-offline`, `is-playing`.
- **VALIDATE**: `grep -nE "uppercase|Monaco|translateY\(-|rgba\(0, ?0, ?0" crates/gui/public/style.css` returns nothing. Visual check happens in Task 12.

### Task 5: app.js — Tauri guard, daemon helper, quieter feedback
- **ACTION**: Make the page run in a plain browser for preview, make errors honest, and cut toast noise.
- **IMPLEMENT**:
  - Line 2: `const { invoke } = window.__TAURI__?.core ?? { invoke: async (cmd) => { throw new Error(cmd + ' needs the desktop app'); } };`
  - Add `daemonPost(path, body)` (see ERROR_HANDLING) and use it in `selectInputDevice`, `selectOutputDevice`, `loadAudioFile`, `setTransportMode`, `transportPlay/Pause/Stop`, `seekToPosition` (keep its silent catch), `applyLayout`, `startCalibration`, `applyCalibration`. In `transportPlay/Pause/Stop`, set `appState.playback_state` only after success. `selectAudioFile`'s `prompt()` fallback should stay but only run when `window.__TAURI__` is missing (browser preview).
  - `showResult(message, type = 'success', { silent = false } = {})`: delete the `resultsContent` branch and call `showToast` unless `silent && type !== 'error'`.
  - Make `loadDevices({ userInitiated = false } = {})` pass `{ silent: !userInitiated }`. The refresh button calls `loadDevices({ userInitiated: true })`.
  - Delete `initializeRenderer()` and its call at line 67 (unregistered command, error toast on every launch). Delete `processAudio()`, its listener (279) and `updateStatusDisplay()`.
  - Keep `applyConfiguration` (the button is disabled in HTML) and add above it: `// Enabled once the GUI registers an apply_config command (crates/gui/src/main.rs).`
  - Call `saveState()` at the end of every config input listener (225–276). Today config only persists on tab change and device selection.
  - `transportStop`: delete line 805 (`playbackProgress`) and set `document.getElementById('seekSlider').value = 0`.
- **GOTCHA**: `fetch` only rejects on network failure; 4xx/5xx resolve. That's why `daemonPost` throws on `!res.ok`. `calibration/start` returning 202 counts as `ok`.
- **VALIDATE**: `node --check crates/gui/public/app.js`. `grep -nE "resultsContent|processAudio|initialize_renderer|playbackProgress|updateStatusDisplay" crates/gui/public/app.js` returns nothing.

### Task 6: app.js — view navigation and state migration
- **ACTION**: Replace the tab model with views.
- **IMPLEMENT**:
  ```js
  const VIEWS = ['monitor', 'sources', 'processing', 'speakers', 'calibration'];
  const LEGACY_TAB_TO_VIEW = { status: 'monitor', stats: 'monitor', config: 'processing', io: 'sources', transport: 'sources', layout: 'speakers', calibration: 'calibration' };
  let currentView = 'monitor';

  function showView(name, { focus = false } = {}) {
      if (!VIEWS.includes(name)) name = 'monitor';
      currentView = name;
      document.querySelectorAll('.rail-btn').forEach(b => {
          const on = b.dataset.view === name;
          b.classList.toggle('is-active', on);
          b.setAttribute('aria-selected', String(on));
          b.tabIndex = on ? 0 : -1;
          if (on && focus) b.focus();
      });
      document.querySelectorAll('.view').forEach(v => v.classList.toggle('is-active', v.id === 'view-' + name));
      redrawCanvasesIn(name);   // Task 7: canvases in hidden views have 0 size
      saveState();
  }
  ```
  - `setupViewNavigation()` replaces `setupTabNavigation()`: a click on `.rail-btn` calls `showView(btn.dataset.view)`. On the rail, `keydown` maps ArrowDown/ArrowRight to next, ArrowUp/ArrowLeft to previous and Home/End to first/last, wrapping, with `{ focus: true }`, and calls `preventDefault()`.
  - `saveState`: replace `activeTab` with `activeView: currentView`.
  - Split `loadState()` into `loadState()` (reads localStorage into `appState` and a module-level `restored` object, touching no DOM) and `applyRestoredState()` (after `setupEventListeners()`):
    ```js
    showView(restored.activeView || LEGACY_TAB_TO_VIEW[restored.activeTab] || 'monitor');
    if (restored.transportMode) document.getElementById('transportMode').value = restored.transportMode;
    if (restored.layoutPreset) document.getElementById('layoutPreset').value = restored.layoutPreset;
    ```
    Delete all `setTimeout` restores.
  - Init (lines 61–78) becomes: `loadState(); setupViewNavigation(); setupEventListeners(); setupKeyboardShortcuts(); setupDragDrop(); setupLayoutCanvasDrag(); setupMeterBridge(); applyRestoredState(); updateUIFromState(); loadDevices(); document.fonts.ready.then(() => { readTheme(); redrawCanvasesIn(currentView); }); startStatusPolling(); checkDaemonConnection(); requestAnimationFrame(renderMeters);`
  - Keyboard shortcuts (82–112):
    - `'1'…'5'` → `showView(VIEWS[+e.key - 1])` (no ctrl/meta). Remove `'6'` and `'7'`.
    - Space toggles play/pause **only** when the focused element is not interactive: `if (e.key === ' ' && e.target.closest('button, a, input, select, textarea, [contenteditable], canvas')) return;`. This keeps Space-on-button behaving as a click without also toggling playback.
    - Keep Escape → stop, and Ctrl/⌘+O → `selectAudioFile()`.
- **GOTCHA**: The old guard only skipped INPUT/SELECT/TEXTAREA, so with a focused button Space both clicked it and toggled playback. The layout canvas uses arrow and bracket keys itself (Task 7), so the global handler must ignore events coming from the canvas.
- **VALIDATE**: In the preview, keys 1–5 switch views and arrows move within the rail. A reload keeps the view. `localStorage.audioNinjaState='{"activeTab":"io"}'` followed by a reload opens Sources.

### Task 7: app.js — theme bridge, HiDPI canvases, consolidated layout drawing
- **ACTION**: All canvases read colours and fonts from CSS tokens and render sharply.
- **IMPLEMENT**:
  ```js
  let THEME = null;
  function readTheme() {
      const s = getComputedStyle(document.documentElement);
      const v = (n) => s.getPropertyValue(n).trim();
      THEME = { bed: v('--bed'), plate: v('--plate'), seam: v('--seam'), ink: v('--ink'), muted: v('--ink-muted'),
                signal: v('--signal'), ember: v('--ember'), safe: v('--meter-safe'), hot: v('--meter-hot'), clip: v('--meter-clip'),
                height: v('--tone-height'), lfe: v('--tone-lfe'),
                font: (px, weight = 500) => `${weight} semi-condensed ${px}px Archivo, sans-serif` };
  }
  function fitCanvas(id) {
      if (!THEME) return null;                                  // fonts/theme not ready yet
      const c = document.getElementById(id); if (!c) return null;
      const r = c.getBoundingClientRect(); if (r.width === 0 || r.height === 0) return null;  // hidden view
      const dpr = window.devicePixelRatio || 1;
      const W = Math.round(r.width * dpr), H = Math.round(r.height * dpr);
      if (c.width !== W || c.height !== H) { c.width = W; c.height = H; }
      const ctx = c.getContext('2d'); ctx.setTransform(dpr, 0, 0, dpr, 0, 0); ctx.clearRect(0, 0, r.width, r.height);
      return { ctx, w: r.width, h: r.height };
  }
  function redrawCanvasesIn(view) {
      if (view === 'monitor') { drawSyncCanvas(appState.lastSync || {}); drawLatencyCanvas(); drawBandwidthCanvas(); }
      else if (view === 'speakers') { drawLayout(layoutDragState.speakers || LAYOUT_PRESETS[layoutDragState.presetKey].speakers, layoutDragState.presetKey, layoutDragState.speakerIdx); }
      else if (view === 'calibration') { drawIRCanvas(appState.irHasData); drawFilterCanvas(appState.filterHasData); }
  }
  ```
  - Store last data: `updateSyncViz` sets `appState.lastSync = data`. `pollCalibrationProgress`, on completion, sets `appState.irHasData = true`. `designFilter` sets `appState.filterHasData = true`. Add one `ResizeObserver` on `.workspace` that calls `redrawCanvasesIn(currentView)`, throttled with `requestAnimationFrame`.
  - The pollers (`updateNetworkStats`, `updateLatencyStats`, `updateSyncViz`) keep calling their draw functions. They no-op when the Monitor view is hidden, because `fitCanvas` returns null.
  - Replace every `ctx.font = '…px sans-serif'` with `ctx.font = THEME.font(px)` (bold → `THEME.font(px, 700)`). The `semi-condensed` keyword is used because canvas `font` parsing of percentage stretch is unreliable across engines.
  - Colour mapping (replace every literal):
    - grid `rgba(230,81,0,0.15)` → `THEME.seam`
    - zero line `rgba(255,140,0,0.3)` → `THEME.muted` at `globalAlpha = .5` (reset to 1 afterwards)
    - labels / empty text `rgba(255,213,128,*)` → `THEME.muted`
    - IR trace → `THEME.ink`
    - filter curve → `THEME.signal`
    - latency line → `THEME.ink`
    - bandwidth line → `THEME.height`
    - sync rings: fill `THEME.clip/hot/safe` at `globalAlpha .12`, stroke at `.35`
    - sync dots → `THEME.safe/hot/clip` with `THEME.bed` 1.5px stroke; centre listener → `THEME.ink`
  - Rename empty-state copy:
    - IR: "No measurement yet. Run a sweep to see the impulse response."
    - Filter: "No filter yet. Run a measurement, then design a filter."
    - Latency: "Latency appears once speakers are connected."
    - Bandwidth: "Bandwidth appears while audio is streaming."
    - Sync: "No speakers connected"
  - **Layout**: merge `drawLayoutCanvas` (863–973) and `drawLayoutCanvasCustom` (1097–1178) into `drawLayout(speakers, presetKey, selectedIdx = -1)`.
    - Keep `function drawLayoutCanvas(key) { layoutDragState.presetKey = key; layoutDragState.speakers = null; drawLayout(LAYOUT_PRESETS[key].speakers, key); }` because the preset listener and restore call it.
    - Geometry is unchanged (`radius = min(w,h)*0.38`, ear-level ring at `radius*0.85`, LFE at `radius*0.3`, `azRad = (az - 90)°`).
    - Room circle and ring in `THEME.seam`. Listener head `THEME.muted`.
    - Speakers are 13px radius: ear-level fill `THEME.ink` with `THEME.bed` label, height `THEME.height` with `THEME.bed` label, LFE `THEME.lfe` with `THEME.bed` label. The selected speaker is drawn in `THEME.signal` with a 2px `THEME.ember` ring.
    - Labels use `THEME.font(speakers.length > 12 ? 10 : 11, 700)`.
    - Table rows are built with `createElement` + `textContent`, not `innerHTML`. Numbers go in `.num` cells, and the Role cell gets a `.role-chip role-ear|role-height|role-lfe`.
    - Readouts: `#layoutSpeakerCount`, `#layoutName` (preset name or "Custom"), and `#layoutLFE`/`#layoutHeight` via `setStatusIndicator(id, bool, 'Yes', 'No')`.
  - **Drag hit-testing** (999–1094), since drawing is now in CSS px:
    - Every `(e.clientX - rect.left) * (canvas.width / rect.width)` becomes `e.clientX - rect.left` (same for Y)
    - `canvas.width / 2` → `rect.width / 2`
    - `Math.min(canvas.width, canvas.height)` → `Math.min(rect.width, rect.height)`
    - Hit radius stays 15/20 px (now CSS px)
    - Use pointer events (`pointerdown/pointermove/pointerup/pointercancel`) + `canvas.setPointerCapture(e.pointerId)` so drags continue outside the canvas
    - Redraw through `drawLayout(layoutDragState.speakers, key, idx)`
  - **Keyboard on canvas** (`tabindex="0"`): `[` / `]` select the previous/next speaker (`layoutDragState.speakerIdx`), and ←/→ rotate it by −5°/+5° (wrap into −180…180). On each change, copy the speakers into `layoutDragState.speakers`, redraw, persist like `mouseup`, and write "`L` at −30°" into `#layoutAnnounce`. Call `e.preventDefault()` and `e.stopPropagation()`.
- **GOTCHA**: Canvases in `display:none` views have a 0×0 rect, so `fitCanvas` returns null by design and `showView` repaints. The old drag math used canvas-pixel space and **breaks silently** if any one conversion is missed, because the hit radius is compared in that space. Grep for `canvas.width` afterwards; it should only appear inside `fitCanvas`.
- **VALIDATE**: On a 2× display (or Playwright with `deviceScaleFactor: 2`) canvas text is crisp. Dragging the 5.1 "L" speaker follows the pointer and the table updates. `grep -nE "rgba\(|'#[0-9A-Fa-f]{3,6}'" crates/gui/public/app.js` returns nothing. `grep -n "canvas.width" crates/gui/public/app.js` only matches inside `fitCanvas`.

### Task 8: app.js — meter bridge
- **ACTION**: dB-scaled meters with ballistics, peak hold and clip latch. Global and honest when offline.
- **IMPLEMENT**:
  ```js
  // ===== Meter Bridge =====
  const METER_FLOOR_DB = -60;
  const METER_RELEASE_DB_PER_S = 20;
  const PEAK_HOLD_MS = 1500;
  const METER_IDS = { inputL: 'meterInputL', inputR: 'meterInputR', outputL: 'meterOutputL', outputR: 'meterOutputR' };
  const meters = {};
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
  let lastMeterFrame = 0;

  function dbToPct(db) {
      if (!Number.isFinite(db) || db <= METER_FLOOR_DB) return 0;
      return Math.min(100, (1 - db / METER_FLOOR_DB) * 100);
  }
  function setMeterTarget(key, db) {
      (meters[key] ??= { target: -Infinity, shown: -Infinity, peak: -Infinity, peakAt: 0 }).target = db;
  }
  function renderMeters(now) {
      const dt = lastMeterFrame ? (now - lastMeterFrame) / 1000 : 0; lastMeterFrame = now;
      for (const [key, fillId] of Object.entries(METER_IDS)) {
          const m = meters[key]; const fill = document.getElementById(fillId);
          if (!m || !fill) continue;
          if (reduceMotion.matches || m.target >= m.shown || !Number.isFinite(m.shown)) m.shown = m.target;
          else m.shown = Math.max(m.target, m.shown - METER_RELEASE_DB_PER_S * dt);
          if (m.shown >= m.peak || now - m.peakAt > PEAK_HOLD_MS) { m.peak = m.shown; m.peakAt = now; }
          fill.style.setProperty('--level', dbToPct(m.shown) + '%');
          const peakEl = fill.nextElementSibling; if (peakEl) peakEl.style.left = dbToPct(m.peak) + '%';
          const out = document.getElementById(fillId + 'Db');
          if (out) out.textContent = Number.isFinite(m.shown) && m.shown > METER_FLOOR_DB ? m.shown.toFixed(1) : '—';
      }
      requestAnimationFrame(renderMeters);
  }
  function silenceMeters() { Object.keys(METER_IDS).forEach(k => setMeterTarget(k, -Infinity)); }
  function setupMeterBridge() {
      silenceMeters();
      document.getElementById('meterClip').addEventListener('click', (e) => e.currentTarget.setAttribute('aria-pressed', 'false'));
      document.getElementById('bridgeFile').addEventListener('click', selectAudioFile);
      // ticks
      const scale = document.querySelector('.meter-scale');
      if (scale) scale.querySelectorAll('[data-db]').forEach(t => { t.style.left = dbToPct(+t.dataset.db) + '%'; });
  }
  ```
  In Task 3, write the scale ticks as `<span data-db="-60">−60</span>`… so JS positions them from the same formula. That is the one allowed runtime `style` write besides `--level`.
  - `updateAudioLevels()`: call `setMeterTarget('inputL', data.input_db_left)` and the other three channels, using raw dB (delete `toLinear` and the simulation fallback). If `data.clipping`, set `#meterClip` `aria-pressed="true"`. On failure, call `silenceMeters()`.
  - Polling (`startStatusPolling`, 1603–1629):
    - remove the `updateMeters` interval
    - remove `updateAudioLevels()` from the `Promise.allSettled` list in `updateStats()`
    - add `setInterval(() => { if (appState.daemon_connected && appState.playback_state === 'playing') updateAudioLevels(); }, 100);`
    - in `transportPause` and `transportStop` success, call `updateAudioLevels()` once so meters settle to the daemon's −60
  - **Delete `updateMeters()`, `updateMetersSimulated()` and `setMeter()`.**
  - Offline: in `checkDaemonConnection`, the catch branch runs `silenceMeters(); meterBridge.classList.add('is-offline')` and success removes `is-offline`.
  - Bridge state: `loadAudioFile` success sets `#bridgeFile.textContent` to the basename and `title` to the full path (plus `#currentFile`). `updatePlaybackStatus` toggles `#playBtn.classList` `is-active` and `#playbackState.classList` `is-playing` when `state === 'Playing'`. It also syncs `appState.playback_state` from the server (`'Playing'` → `'playing'`, `'Paused'` → `'paused'`, otherwise `'idle'`), so polling reflects what the daemon actually reports.
- **GOTCHA**: The daemon returns `-60.0` when stopped, which maps to 0% and shows `—` (correct). State strings are Debug-formatted enums (`'Playing'`, `'Paused'`, `'Stopped'`), so compare them as the existing code does. `??=` needs a modern engine; WebKitGTK 2.40+ / WebView2 / WKWebView all support it.
- **VALIDATE**: With the daemon running, a file loaded and Space pressed, the meters move at ~10 Hz with smooth release, the peak tick holds ~1.5s, and the readouts look like `-12.3`. After stopping they fall to `—`. After killing the daemon the bridge dims and nothing moves. `grep -nE "updateMetersSimulated|setMeter\(|toLinear" crates/gui/public/app.js` returns nothing.

### Task 9: app.js — honest calibration and connection states
- **ACTION**: Stop presenting simulated data as measurements, and make connection status informative.
- **IMPLEMENT**:
  - `drawIRCanvas(true)` / `drawFilterCanvas(true)`: keep the simulated traces, but un-hide `#irPreviewBadge` / `#filterPreviewBadge` when `hasData`. In `drawIRCanvas`, replace the hard-coded `'2.3 ms'` / `'0.42 s'` with `'—'` and set `title="Not measured by the engine yet"` on `#irDelay` and `#irRT60`.
  - `exportFilter()`: call `showResult("Export isn't available yet. The engine doesn't produce filter files.", 'warning')`. In `designFilter()`, keep `#exportFilterBtn` **disabled** (delete the line that enables it) and set its `title` to the same sentence.
  - `stopCalibration()`: also `clearInterval(calPollInterval)` (it currently keeps polling).
  - Connection, at the top of `checkDaemonConnection`'s module scope: `let reconnectTimer = null;`
    - Success: `clearTimeout(reconnectTimer); reconnectTimer = null;`, `#connText` = `Connected`, `title` = `'Daemon v' + data.version`.
    - Failure: `#connText` = `Reconnecting in ${Math.round(connectionRetryDelay / 1000)}s`. Schedule the backoff **only `if (!reconnectTimer)`**: `reconnectTimer = setTimeout(() => { reconnectTimer = null; checkDaemonConnection(); }, connectionRetryDelay);` then double the delay (cap 30s). Once the delay reaches the cap, show `Offline` instead of the countdown.
    - This fixes the pile-up: the 3s interval *and* every failed attempt both scheduled retries.
- **GOTCHA**: The 3s interval still calls `checkDaemonConnection`. That's fine because the guard prevents duplicate backoff timers.
- **VALIDATE**: Start with no daemon. The title bar reads "Reconnecting in 1s", then "2s", then "4s"… and eventually "Offline". Start the daemon and it shows "Connected" within 3s. After calibration completes, both badges show and RT60 reads `—`.

### Task 10: Tauri 2 drag-and-drop anywhere
- **ACTION**: Replace `setupDragDrop()` (114–152).
- **IMPLEMENT**:
  ```js
  function setupDragDrop() {
      const wv = window.__TAURI__?.webview?.getCurrentWebview?.();
      if (!wv) return;   // browser preview
      const overlay = document.createElement('div');
      overlay.className = 'drop-overlay';
      overlay.textContent = 'Drop an audio file to load it';
      document.body.appendChild(overlay);
      wv.onDragDropEvent(({ payload }) => {
          overlay.classList.toggle('active', payload.type === 'enter' || payload.type === 'over');
          if (payload.type === 'drop' && payload.paths?.length) {
              document.getElementById('audioFile').value = payload.paths[0];
              loadAudioFile(payload.paths[0]);
          }
      });
  }
  ```
  CSS: `.drop-overlay { display:none; position:fixed; inset: var(--titlebar-h) 0 var(--bridge-h) 0; z-index:30; place-items:center; background: color-mix(in srgb, var(--plate) 88%, transparent); outline:1px dashed var(--ember); outline-offset:-12px; font-size: var(--t-title); color: var(--ink); pointer-events:none; } .drop-overlay.active { display:grid; }`
- **GOTCHA**: Requires Task 2's capability. Tauri 2's native handler swallows HTML5 drop events, which is why the old handler never got paths. Leave `dragDropEnabled` at its default (true). `color-mix` needs WebKitGTK 2.40+; if it's unsupported, fall back to `rgba(32,27,24,.88)`.
- **VALIDATE**: In `cargo tauri dev`, dragging a `.wav` from the file manager anywhere over the window shows the overlay, and dropping it loads the file (the bridge shows its name).

### Task 11: Docs
- **ACTION**: Update the brand and quick-reference docs.
- **IMPLEMENT**:
  - `docs-site/src/design/design-system.md`:
    - replace the palette tables with the token table above
    - add sections: "Typography" (Archivo; role table), "Principles" (the 4 principles), "Meter scale" (−60…0 dBFS linear-in-dB; zones at −18 / −6; 1.5s peak hold; 20 dB/s release; latched clip)
    - remove the outdated component CSS snippets and the old contrast claims
    - state that `crates/gui/public/tokens.css` is the source of truth
  - `docs-site/src/guide/gui-quick-reference.md`: the 5 views and what each holds, plus the shortcuts (1–5, arrows/Home/End in the rail, Space, Esc, Ctrl/⌘+O, drop a file anywhere, `[`/`]` and ←/→ on the layout canvas), the clip-LED reset and the "Simulated preview" meaning.
- **VALIDATE**: `cd docs-site && npm run` lists a build script (likely `docs:build`), which then runs without errors.

### Task 12: Visual verification (frontend-design critique pass)
- **ACTION**: Preview, screenshot and critique every view at 1280×800 and 860×700, then smoke-test in the real webview.
- **IMPLEMENT**:
  ```bash
  # terminal 1: daemon allowing the preview origin
  cargo run -p audio-ninja-daemon -- --allow-origin http://127.0.0.1:5173
  # terminal 2: static preview (Task 5's Tauri guard lets the page boot)
  python3 -m http.server 5173 --bind 127.0.0.1 --directory crates/gui/public
  # load a test file and play (any local wav)
  curl -s -X POST http://127.0.0.1:8080/api/v1/transport/load-file -H 'Content-Type: application/json' -d '{"file_path":"/path/to/test.wav"}'
  ```
  With Playwright MCP: `browser_navigate` to `http://127.0.0.1:5173`, then for each key 1–5 run `browser_press_key` and `browser_take_screenshot`. Press Space and screenshot the meters. `browser_resize` 860×700 and repeat. Check `browser_console_messages` for errors.
  Critique checklist (the "remove one accessory" pass):
  - While stopped, is any orange visible besides the active rail bar and primary buttons? Remove it.
  - Any uppercase labels, monospace, hover lift, gradient outside the meters, or shadow on modules?
  - Do the modules in each view differ in size according to their content? Does any view look like a uniform card grid?
  - Is the bridge the most striking element on every screen?
  - Is the focus ring visible on rail, buttons, selects, sliders, switch, canvas and clip LED?
  - Run `mcp__plugin_ecc_chrome-devtools__lighthouse_audit` (accessibility); target ≥ 95.
  Fix issues and re-shoot. Then run `cd crates/gui && cargo tauri dev` in the real WebKitGTK webview (fonts, `ctx.font`, `color-mix`, drag-drop).
- **VALIDATE**: Screenshots reviewed with no checklist failures, and a clean console in both the preview and `cargo tauri dev`.

---

## Testing Strategy

### Static / automated
| Check | Command | Expected |
|---|---|---|
| JS syntax | `node --check crates/gui/public/app.js` | exit 0 |
| HTML validity | `npx --yes html-validate crates/gui/public/index.html` | 0 errors |
| ID contract | script below | no output |
| Removed refs | `grep -nE "resultsContent\|processAudio\|initialize_renderer\|playbackProgress\|updateStatusDisplay\|updateMetersSimulated\|statsPacketLoss\|toLinear" crates/gui/public/app.js` | no output |
| No colour literals in JS | `grep -nE "rgba\(\|'#[0-9A-Fa-f]{3,6}'" crates/gui/public/app.js` | no output |
| Default tells in CSS | `grep -nE "uppercase\|Monaco\|translateY\(-\|rgba\(0, ?0, ?0" crates/gui/public/style.css` | no output |
| GUI build | `cargo build -p audio-ninja-gui` | succeeds |
| Workspace regressions | `cargo test --workspace --exclude audio-ninja-gui` | all pass |

ID contract script (every `getElementById` target exists exactly once; `toastContainer` is created at runtime, so it's skipped):
```bash
cd crates/gui/public
for id in $(grep -oE "getElementById\('[A-Za-z0-9]+'\)" app.js | sed -E "s/.*'(.*)'.*/\1/" | sort -u); do
  [ "$id" = toastContainer ] && continue
  n=$(grep -c "id=\"$id\"" index.html); [ "$n" = 1 ] || echo "ID $id appears $n times"
done
```

### Manual / browser cases
| Case | Steps | Expected |
|---|---|---|
| Fresh launch, no daemon | Clear localStorage, open | Monitor view, no error toast, bridge dimmed, "Reconnecting in 1s" |
| Legacy state | `localStorage.audioNinjaState='{"activeTab":"layout"}'`, reload | Speakers view |
| Playback | Load file, Space | Play button orange, meters move, seek advances; Esc stops, seek resets, no console error |
| Clip latch | Temporarily override `fetch` for `/stats/audio-levels` in devtools to return `clipping:true` | Clip LED red until clicked |
| Daemon 4xx | `daemonPost('/input/select', {source_id:'nope', source:'SystemAudio'})` from the UI with a bogus option | Error toast naming the status code; no false success |
| Layout drag | Drag L in 5.1 | Follows the pointer; table azimuth updates; persists after reload |
| Keyboard only | Tab through every view | Visible focus everywhere; rail arrows work; `[`/`]` + ←/→ rotate a speaker and announce it |
| Reduced motion | Emulate `prefers-reduced-motion: reduce` | Meters jump without release; no fades |
| Narrow window | 860 px wide | Rail on top, bridge in 2 rows, nothing clipped |

### Edge Cases Checklist
- [ ] No devices returned → selects show "No devices available", info rows show `—`
- [ ] Very long file name → ellipsis in the bridge, full path in `title`
- [ ] 16-speaker 9.1.6 layout → 10px labels, still legible
- [ ] Daemon drops mid-playback → bridge dims, last known state kept, polling resumes on reconnect
- [ ] Window resize on Calibration → canvases repaint sharply (ResizeObserver)
- [ ] Switch to a view whose canvas data arrived while hidden → painted on entry

---

## Validation Commands

### Static Analysis
```bash
node --check crates/gui/public/app.js && npx --yes html-validate crates/gui/public/index.html
```
EXPECT: no errors

### Build
```bash
cargo build -p audio-ninja-gui
```
EXPECT: success (capabilities validated)

### Full Test Suite
```bash
cargo test --workspace --exclude audio-ninja-gui
```
EXPECT: no regressions (no Rust source changes)

### Browser Validation
```bash
cargo run -p audio-ninja-daemon -- --allow-origin http://127.0.0.1:5173
python3 -m http.server 5173 --bind 127.0.0.1 --directory crates/gui/public
```
EXPECT: all 5 views render, screenshots pass the Task 12 checklist, no console errors

### Desktop Validation
```bash
cd crates/gui && cargo tauri dev
```
EXPECT: same as the preview; drag-drop and Browse load files

### Manual Validation
- [ ] Every row of the "Manual / browser cases" table passes

---

## Acceptance Criteria
- [ ] 5-view rail with keys 1–5 and arrow/Home/End navigation; legacy saved tabs are migrated
- [ ] Bridge with transport, seek, 4 dB-scaled segmented meters with peak hold and a latched clip LED, visible on every view
- [ ] Every colour comes from `tokens.css` (CSS and canvas); Archivo is the only typeface; no uppercase labels, monospace, hover lifts, or gradients outside the meters
- [ ] No error toast on launch; no simulated meters; simulated calibration output is badged; unavailable actions are disabled with a stated reason
- [ ] Bugs fixed: `#playbackProgress` crash, false-success POSTs, connection retry pile-up, Tauri 2 drag-drop, calibration polling after stop
- [ ] HiDPI-sharp canvases; layout editing works with pointer and keyboard
- [ ] Responsive at 860px and 640px; visible focus; reduced motion respected
- [ ] All validation commands pass; docs updated

## Completion Checklist
- [ ] Code follows the camelCase / `setupX` / `drawXCanvas` / `updateX` conventions and `// =====` section banners
- [ ] POST errors go through `daemonPost` + toast
- [ ] No new runtime dependencies
- [ ] No hard-coded colours in app.js
- [ ] No unnecessary scope additions (see NOT Building)
- [ ] Self-contained: no further codebase search needed

## Risks
| Risk | Likelihood | Impact | Mitigation |
|---|---|---|---|
| WebKitGTK renders Archivo's `wdth` axis or canvas `semi-condensed` differently from Chromium | Medium | Low | Task 12 desktop smoke test; canvas falls back to normal width harmlessly |
| The new capability file blocks something previously implicit | Low | Medium | `core:default` + `dialog:default`; smoke-test Browse, transport, status |
| A missed coordinate conversion in the drag code | Medium | Medium | Task 7 lists every site, plus a `canvas.width` grep and a manual drag test |
| The user expects "Apply to engine" to work | Medium | Medium | Clear notice in the UI; follow-up plan to register `apply_config` in `main.rs` |
| Fontsource file naming differs | Low | Low | `ls package/files` step in Task 1 |
| 100 ms meter polling loads the daemon | Low | Low | Only while connected and playing; small JSON GET |

## Notes
- **Pre-existing issues found during exploration** (most are fixed in scope):
  1. `initialize_renderer`, `apply_config` and `process_audio` are invoked by app.js but aren't in `generate_handler!` (`crates/gui/src/main.rs:322-336`).
  2. `transportStop` references a missing `#playbackProgress` (app.js:805).
  3. `fetch` non-OK responses are treated as success.
  4. The connection backoff and the 3s poll both schedule retries, so they pile up.
  5. HTML5 drag-drop can't deliver paths under Tauri 2.
  6. The Packet loss and Buffer tiles are never populated.
  7. The daemon's `/stats/audio-levels` is itself simulated (`crates/daemon/src/api.rs:421-438`), so the meters show real values once the cpal pipeline feeds them, with no GUI change needed.
- **Follow-ups worth separate plans**: register `apply_config` against the engine; populate the speaker stats table from `/speakers` + `/speakers/{id}/stats`; per-speaker meters from `per_speaker_db`; real IR / filter data and export.
- The frontend-design skill requires a critique pass after building. Task 12 is that pass, so don't skip it.
