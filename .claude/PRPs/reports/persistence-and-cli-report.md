# Implementation Report: Persistence + CLI wiring (PRD Phase 5, part 1)

## Summary
The daemon keeps its setup in `daemon.toml`: layout, default sink, routes with trims and delays, and processing.
- The file lives in the platform config directory by default. It can be moved with `--config <FILE>` or turned off with `--no-config`.
- It is restored at startup and rewritten atomically after every change.
- A section that cannot be applied (e.g. routes to an unplugged device) stays in the file and is reported as a warning.
- `GET /api/v1/config` shows the path, the stored setup and any warnings.

The CLI now covers every engine endpoint: `sinks`, `routing` (set, load, auto, tone), `processing`, `levels`, `latency`, `config` and `transport seek`. It also prints the daemon's error messages instead of bare status codes. The configuration guide, which described a `daemon.toml` and flags that never existed, is rewritten to match the real behaviour.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Medium–Large | Medium |
| Files Changed | ~10 | 4 created, 10 updated |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | `persist.rs`: `DaemonConfig`, `ConfigStore` (atomic save; corrupt file moved aside; newer version refused) | Complete | |
| 2 | `AppState::with_config`, `restore`, `remember`, `config_view` | Complete | Desired state, updated per section |
| 3 | Hooks: layout (also prunes stored routes), routing, default sink, output select, processing | Complete | |
| 4 | `--config`, `--no-config`, restore at startup, `GET /config` | Complete | |
| 5 | CLI commands + error messages | Complete | |
| 6 | Docs: configuration guide (rewritten), CLI guide, API reference, OpenAPI | Complete | |
| 7 | Tests | Complete | |

## Validation Results

| Level | Status | Notes |
|---|---|---|
| Static Analysis | Pass | fmt; clippy `-D warnings`, all features and no default features |
| Tests | Pass | 396 passed, 0 failed (CI command); CLI unit tests 4/4; CLI e2e 6/6 |
| Doc tests | Pass | |
| Integration (live) | Pass | Real binaries with a scratch config. Set a 5.1 layout, 6 routes with trims and delays, a default sink and processing through the CLI; killed and restarted the daemon; `routing show` and `processing show` matched. A bad route printed the daemon's message (`unknown sink: null:99 … (400 Bad Request)`) |
| Edge cases | Pass | Unavailable routes kept across unrelated saves; corrupt file moved aside; newer file never overwritten; `AppState::new` and `--no-config` write nothing; a layout change prunes stored routes |

## Files Changed

| File | Action |
|---|---|
| `crates/daemon/src/persist.rs` | CREATED: config schema and store, 4 unit tests |
| `crates/daemon/tests/persistence_tests.rs` | CREATED: 6 tests |
| `crates/cli/src/setup.rs` | CREATED: setup commands, 4 unit tests |
| `.claude/PRPs/plans/persistence-and-cli.plan.md` | CREATED |
| `crates/daemon/src/lib.rs` | UPDATED: config handle, restore, remember |
| `crates/daemon/src/api.rs` | UPDATED: hooks, `get_config` |
| `crates/daemon/src/main.rs` | UPDATED: flags, restore, route |
| `crates/daemon/Cargo.toml` | UPDATED: `toml`, `dirs` |
| `crates/cli/src/main.rs` | UPDATED: commands, `read_response`, `transport seek` |
| `crates/cli/tests/e2e_daemon_cli.rs` | UPDATED: `--no-config --output null`; transport test loads a file; new setup e2e |
| `docs-site/src/guide/configuration.md` | REWRITTEN |
| `docs-site/src/guide/cli-tui.md`, `docs-site/src/api/reference.md`, `crates/daemon/openapi.yaml` | UPDATED |

## Deviations from Plan
- **Route syntax.** I used `SPEAKER=SINK@CHANNEL[,trim=DB][,delay=MS]`, not colon-separated fields, because sink ids contain colons. While documenting it I found that ALSA ids also contain commas (`hdmi:CARD=PCH,DEV=0`), so the parser now splits at the last `@` first.
- **Layout changes.** `set_layout` also prunes stored routes for removed speakers, mirroring the engine, so the file does not keep dead routes.

## Issues Encountered
- **The e2e tests wrote to the user's real config.** The CLI e2e tests start the real daemon binary, which now saves to the platform config directory by default. One run created `~/.config/audio-ninja/daemon.toml`, holding the stereo layout from `e2e_layout_set_get`. I deleted the file and the directory it created; neither existed before that run. The e2e daemon now runs with `--no-config --output null`, and later runs confirmed nothing is written there.
- **A stale e2e test.** `e2e_transport_flow` had been failing since Phase 1: playing without a file returns 409. It now generates a WAV with `measure-sync generate` and loads it first.
- **CI does not fail on test failures (pre-existing; CI left unchanged).** In `.github/workflows/ci.yml` the test step is `cargo test … | cargo2junit > … || true`, and no later step checks the JUnit file. Failing tests therefore never fail CI. The `--lib --test '*'` filter also skips unit tests in binary crates (the CLI's `setup.rs` tests). Suggested fix: drop `|| true`, or add a step that fails on JUnit failures, and add `--bins`.

## Tests Written

| Test File | Tests | Coverage |
|---|---|---|
| `crates/daemon/src/persist.rs` | 4 | round trip (with layout enums and durations), empty file, invalid file moved aside, newer version kept |
| `crates/daemon/tests/persistence_tests.rs` | 6 | restart round trip over HTTP, unavailable routes kept, layout prunes routes, corrupt file, newer file, no config |
| `crates/cli/src/setup.rs` | 4 | route parsing (comma and colon ids, options), parse errors, processing values, meter bar |
| `crates/cli/tests/e2e_daemon_cli.rs` | +1 (and 1 fixed) | setup commands against a live daemon |

## Next Steps
- [ ] Phase 5 part 2: the GUI. Implement the console redesign plan, wired to sinks, routing, processing and real meters.
- [ ] Phase 4: Snapcast sink.
