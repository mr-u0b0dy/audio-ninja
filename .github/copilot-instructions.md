# Copilot Instructions

## Scope
This repo is an OSS wireless immersive audio platform (IAMF-first) with flexible speaker layouts, networked transport/sync, DSP, and room calibration.

**Architecture**: Cargo workspace with client-server design
- `crates/core/` - Core library (audio-ninja crate)
- `crates/daemon/` - Background engine service with REST API
- `crates/gui/` - The app: one React UI (`ui/`) for the desktop (Tauri) and for browsers (served by the daemon)
- `crates/android/` - The same app for Android, and the phone as a speaker
- `crates/cli/`, `crates/speaker/` - The command line, and the program that makes another computer a speaker
- `crates/proto/`, `crates/board-speaker/`, `firmware/` - The speaker protocol, and the firmware for ESP32 boards
- `crates/iamf/`, `crates/iamf-sys/` - IAMF decoding, around AOM's libiamf

## Coding style
- Rust 2021, prefer explicit structs and enums; avoid unnecessary macros.
- Keep functions small and focused; add concise comments only when logic is non-obvious.
- Serialization uses `serde`; error handling via `anyhow`/`thiserror` where appropriate.
- Maintain ASCII-only unless existing files require otherwise.
- Run `cargo clippy --fix` before committing; address warnings.

## Architecture guidelines
- **Workspace structure**: All code in `crates/` with shared dependencies in root Cargo.toml
- **Daemon-first**: Core audio engine runs in daemon service; the app and the CLI are thin clients
- **REST API**: Daemon exposes HTTP API on port 8080 for control and monitoring
- **Production-Ready**: Audio I/O abstraction complete, trait-based for pluggable backends (see Audio I/O section)
- Maintain clear separation: iamf (`crates/iamf`, libiamf decoding), decode (files), render (object/channel mapping), sink (outputs), clock/timesync/ptp (sync), calibration (measurement/EQ), dsp (filters).
- Renderer must support arbitrary layouts (2.0 through height layouts like 9.1.6) with downmix/upmix rules.
- Transport should carry timestamps and support PTP/NTP-based skew correction.
- Calibration flow: measure → solve delays/trims/EQ → apply via DSP configs (e.g., CamillaDSP/BruteFIR).

## Licensing
- SPDX: Apache-2.0 in sources; LICENSE file present. No GPL/LGPL code, copied or linked, and no FFmpeg.
- Proprietary formats and codecs that need a licence are out of scope.
- New dependencies must pass `make licences` (deny.toml); third-party code and images go into NOTICE. See CONTRIBUTING.md, "Licences".

## Testing
- Add unit tests for serialization, transport, renderer mappings, and calibration math
- Prefer property/fuzz tests for parsers
- Add integration tests for daemon API endpoints
- Target 80%+ coverage for core library

## Workspace Commands
```bash
# Build entire workspace
cargo build --workspace --release

# Build specific crate
cargo build -p audio-ninja-daemon --release

# Run tests
cargo test --workspace

# Run end-to-end daemon ↔ CLI tests
cargo test -p audio-ninja-cli --test e2e_daemon_cli

# Lint and fix
cargo clippy --workspace --fix

# Build the app, and run the daemon that serves it on http://localhost:8080
make run-daemon

# Run the desktop app
make run-gui

# Run core benchmarks
cargo bench -p audio-ninja --bench main_benchmarks
```

## Build Optimization
- Profiles: `.cargo/config.toml` sets `strip = true`, `lto = "thin"`, `codegen-units = 1`, `opt-level = 3` for `release`/`bench`; `panic = "abort"` in `release` to reduce size. `dev` uses `debug = 0` and `incremental = false` to curb target bloat.
- First-run builds: E2E tests wait up to 60s for the daemon to start to accommodate compilation when using `cargo run` during tests.
- Measure size: Use `cargo clean` before measuring and `du -sh target target/release` to profile footprint.
- Desktop app: Tauri pulls GTK/WebKit on Linux; expect larger `deps`. Build with `--release` for smaller binaries.
- CI caching: Cache cargo registry and `target` to speed builds.

Example GitHub Actions cache:
```yaml
- uses: actions/cache@v4
  with:
    path: |
      ~/.cargo/registry
      ~/.cargo/git
      target
    key: ${{ runner.os }}-cargo-${{ hashFiles('**/Cargo.lock') }}-profiles-${{ hashFiles('.cargo/config.toml') }}
    restore-keys: |
      ${{ runner.os }}-cargo-
```

## Contributions
- Keep new files small and purposeful; avoid large auto-generated blobs.
- Document new public APIs with brief Rust doc comments.

## Documentation Site

**Location**: `docs-site/`, built with Astro and Starlight. [docs-site/README.md](../docs-site/README.md) says how
to run it, write a page, link to files and keep old addresses working.

- Pages: `docs-site/src/content/docs/`; the sidebar is in `docs-site/astro.config.mjs`
- Primary roadmap: `docs-site/src/content/docs/todo/index.md`
- Design of the app and the site: `docs-site/src/content/docs/design/ui-spec.md` (the "Daylight plan")
- Colours and font come from the app (`crates/gui/ui/src/styles/tokens.css`, `fonts.css`) through
  `docs-site/src/styles/theme.css`: never write a colour's value there

```bash
cd docs-site
npm ci
npm run dev      # http://localhost:4321/audio-ninja/
npm run build    # stops on a broken link
npm run lint     # markdownlint
npm test         # the built site in a browser
```

A merge to `main` that changes the site publishes it to GitHub Pages.

## What to work on

- The plan is `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`: a card for every item, its status, and the Agent
  Rules that every change follows.
- The public roadmap, `docs-site/src/content/docs/todo/index.md`, takes its statuses from that plan: run
  `npm run roadmap` in `docs-site/` after changing one.
- The app is in `crates/gui/ui/` (React, TypeScript, Vite); `crates/gui/README.md` explains its code. `make ui`
  builds it, `make ui-check` lints and tests it (Node.js 22.12 or newer).
