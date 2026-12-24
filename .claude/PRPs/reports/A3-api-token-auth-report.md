# Implementation Report: A3, API token auth + localhost default

## Summary
The daemon is safe by default for outside users.
- It listens on `127.0.0.1:8080` unless remote access is turned on with `--bind` or
  `bind` under `[api]` in the setup file (flags win; `port` works the same way).
- Requests from other devices need `Authorization: Bearer <token>`, or get `401` with
  `WWW-Authenticate: Bearer` and a JSON `error`. A request whose peer address is
  unknown counts as remote.
- The token (64 hex characters, random) is made the first time it is needed and kept in
  `api-token` next to the setup file: written atomically, `0600` on Unix, and made
  owner-only again if it is found readable by others.
- Requests from the daemon's own computer are exempt unless `--require-token-for-loopback`
  or `require_token_for_loopback = true` (for a reverse proxy on the same machine).
- `POST /api/v1/auth/token/rotate` makes a new token; the old one stops working at once.
- The Origin guard from #47 is kept and still answers first (403); CORS now allows the
  `Authorization` header, and 401 answers carry CORS headers so the GUI can read them.
- CLI: `--token` / `AUDIO_NINJA_TOKEN`; for a daemon on this computer it falls back to the
  daemon's token file (never sent to another host); `token show [--file]`, `token rotate`;
  a 401 explains how to get the token. The TUI uses the same client.
- GUI (`public/`): an "API token" field under Sources, kept in `localStorage` and sent with
  every daemon request; the connection badge shows "Needs token" on 401.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Medium | Medium |
| Files Changed | ~15 | 4 created, 18 updated |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | `auth.rs`: token file, `ApiAuth`, middleware, rotate route, `secure()` layer stack | Complete | Constant-time compare; IPv4-mapped loopback handled |
| 2 | `persist.rs`: `[api]` section, `CONFIG_VERSION` 2, `migrate()` | Complete | v1 files load unchanged; `[api]` written only when not default |
| 3 | `main.rs`: optional `--bind`/`--port`, `--require-token-for-loopback`, connect info, startup log | Complete | Token only logged when it can't be saved (`--no-config`) |
| 4 | `origin_guard.rs`: allow `Authorization` in CORS | Complete | |
| 5 | CLI + TUI token support, `token show|rotate` | Complete | New deps: `dirs` (MIT/Apache-2.0), clap `env` feature |
| 6 | GUI token field | Complete | Not run in a Tauri window (see below) |
| 7 | Docs: configuration guide, CLI guide, API reference, OpenAPI, SECURITY.md, crate READMEs, CHANGELOG, PRD row | Complete | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static Analysis | Pass | `cargo fmt --check`; `cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -D warnings`; `cargo doc` with `-D warnings` |
| Tests | Pass | 581 passed, 0 failed (`cargo test --workspace --exclude audio-ninja-gui --all-features`, e2e included) |
| Unit | Pass | `auth.rs` 11 tests; `persist.rs` v1 load + `[api]` round trip; CLI `token.rs` 4 |
| Integration | Pass | `crates/daemon/tests/auth_tests.rs` (8): remote 401 without / with wrong token, 200 with it; loopback exempt vs strict; remote access off; GUI can read 401s; unknown origin still 403; preflight allows `Authorization`; rotate retires the old token |
| E2E | Pass | `e2e_api_token` (real TCP, `--require-token-for-loopback`): token file made with 0600, CLI fails without token with the help message, works with `--token` and `AUDIO_NINJA_TOKEN`, `token show`, `token rotate`. `e2e_loopback_needs_no_token`: default start makes no token |
| Live check | Pass | Daemon on `0.0.0.0`, curl from the container's own network address: 401 without token, 200 with it; 200 from `127.0.0.1` without it. Loopback/container only; no second device |
| Config migration | Pass | Fixture is the exact file a v1 daemon (current `main`) saved, generated from `main` |

## Edge cases and decisions
- For A5 (#58): paths under `/stream/` skip the API token, because Cast/DLNA renderers
  can't send one; A5's `serve_stream` checks its own per-stream token (`?t=`) and the
  peer address. A5 reads `args.port`, which this PR makes optional: whichever merges
  second should pass the resolved `port` to `hub.set_port`.
- For A4: `/api/v1/events` (only) also accepts the token as `?access_token=` or a
  `bearer.<token>` entry in `Sec-WebSocket-Protocol`, because browsers can't set
  `Authorization` on a WebSocket. A browser that offers a subprotocol fails the handshake
  unless the server answers with one it offered, so A4's upgrade should select a
  protocol (e.g. its own name, listed alongside `bearer.<token>`) when one is offered.
- `persistence_tests::test_newer_file_is_never_overwritten` hard-coded `version = 2` as
  "newer"; it now uses `CONFIG_VERSION + 1`.
- The token file is loaded even when remote access is off, so `token rotate` and later
  starts stay consistent; it is only created when needed.
- Rotate is allowed for any request that passes the check (a remote client with the
  token can rotate it and gets the new one in the answer).
- No new crates in the daemon: the token comes from two v4 UUIDs (OS randomness).

## Licences of new dependencies
| Crate | Licence | Where |
|---|---|---|
| `dirs` 6 | MIT OR Apache-2.0 | CLI (already used by the daemon) |
| `tempfile` 3 | MIT OR Apache-2.0 | CLI dev-dependency (already used by the daemon) |
| clap `env` feature | MIT OR Apache-2.0 | CLI |

## Not done / needs a human
- The GUI change was checked with `node --check` only; the Tauri GUI can't be built in
  this container. A quick look in a running GUI (Sources → API token, and the
  "Needs token" badge against a daemon started with `--require-token-for-loopback`) is
  still to do.
- Remote access from a second physical device was not tried (simulation and loopback only).
- Windows: owner-only permissions are not set on the token file; it relies on the
  per-user profile folder. Not tested on Windows (A1 adds Windows CI).
