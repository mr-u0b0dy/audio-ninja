# Plan: Persistence + CLI wiring (PRD Phase 5, part 1)

## Summary
The daemon keeps its setup in a TOML file: layout, default sink, routes (with trims and delays), and processing. It loads the file at start and saves it after every change, writing through a temporary file and a rename. The CLI gains commands for sinks, routing, test tone, processing, levels, latency and the config. GUI wiring is part 2: it builds on the GUI console redesign plan (`.claude/PRPs/plans/gui-console-redesign.plan.md`) and is planned separately.

## User Story
As a user, I want my speaker setup to survive a daemon restart, and to manage it from the CLI, so that I set it up once and can script it.

## Problem → Solution
Every restart loses layout, routing, trims and processing. `docs-site/src/guide/configuration.md` documents a `daemon.toml` and flags (`--state-dir`, `--log-level`) that do not exist. The CLI cannot reach sinks, routing or processing.
→ A real config file with documented behaviour, and CLI commands for every Phase 1–3 endpoint.

## Metadata
- **Complexity**: Medium–Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: Phase 5 — Persistence + client wiring (part 1 of 2)
- **Estimated Files**: ~10

## Design

### Config file
- Path: `--config <PATH>`, defaulting to `dirs::config_dir()/audio-ninja/daemon.toml`. With `--no-config`, nothing is read or written.
- The library's `AppState::new` never persists, so tests and embedders don't touch the user's files. Only `main` opts in.
- Schema (`version = 1`):
  ```toml
  version = 1
  default_sink = "cpal:default"      # optional
  [processing]                        # ProcessingConfig, serde(default)
  headroom_db = 3.0
  binaural = false
  [layout]                            # optional SpeakerLayout
  name = "5.1"
  [[layout.speakers]] ...
  [[routes]]                          # Route
  speaker_id = "FL"
  sink_id = "cpal:hdmi:CARD=PCH,DEV=0"
  channel = 0
  trim_db = 0.0
  delay_ms = 0.0
  ```
- **Desired state, not engine state.** `AppState` holds the configuration as the user set it. A mutation updates only its own section, then saves. If startup cannot apply a section (e.g. routes to an unplugged device), that section stays in the file and a warning is recorded. A later unrelated change (e.g. processing) must not wipe it.
- A file that cannot be parsed is renamed to `daemon.toml.invalid` (never deleted). The daemon starts with defaults and records a warning.
- Saves are atomic: write `daemon.toml.tmp` in the same directory, fsync, then rename. Failures are logged, recorded as warnings and do not fail the request: the change is live but not saved.
- `GET /api/v1/config` → `{ path, persistent, config, warnings }`.

### Hooks
| Handler | Section |
|---|---|
| `set_layout` | `layout`, then `routes` from the engine (it drops routes to removed speakers) |
| `set_routing` | `routes` |
| `set_default_sink`, `select_output_device` | `default_sink` |
| `set_processing` | `processing` |

### Restore at startup (in order)
1. Processing.
2. Layout: `EngineState::set_layout` + `audio.set_layout(ids)`.
3. Default sink. A failure is a warning; the sink stays in the file.
4. Routes. A failure is a warning; the routes stay in the file.

### CLI
- `sinks list|default <id>`
- `routing show|auto|set <speaker>=<sink>:<channel>[:trim_db[:delay_ms]] ...|load <file.json>|tone <speaker>|tone-off`
- `processing show|set [--loudness <preset|lufs>] [--drc <preset>] [--headroom <db>] [--binaural <bool>] [--off]`
- `levels [--watch]`
- `latency`
- `config`
- `transport seek <frames>` (the API exists; the CLI lacked it)

## Files to Change
| File | Action |
|---|---|
| `crates/daemon/src/persist.rs` | CREATE: `DaemonConfig`, `ConfigStore` (load/save), unit tests |
| `crates/daemon/src/lib.rs` | UPDATE: `AppState { config: Option<Arc<ConfigHandle>> }`, `with_config`, `remember`, `restore` |
| `crates/daemon/src/api.rs` | UPDATE: hooks, `get_config` |
| `crates/daemon/src/main.rs` | UPDATE: `--config`, `--no-config`, restore, route |
| `crates/daemon/Cargo.toml` | UPDATE: `toml`, `dirs` |
| `crates/daemon/tests/persistence_tests.rs` | CREATE |
| `crates/cli/src/main.rs` | UPDATE: commands |
| `docs-site/src/guide/configuration.md`, `api/reference.md`, `guide/cli-tui.md`, `openapi.yaml` | UPDATE |

## NOT Building
- GUI wiring (part 2).
- Persisting discovered network speakers, transport mode or the loaded file.
- Hot-reloading the file when it is edited by hand. It is read at start only.

## Validation
- Round trip: set layout, routes, default sink and processing over HTTP; a new state from the same file restores all of them.
- An unavailable sink at startup keeps routes in the file across an unrelated change.
- A corrupt file is renamed and a warning shown; the daemon serves.
- `--no-config` and `AppState::new` write nothing.
- CLI: every new command against a live daemon (null output).
- CI-parity fmt, clippy (both feature sets), tests.
