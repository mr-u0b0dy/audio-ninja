# Report: J2 typed API client + live state

- **Plan**: [J2-api-client.plan.md](../plans/completed/J2-api-client.plan.md)
- **Branch**: `feat/J2-api-client`
- **Status**: built; tested with a mock daemon, with the real daemon (null output, loopback) and
  in the desktop window on Linux (Xvfb). Not opened on macOS or Windows, not tried from another
  device

## What was built (`crates/gui/ui/src/api/`)

- `schema.d.ts`: generated from `crates/daemon/openapi.yaml` by `openapi-typescript`
  (`make ui-types`). The UI job fails when it is stale, and now also runs when only
  `openapi.yaml` changes.
- `client.ts`: `get`, `post`, `delete` with paths, bodies and answers checked at compile time;
  bearer token; 20 s timeout; every failure an `ApiError` with a kind (`unreachable`, `timeout`,
  `unauthorized`, `http`, `not-a-daemon`) and the daemon's own message.
- `connection.ts`: reads a typed address, keeps address and token in `localStorage`.
- `events.ts`: the event stream. Token as a subprotocol; 10 s to open, 45 s of silence means
  dead; retries after 1 s doubling to 30 s, with jitter; when the socket won't open it asks
  `GET /status` why, and stops at a 401.
- `store.ts`: one state object; a change replaces only its slice. The layout, sink list and
  zones are read over HTTP on connect and again when the events they follow from change.
- `DaemonProvider`, `useDaemonState(select)`, `useDaemonStore()`, `useMeters()`.
- `src/test/mockDaemon.ts`: an in-memory daemon for J3 to J8's component tests.
- The starting page says whether it is connected (a placeholder for J3's status dot).
- `tauri.conf.json`: the security policy allows `ws://127.0.0.1:8080`; it had only `http://`.
- `openapi.yaml`: schemas for each event's data, `live` in `PlaybackStatus`, `zones`,
  `http_streams` and `queue` in `ConfigView`, and `required` where the daemon always sends a
  field. Descriptions only: the daemon behaves as before.

## Done when

| Item | Result |
|---|---|
| Types regenerate cleanly | Yes; `npm run api:check` in CI on Linux |
| Store tests: connect, event apply, reconnect, auth failure | Yes, `store.test.ts`, plus silence, restarts, meters, switching daemon |

## Checked against the real daemon

- 20 `GET` answers, the main `POST`s and every event type compared with `openapi.yaml` by a
  one-off script: no missing, extra or wrongly typed field.
- The store in Node 22: no token, wrong token, right token; layout, stream and zone changes
  followed in about 40 ms; meters on and off; daemon killed and restarted; token rotated.
- The built desktop app under Xvfb: connected, followed play, noticed the daemon stopping.

## For J3 to J8

- The desktop security policy still allows only `127.0.0.1:8080`. The daemon picker needs it
  wider (other hosts, over `http:` and `ws:`).
- With `--no-config`, moving or renaming a speaker sends no event: call
  `store.refresh('layout')` after `POST /layout`.
- A new event topic needs a line in `TopicData` and `STATE_TOPICS` (`events.ts`) and an empty
  slice in `store.ts`. Until then it is ignored.
- `npm run dev` and `make run-gui-dev` need the daemon started with
  `--allow-origin http://localhost:5173`.
- The token is in `localStorage`, as in the old GUI. K2 replaces that on Android.

## Decisions and deviations

- **No polling fallback**: the card asks for it only until A4 lands, and A4 is in.
- **"Load once"** comes from the stream itself: the daemon sends every topic's state on connect.
- **`openapi-typescript` with TypeScript 6**: it declares TypeScript 5 as its peer; an npm
  `overrides` entry points it at ours. The output compiles and its check is stable.
- **Fields with defaults are required in request bodies too** (`Route.trim_db`, for example):
  the generator treats them that way, and sending them is harmless.

## Licences of new dependencies

`openapi-typescript` 7.13 (MIT), build tool only; its dependencies pass `npm run licenses`.
Nothing new ships in the app.
