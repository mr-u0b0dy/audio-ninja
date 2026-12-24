# Plan: A4 WebSocket event stream

## Summary
The daemon pushes state changes to clients over one WebSocket at
`GET /api/v1/events`, so the GUI and TUI stop polling. Events are JSON with
`type` and a daemon-wide increasing `seq`. Clients pick topics with a subscribe
message (or a query string) and get the current state of each topic as soon as
they subscribe.

## User Story
As a GUI, TUI or Home Assistant integration, I want state changes pushed to me
within 100 ms, so that I show the truth without hammering the daemon.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: A4
- **Branch**: `feat/A4-websocket-events`
- **Estimated Files**: ~12

## Design

### Where events come from
The engine thread already publishes an `EngineSnapshot` behind a mutex (at
most every 20 ms while playing, and before every control reply). A **sampler**
task reads that snapshot, the calibration status and `EngineState` on a 50 ms
tick, diffs them against what it last sent, and publishes events on a
`tokio::sync::broadcast` channel. Handlers that change transport state call
`EventHub::nudge()` so the sampler reads at once instead of waiting for the
tick. Config changes are pushed directly from `AppState::remember`.

- The sampler runs only while at least one client is connected; it stops when
  the last one leaves and starts fresh (re-sending every topic) on the next
  connection. No cost with no clients.
- Nothing is added to the audio thread or the sink callbacks: the sampler only
  clones the snapshot the engine already publishes.
- Catches changes the API never sees (end of file, a Snapcast client joining,
  a calibration finishing) because it diffs state, not requests.

### Topics and events
| Topic / `type` | When | `data` |
|---|---|---|
| `transport` | play state, file, live input, media, mode or last error changes | same shape as `GET /transport/playback-status` |
| `position` | while playing, at most 4 Hz | `position`, `total_samples`, `sample_rate`, `transport_state`, `timeline_error_ms`, `underruns` |
| `meters` | while subscribed, at the client's `meter_hz` (1–20, default 10) | same shape as `GET /stats/audio-levels` |
| `sinks` | open sinks, master, channels or default sink change | `default_sink`, `active` (id, channels, master) |
| `speakers` | layout speakers, routes, test tone or discovered speakers change | `layout_speakers`, `routing_mode`, `routes`, `test_tone`, `discovered` |
| `calibration` | phase, speaker, measurements, applied or progress (1 % steps) change | same as `GET /calibration/status` |
| `config` | the stored setup changes, or processing changes | `{ "processing": … }` and/or the `GET /config` view |

Control messages from the server: `hello` (first message: version, topics,
current `seq`), `subscribed` (reply to a subscribe), `lagged` (the client fell
behind and missed events: refetch), `error` (bad message).

Envelope: `{"type": "...", "seq": 42, "ts_ms": 1735050000123, "data": {...}}`.

### Subscribing
- Query: `GET /api/v1/events?topics=transport,meters&meter_hz=10`.
- Message: `{"type":"subscribe","topics":["transport","position"],"meter_hz":5}`
  replaces the set.
- Default (no query, no message): every topic except `meters`.
- On subscribe the server sends the latest event of each newly added topic
  (state, not history), then live events. Clients may see the same `seq`
  twice around a resubscribe and should ignore a `seq` they already have.

### Auth (A3)
The route sits in the main router, so the Origin guard applies to the upgrade
request (blocks cross-site WebSocket hijacking). For A3: browsers cannot set
`Authorization` on a WebSocket, so A3's middleware should also accept the token
as `?access_token=` (events route only) or as a `Sec-WebSocket-Protocol` entry
`bearer.<token>`. The handler itself does no auth.

### Clients
- **GUI** (`app.js`): opens the socket after the first successful status read.
  While it is open, the periodic transport, meter, calibration and connection
  fetches stop; events drive the same render functions. On close, polling
  resumes and the socket reconnects with back-off. The engine stats panel on
  Monitor (CPU, network, sync, latency) keeps its 3 s refresh only while the
  Monitor view is open (it is not part of these topics).
- **TUI**: background task reads events into the app (transport, calibration,
  speakers, sinks); falls back to a 2 s poll of transport and calibration if
  the socket cannot open.

## Tasks
1. Tests first: `crates/daemon/tests/events_tests.rs` (real TCP server +
   tokio-tungstenite): hello; default topics; transport event ≤ 100 ms after
   `POST /transport/play`; subscribe message changes topics; meters at a
   bounded rate; config event after a layout change; bad message → error.
   Unit tests in `events.rs` for topic parsing and diffs.
2. `events.rs`: `EventHub`, `Event`, `Topic`, sampler, `events_ws` handler.
3. `AppState.events`; `remember` publishes `config`; nudges in transport
   handlers (additive lines in `api.rs`); `audio_levels_view` and
   `playback_status_view` helpers in `api.rs` shared with the events.
4. Route in `main.rs`; axum `ws` feature.
5. GUI and TUI.
6. OpenAPI, API reference, a docs page for the event stream, CHANGELOG,
   PRD status row.

## Validation
- `make dev` (fmt, clippy, tests).
- Live: run the daemon with `--output null`, connect with the TUI and a
  WebSocket client, play a file, watch events.

## Risks
- Shared files (`api.rs`, `main.rs`, `app.js`, openapi, reference) are edited
  by other phases at the same time: additive edits only; rebase before the PR.
- Broadcast lag on slow clients: bounded channel (256), `lagged` tells the
  client to refetch.
