# Implementation Report: A4 WebSocket event stream

## Summary
The daemon pushes state changes over a WebSocket at `GET /api/v1/events`.
Events are JSON with `type`, a daemon-wide `seq`, `ts_ms` and `data`. Topics:
`transport`, `position` (≤ 4 Hz while playing), `meters` (1–20 Hz, opt-in),
`sinks`, `speakers`, `calibration` and `config`. Clients pick topics with
`?topics=…&meter_hz=…` or a `subscribe` message, and get each topic's current
state as soon as they subscribe. The GUI and the TUI use it and fall back to
polling while it is down.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Medium | Medium |
| Files Changed | ~12 | 4 created, 15 updated |

## How it works
- A sampler task reads the engine snapshot (already published by the engine
  thread), the calibration status, `EngineState` and the stored setup every
  50 ms, compares each topic with what it sent, and broadcasts changes on a
  `tokio::sync::broadcast` channel (capacity 256). Diffing state, not
  requests, catches changes the API never sees (end of file, a speaker client
  joining, a calibration finishing).
- Play, pause, stop and seek call `EventHub::nudge()`, and so does every
  setup save (`AppState::remember`), so the sampler reads at once.
- The sampler only runs while a client is connected, and restarts fresh (all
  topics re-sent) for the next one. Nothing touches the audio thread or the
  sink callbacks.
- Each event is serialised once and shared by all clients. A slow client that
  falls behind gets `lagged` and the current state again.
- `transport` and `meters` reuse the bodies of `GET /transport/playback-status`
  and `GET /stats/audio-levels` (`api::playback_status_view`,
  `api::audio_levels_view`), so clients render both with the same code.

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Tests first: `crates/daemon/tests/events_tests.rs` (11), unit tests in `events.rs` (5) | Complete | Real TCP server + tokio-tungstenite |
| 2 | `events.rs`: `EventHub`, `Topic`, sampler, `events_ws` | Complete | |
| 3 | `AppState.events`, nudges in transport handlers and `remember`, shared view helpers in `api.rs` | Complete | Additive; two handler bodies now call the helpers |
| 4 | Route in `main.rs`, axum `ws` feature | Complete | One added line |
| 5 | GUI: events drive transport, position, meters, sinks, speakers, calibration, config | Complete | See "GUI polling" below |
| 6 | TUI: background event task, `live`/`polling` footer, transport screen readable | Complete | The TUI never polled before; now it updates live |
| 7 | Docs: new `docs-site/src/api/events.md`, API reference section, OpenAPI `/events` + `Event`, TUI guides, CHANGELOG, PRD row | Complete | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Format | Pass | `cargo fmt --all -- --check` |
| Clippy | Pass | `cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -- -D warnings` (the CI command) |
| Tests | Pass | `cargo test --workspace --exclude audio-ninja-gui --all-features`: 573 passed, 0 failed (includes CLI e2e) |
| Flakiness | Pass | `events_tests` run 11 times in a row, 3 of them with all 4 cores busy: no failures |
| Push latency | Pass | Test asserts a `transport` event ≤ 100 ms after `POST /transport/play` returns (when the state has changed; the engine publishes before it answers). Play itself waits for the output to start, 50 ms or more, and on macOS CI the whole request took over 100 ms, so the first version of the test, which counted it, failed there. Live run with the real binary: 55 ms from sending the POST to receiving the event, POST included |
| Live check | Pass | Real daemon (`--output null --no-config`) + a Node 22 WebSocket client: hello, state on connect, Playing after play, position 7 events in 1.5 s, meters 9 in ~2.2 s at `meter_hz=4` |
| Origin guard | Pass | WebSocket upgrade with `Origin: http://evil.example` → 403; an allowed origin → 101; unknown topic → 400 |
| `make dev` | Not run as-is | Fails on `main` too: the Tauri GUI crate needs `crates/gui/icons/audio-ninja-logo.png`, which is git-ignored and made by `make icons`. CI excludes the GUI crate; the CI commands above were run instead |
| GUI in a browser | Not run | No browser in the cloud environment. `node --check` passes; the event handling was exercised against the real daemon with a Node client, not in the webview |

All timing: tested in simulation / loopback only (null output).

## After review (Sourcery, Dec 24)
- Fixed: per-topic replay marks (a resubscribe could drop a queued event of a
  kept topic); position events also fire when the state or media changes at
  the same frame; `underruns` changes now send `transport`; at most 64 clients
  (`503`) and 4 KB client messages; a `heartbeat` every 15 s, and the GUI and
  TUI reconnect after 45 s of silence; the TUI queue is bounded; GUI refetches
  after events run one at a time per view, and the first reads finish before
  events take over.
- Not changed: plain `ws://` (the API is plain HTTP on the LAN by design; TLS
  is a non-goal) and authentication of the stream (A3's, see below).

## GUI polling
While the stream is open the GUI no longer fetches transport/playback status,
meters, calibration status or `/status` on a timer. Sinks, routing and config
are refetched only when a `sinks`, `speakers` or `config` event says they
changed. One periodic fetch remains: the engine stats on Monitor (CPU, memory,
network, sync, latency stages) every 3 s, and now only while Monitor is shown
and the window is visible. They are not part of these topics; a `health`
topic could replace them later (suggest J2 or H2 decide).

## How A3 (token auth) should hook in
- `/api/v1/events` is an ordinary route in the main router, so A3's
  `auth::secure` wrapper (PR #56) and the Origin guard apply to the upgrade
  request. The handler does no auth itself.
- Browsers cannot set `Authorization` on a WebSocket. With A3 as written, a
  browser or the GUI on another device cannot open the stream (it falls back to
  polling, which can send the header). The local GUI is fine while loopback is
  exempt.
- Suggested follow-up in `auth.rs` (A3's file, so not done here): for
  `GET /api/v1/events` only, also accept the token as `?access_token=<token>`
  or as a `Sec-WebSocket-Protocol` entry `bearer.<token>` (the server must then
  echo the chosen protocol). Then pass it from `app.js` (`openEventStream`) and
  the TUI (`tui/events.rs`, `events_url`).
- Merge note: A3 and A4 both add lines right after the
  `/api/v1/speakers/{id}/stats` route in `main.rs`; whichever merges second
  has a one-line conflict to resolve (keep both).

## Files Changed

| File | Action |
|---|---|
| `crates/daemon/src/events.rs` | Created |
| `crates/daemon/tests/events_tests.rs` | Created |
| `docs-site/src/api/events.md` | Created |
| `.claude/PRPs/reports/A4-websocket-events-report.md` | Created |
| `crates/daemon/src/{lib,api,main}.rs`, `crates/daemon/Cargo.toml` | Updated (additive) |
| `crates/daemon/openapi.yaml` | Updated (`/events`, `Event`, tag) |
| `crates/cli/src/tui/{mod,app,ui,handler,events}.rs`, `crates/cli/src/main.rs` (`run_tui` only), `crates/cli/Cargo.toml` | Updated / created (`tui/events.rs`) |
| `crates/gui/public/app.js` | Updated |
| `docs-site/src/api/reference.md`, `docs-site/src/.vuepress/config.ts`, `docs-site/src/guide/{tui,cli-tui}.md` | Updated |
| `CHANGELOG.md`, PRD status row, plan moved to `plans/completed/` | Updated |

## New dependencies and licences

| Crate | Where | Licence |
|---|---|---|
| axum feature `ws` → `tokio-tungstenite` 0.29, `tungstenite` 0.29 | daemon | MIT; MIT OR Apache-2.0 |
| `sha1` 0.10, `base64` 0.22 (via axum `ws`) | daemon | MIT OR Apache-2.0 |
| `tokio-tungstenite` 0.30, `futures-util` 0.3 | CLI (already built for core's Sendspin) | MIT; MIT OR Apache-2.0 |

axum 0.8's `ws` uses tokio-tungstenite 0.29 while core uses 0.30, so two
versions are built. Harmless; A6's `cargo deny` may flag duplicates if bans
are strict.

## Needs a human
- Look at the GUI in the Tauri app with the daemon running: meters, position,
  calibration progress and routing should update without polling.
- Decide whether the Monitor engine stats should become a `health` topic.
