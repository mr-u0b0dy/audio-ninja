# Plan: Windows CI + required Windows checks

## Summary
Add `windows-latest` to the clippy, build and test jobs in `.github/workflows/ci.yml`,
fix whatever fails only on Windows, and document the branch rules in `CONTRIBUTING.md`,
so every PR is checked on Linux, macOS and Windows before it can merge.

## User Story
As a contributor (human or agent), I want CI to tell me when my change breaks Windows,
so that later phases (F4 MSI, K1 Android CI) start from a platform that is known to build.

## Problem → Solution
CI matrix is ubuntu + macos only → the same jobs run on windows-latest, with nextest, and
the maintainer gets the exact new check names to mark as required.

## Metadata
- **Complexity**: Small to medium (depends on what fails on Windows)
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: A1 — Windows CI + required Windows checks
- **Branch**: `feat/A1-windows-ci`

---

## Constraints
- The `main` ruleset requires these check names: `Format Check`, `Clippy Lints`,
  `Build (ubuntu-latest|macos-latest / dev|release)`, `Test (ubuntu-latest)`,
  `Test (macos-latest)`. None of them may change name.
- Touches: `.github/workflows/*`, platform `cfg` fixes, `CONTRIBUTING.md` (plus additive
  doc lines, CHANGELOG and the PRD status row, per Agent Rule 8).
- No change to the real-time audio path or to the persisted config.

## Tasks

### 1. Workflow (the "failing test")
- `clippy`: turn into a matrix over `[ubuntu-latest, windows-latest]`. Keep the Linux job's
  name `Clippy Lints` with a name expression; Windows becomes
  `Clippy Lints (windows-latest)`. macOS is not added: clippy results don't differ enough
  from Linux to justify the minutes, and Windows is the platform with `cfg` differences.
- `build`: add `windows-latest` / `x86_64-pc-windows-msvc`; upload `.exe` names too, and
  fail if no binary was found.
- `test`: add `windows-latest`. The `Run tests` step already uses `shell: bash`
  (Git Bash on Windows runners), so `mkdir -p` and `tee` work unchanged; nextest uses the
  same `ci` profile (two retries, one thread).
- Leave `fmt`, `documentation`, `coverage` and the docs jobs on Linux.

### 2. Windows-only fixes
- Local cross-check first: `cargo clippy --workspace --exclude audio-ninja-gui
  --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings`.
  (Needs `clang-cl` + `llvm-lib`; criterion's `alloca` dev-dependency needs a
  `malloc.h` declaring `_alloca` when no Windows SDK is installed.)
- Then read the first Windows CI run and fix each failure at its cause: paths, sockets
  (`SO_REUSEADDR` semantics, multicast), timer resolution in real-time tests, missing
  audio devices (cpal default device is `None` on runners), line endings.
- Any test that only passes on retry is a bug to fix, not to accept (Agent Rule 5).

### 3. Docs
- `CONTRIBUTING.md`: new "CI and branch rules" section listing the jobs, the three OSes,
  the required checks and the "don't rename required jobs" rule.
- `docs-site/src/guide/installation.md`: the Windows paragraph says CI builds and tests on
  Windows, with no installer yet (F4) and no real-hardware runs.
- `CHANGELOG.md` Unreleased; PRD status row.

## Validation
- `make dev` on Linux.
- Windows clippy cross-check clean.
- PR CI: every Windows job green, nextest summary shows the full suite on Windows.

## Maintainer steps (not doable by the agent)
- Add to the `protected` ruleset: `Clippy Lints (windows-latest)`,
  `Build (windows-latest / dev)`, `Build (windows-latest / release)`,
  `Test (windows-latest)`.
