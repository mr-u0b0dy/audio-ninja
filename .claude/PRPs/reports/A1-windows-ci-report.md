# Implementation Report: Windows CI + required Windows checks (A1)

## Summary
CI now runs clippy, dev and release builds and the full nextest suite on `windows-latest`
next to Linux and macOS. The whole suite passed on Windows on the first run, so no
platform `cfg` fixes were needed. `CONTRIBUTING.md` documents the jobs, the `main`
ruleset and the rule against renaming required jobs. No existing required check changed
name.

## Assessment vs Reality

| Metric | Predicted (Plan) | Actual |
|---|---|---|
| Complexity | Small to medium | Small |
| Files | workflow + fixes + docs | 7 (1 workflow, 3 docs, CHANGELOG, plan, report, PRD row) |
| Windows-only code fixes | Unknown | None needed |

## Tasks Completed

| # | Task | Status | Notes |
|---|---|---|---|
| 1 | Workflow | Done | `clippy` is a matrix over Linux + Windows; the Linux job keeps the name `Clippy Lints` through a name expression. `build` and `test` gained `windows-latest` / `x86_64-pc-windows-msvc`. Release artifacts include `.exe` names and fail if none is found |
| 2 | Windows-only fixes | Done (none needed) | Cross-checked clippy for `x86_64-pc-windows-msvc` locally, then CI: 548/548 nextest tests passed on Windows, no flaky retries, same 6 skipped as Linux |
| 3 | Docs | Done | `CONTRIBUTING.md` "CI and Branch Rules"; `guide/installation.md` Windows paragraph (build from source, tested in CI only, no installer until F4); CHANGELOG Unreleased; PRD status row |

## Validation Results

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Pass |
| Windows clippy cross-check (`--target x86_64-pc-windows-msvc --all-targets --all-features -D warnings`) | Pass |
| `make dev` locally (Linux) | Not run past fmt: clippy and tests need `libasound2-dev`, which isn't installed in the agent's cloud computer. No Rust code changed in this phase; Linux clippy and tests ran in CI instead |
| CI `Clippy Lints (windows-latest)` | Pass |
| CI `Build (windows-latest / dev)` and `/ release` | Pass |
| CI `Test (windows-latest)` | Pass: 548 run, 548 passed, 6 skipped, ~89 s; doc tests pass |
| CI Linux and macOS jobs | Pass (macOS had one FLAKY test, see Issues) |

## New check names (maintainer step)
Add to the `protected` ruleset on `main`:
- `Clippy Lints (windows-latest)`
- `Build (windows-latest / dev)`
- `Build (windows-latest / release)`
- `Test (windows-latest)`

**Update 2026-12-25:** the dev-profile build jobs were dropped from CI at the maintainer's request, so the
Windows checks to require are now three: `Clippy Lints (windows-latest)`,
`Build (windows-latest / release)` and `Test (windows-latest)`.

## Issues Encountered
- **macOS routing tests are flaky** (not Windows, not fixed here): on this PR's first run
  `audio_engine::tests::test_manual_routing_maps_channels` failed once on macOS and passed
  on retry (FLAKY 2/3). On `main` (run 51604782842, 2026-12-24 14:28 UTC)
  `routing_tests::test_51_renders_onto_8_channel_sink_in_configured_order` failed all three
  tries on macOS. Both route audio through the engine thread; worth a separate fix under
  Agent Rule 5.
- Cross-compiling clippy for Windows needs `clang-cl` + `llvm-lib`, and a stub `malloc.h`
  for criterion's `alloca` build script when no Windows SDK is present. Documented in
  `CONTRIBUTING.md`.
- The claim PR (#51) and this PR both edit the A1 status row. #51 merged first; this
  branch was rebased and keeps `complete`. With several agents merging at once, auto-merge
  waits on "branch up to date", so each PR may need more than one rebase.

## Licences
No new dependencies.

## Hardware
Tested in CI only. Nobody has run Audio Ninja on Windows with a real audio device; the
runners have no audio output, so cpal device code paths that need a device are not
exercised on Windows.
