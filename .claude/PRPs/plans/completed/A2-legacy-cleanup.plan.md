# Plan: A2, legacy scaffolding cleanup

## Summary
Delete the early scaffolding in `crates/core` that nothing in the engine uses, so nobody
extends a stub by mistake and B2 can define the IAMF source API on top of `crates/iamf`.

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase A2
- **Branch**: `feat/A2-legacy-cleanup`
- **Complexity**: Medium (large deletion, small behaviour surface)

## What uses what (checked on `main` after B1)
| Module | Used outside itself and its tests by | Decision |
|--------|--------------------------------------|----------|
| `ble.rs` | nothing | Delete; C8 builds fresh |
| `ffmpeg.rs` | `pipeline.rs` | Delete; B2 owns the API |
| `iamf.rs` | `ffmpeg.rs`, `pipeline.rs` | Delete: decoder returned silence, object mapping was a copy. `crates/iamf` decodes, `render`/`vbap`/`hoa` render |
| `pipeline.rs` | nothing | Delete (cannot build without the two above) |
| `transport.rs` | `network`, `jitter`, `sync`, `latency` | Delete; `speaker_proto` is the wire format, `sink::aes67` has its own RTP |
| `sync.rs` | nothing | Delete; `clock`, `timesync` and `ptp` are the real clocks |
| `network.rs` | daemon `EngineState::start_discovery` (created an empty registry) | Delete, with the daemon field |
| `fec.rs` | `network.rs` | Delete (H4's card expects A2 to remove it) |
| `jitter.rs` | nothing | Delete: buffers the legacy `RtpPacket`; `speaker.rs` has the real playout buffer |
| `control.rs` | nothing | Delete: a loopback queue |
| `latency.rs` | daemon uses `LatencyBudget` | Keep `LatencyBudget`, `LatencyStage`, `align`; delete the compensator and buffers built on the legacy clock |

`fec`, `jitter`, `pipeline`, `control`, `latency`, the fuzz targets and the daemon's
discovery field are outside the card's Touches list. The first five only exist to serve the
listed modules. Rule 6 therefore says: leave the PR for the maintainer to merge.

## Behaviour
- `POST /api/v1/speakers/discover` never searched for anything. The route stays and still
  answers 202, so clients don't break; it is marked deprecated in the API docs.
- `audio-ninja speaker discover` says how speakers really join instead of claiming that a
  search started. The TUI's Speakers hint does the same.
- Nothing else changes for someone running the daemon. No config format change.

## Steps
1. Test first: CLI `speaker discover` prints how speakers join and needs no daemon.
2. Delete modules and their tests; keep the layout/downmix tests from `iamf_tests.rs` as
   `mapping_tests.rs` and the budget test as `latency_tests.rs`.
3. Point the fuzz targets at parsers that are in use.
4. Drop `bincode` and `uuid` from `crates/core`.
5. Reword the last `placeholder` comments (`hrtf`, `dspconfig`, `input`) to say what the
   code does.
6. Docs: README, CONTRIBUTING, SECURITY, copilot instructions, docs-site pages, OpenAPI,
   CHANGELOG, PRD row; delete `codec_integration.md` (a guide to filling in the stubs).

## Done when
- `rg -i 'placeholder|stub' crates/*/src` finds nothing but test doubles.
- `make dev`, clippy and tests with `--all-features`, and `cargo doc` pass.

## Not in scope
- The legacy `/speakers` registry (always empty; real outputs are `/sinks`).
- The "System Audio Loopback" entry in the input list, which cannot be opened (D1).
- `firmware_update.md` and the rest of the homepage copy (H4–H6).
