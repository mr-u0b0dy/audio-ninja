# Plan: A3, API token auth + localhost default

## Summary
Make the daemon safe by default. It already binds `127.0.0.1:8080`, and #47 added the
Origin guard. A3 adds a bearer token for every request that does not come from the
machine itself, a way to turn remote access on (flag or config), a token file kept next
to the config with owner-only permissions, and client support (CLI, TUI, GUI).

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase A3
- **Branch**: `feat/A3-api-token-auth`
- **Complexity**: Medium

## Design
- **New module `crates/daemon/src/auth.rs`**
  - `TokenFile`: `api-token` next to `daemon.toml` (or next to `--config`). Load if it
    exists; create on demand. Written to a temp file then renamed; mode `0600` on Unix
    (set at creation and re-tightened on load if wider). The token is 64 hex characters
    from two random v4 UUIDs (OS randomness through `getrandom`, no new dependency).
  - `ApiAuth`: the current token (`RwLock<Option<Arc<str>>>`), whether loopback peers are
    exempt, and the token file (if saved). `rotate()` makes and saves a new token.
  - Middleware `require_token`: reads the peer from `ConnectInfo<SocketAddr>`. Loopback
    peers (127.0.0.0/8, `::1`, IPv4-mapped loopback) pass when exempt. Anyone else needs
    `Authorization: Bearer <token>` (constant-time compare). Otherwise 401 with
    `WWW-Authenticate: Bearer` and a JSON `{"error": ...}` body. A request without
    connection info counts as remote (fail closed).
  - Route `POST /api/v1/auth/token/rotate` (own state, merged into the app router so
    `AppState` and `api.rs` don't change). Returns `{ "token": "..." }`.
- **Config** (`persist.rs`): new `[api]` section `{ bind, port, require_token_for_loopback }`.
  `CONFIG_VERSION` 1 → 2; `migrate()` upgrades a v1 file in memory (no `[api]` means
  the safe defaults). Test loads a real v1 file.
- **Daemon flags** (`main.rs`): `--bind`/`--port` become optional and fall back to the
  config, then `127.0.0.1:8080`. New `--require-token-for-loopback`. A token is needed
  when the bind address is not loopback or loopback isn't exempt: load or create it, and
  log where it is (never the token itself, unless it can't be saved with `--no-config`).
  Serve with `into_make_service_with_connect_info::<SocketAddr>()`. Layer order:
  CORS (outermost) → Origin guard → token check → routes, so preflights and 403s behave
  as today and 401s carry CORS headers. CORS now allows the `Authorization` header.
- **CLI**: global `--token` (env `AUDIO_NINJA_TOKEN`). When no token is given and the
  daemon URL is loopback, read the local token file if it exists (never sent to another
  host). `ApiClient` sends `Authorization: Bearer`. A 401 explains how to get the token.
  `audio-ninja token show [--file]` reads the file; `audio-ninja token rotate` calls the
  daemon. The TUI uses the same client, so it gets the token too.
- **GUI** (`public/app.js`, `index.html`): an "API token" field under Sources → Saved setup,
  kept in `localStorage`; every daemon fetch sends it. A 401 shows "Needs token" in the
  connection badge. The GUI only talks to `127.0.0.1`, so it rarely needs one.

## Tests first
- `auth.rs` unit: loopback exempt / not exempt; remote 401 without, with wrong, and 200
  with the right token; missing connect info is 401; IPv6 and mapped loopback; token
  file created with 0600 and reloaded; rotate replaces the token on disk and in memory.
- `crates/daemon/tests/auth_tests.rs`: real handlers behind the real layers with an
  injected remote `ConnectInfo`: 401 without token, 200 with it; 401 still has CORS for
  the GUI origin; unknown origin is still 403; rotate endpoint works and the old token
  stops working.
- `persist.rs`: v1 file (no `[api]`, `version = 1`) loads as v2 with defaults and keeps
  its other sections.
- CLI e2e: daemon started with `--require-token-for-loopback` over real TCP: CLI without
  token fails with the help message, with `--token` succeeds; `token rotate` works.

## Docs
`docs-site/src/guide/configuration.md` (remote access section, flags, `[api]`), `SECURITY.md`,
`docs-site/src/api/reference.md` (Authentication section + rotate route),
`crates/daemon/openapi.yaml` (bearer scheme, 401, rotate route), CLI README,
`CHANGELOG.md` (Unreleased), PRD status row.

## Not in scope
TLS (Non-Goal), pairing codes/QR (K2, J3), per-client tokens.
