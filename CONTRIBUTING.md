# Contributing to Audio Ninja

Thank you for your interest in contributing to Audio Ninja! This document provides guidelines and instructions for contributing.

## Code of Conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). By participating, you are expected to uphold this code.

## How to Contribute

### Reporting Bugs

Before creating a bug report:
1. Check the [issue tracker](https://github.com/mr-u0b0dy/audio-ninja/issues) for existing reports
2. Verify the bug exists in the latest version

When filing a bug report, include:
- Clear, descriptive title
- Steps to reproduce the behavior
- Expected vs actual behavior
- Environment details (OS, Rust version, hardware)
- Relevant logs or error messages

### Suggesting Features

Feature requests are welcome! Please:
1. Check existing issues/discussions first
2. Provide clear use case and rationale
3. Consider implementation approach
4. Be open to discussion and feedback

### Pull Requests

1. **Fork and Clone**
   ```bash
   git clone https://github.com/mr-u0b0dy/audio-ninja.git
   cd audio-ninja
   ```

2. **Create a Branch**
   ```bash
   git checkout -b feature/your-feature-name
   # or
   git checkout -b fix/issue-number-description
   ```

3. **Make Changes**
   - Follow the [coding style](#coding-style)
   - Add tests for new functionality
   - Update documentation as needed
   - Test in workspace context:
     ```bash
     # Build all crates
     cargo build --workspace
     
     # Run all tests
     cargo test --workspace
     
     # Check specific crate
     cargo check -p audio-ninja-daemon
     cargo check -p audio-ninja-cli
     
     # Test CLI commands
     cargo run -p audio-ninja-cli -- --help
     ```
   - Ensure all tests pass

4. **Commit**
   ```bash
   # Add SPDX header to new files
   
   # Run tests
   cargo test --workspace
   
   # Run linters and auto-fix
   cargo clippy --workspace --fix --allow-dirty
   cargo fmt --all
   
   # Commit with descriptive message
   git commit -m "feat: brief description"
   # or: fix:, docs:, refactor:, test:, chore:
   ```

5. **Push and Create PR**
   ```bash
   git push origin feature/your-feature-name
   ```
   Then create a pull request on GitHub.

### Pull Request Guidelines

- **Title**: Clear, concise description of changes
- **Description**: 
  - What problem does this solve?
  - How does it solve it?
  - Link related issues (`Fixes #123`)
  - List any breaking changes
- **Tests**: Include tests for new features/fixes
- **Documentation**: Update docs for user-facing changes
- **Commits**: Keep commits atomic and well-described
- **Size**: Prefer smaller, focused PRs over large changes

### CI and Branch Rules

`.github/workflows/ci.yml` runs only what a change needs:

| Job | When | Runs on | What it checks |
|-----|------|---------|----------------|
| Lint | PRs that change code | Linux | `cargo fmt --all -- --check`, Clippy and rustdoc on the workspace, both with `-D warnings`, and that every file has the same version (`scripts/check-version.sh`) |
| Test | PRs that change code outside `crates/gui` and `crates/android/gen` | Linux, macOS, Windows | `cargo nextest run --profile ci` (unit, integration and binary tests, except `e2e_`), then doc tests. Compiler warnings fail it |
| UI | PRs that change `crates/gui/ui/`, `crates/daemon/openapi.yaml` or the workflow | Linux, macOS, Windows | `npm test` and `npm run build` for the app's UI; on Linux also ESLint, Prettier, and that the UI's API types match `openapi.yaml` (run `make ui-types` after changing it) |
| App End to End | PRs that change the app, the daemon or the core library | Linux | The built app in a browser, on a real daemon: see [End-to-end tests of the app](#end-to-end-tests-of-the-app) |
| Licences | PRs that change a `Cargo.toml`, `package-lock.json`, vendored code or a licence rule; nightly | Linux | Every crate and npm package has a licence we can ship, and the list of them for packages can be made: see [Licences](#licences) |
| Docs Site | PRs that change `docs-site/`, `crates/daemon/openapi.yaml`, the app's colours or font, or the workflow | Linux | The site builds without a broken link, markdownlint, the roadmap page has the statuses of the plan, the API reference has what `openapi.yaml` says, and the pages in a browser: accessibility in both themes, phone width, search, old addresses, Lighthouse. See [docs-site/README.md](docs-site/README.md) |
| Linux packages | PRs that change `packaging/linux/`, the desktop app's Rust code, a program's `Cargo.toml` or the workflow; nightly | Debian, Ubuntu, Fedora, Arch | The `.deb`, `.rpm` and Arch packages build, and can be installed, used, updated and removed on fresh systems: see [Release process](docs-site/src/content/docs/developers/releasing.md#the-linux-packages) |
| Installers | PRs that change `packaging/windows/` or `packaging/macos/`, the desktop app's Rust code, a program's `Cargo.toml` or the workflow; nightly | Windows, macOS | The installers build, and can be installed, used, updated and removed: see [Release process](docs-site/src/content/docs/developers/releasing.md#the-windows-and-macos-installers) |
| Android | PRs that change `crates/android/`, `packaging/android/`, what only the Android app has in the UI, the code of network speakers, or the workflow; nightly | Linux | The Android app builds, and works on an emulated phone against a real daemon: see [Tests of the Android app](#tests-of-the-android-app) |
| Raspberry Pi | PRs that change `packaging/raspberry-pi/` or its workflow. Not nightly | Linux on ARM | The two images for a memory card build, start on an emulated Raspberry Pi 3 and can be set up and used there: see [Release process](docs-site/src/content/docs/developers/releasing.md#the-raspberry-pi-images) |
| ESP32 speaker | PRs that change `firmware/`, `crates/proto/`, `crates/board-speaker/`, the vendored Opus or its workflow. Not nightly | Linux | The firmware builds for both chips, starts on Espressif's emulator, and can be set up and played on there: see [Release process](docs-site/src/content/docs/developers/releasing.md#the-firmware-for-esp32-boards) |
| CI passed | Every PR | Linux | Every job above passed or wasn't needed |
| Release Build | Nightly, by hand | Linux, macOS, Windows | The release profile builds; Clippy on macOS and Windows |
| Coverage | Nightly, by hand | Linux | Uploads coverage to Codecov |

`.github/workflows/iamf-conformance.yml` compares IAMF playback with AOM's 333 test streams, a 5 GB download. It runs only on PRs that change the IAMF code (`crates/iamf`, `crates/iamf-sys`, `crates/core/src/decode`) and by hand. It isn't a required check, so look at it before merging such a PR.

`.github/workflows/devcontainer.yml` opens the container of [.devcontainer/](.devcontainer/README.md) and runs the tests in it. It runs only on PRs that change that container and by hand, and isn't a required check either.

- The lists of commands and options in the documentation come from the programs. A test fails when they differ, and
  says which command writes them again.
- A PR that changes only Markdown, `docs-site/`, `packaging/`, `firmware/`, `.claude/` or `assets/` skips Lint and Test.
- A new push to a PR cancels the run before it.
- Merging a PR doesn't test it again on `main`: it was already tested up to date with `main`. Lint and Test run on `main` after a direct push, and after a change to a `Cargo.toml` or to the workflow, to refresh the build caches that PRs read.
- The nightly run skips a day when `main` hasn't changed. If it fails, fix `main` first. To run everything now, use **Run workflow** on the CI workflow.
- The desktop app's Rust code (`crates/gui`) is compiled only in Linux packages and Installers. Clippy and its tests don't run in CI. Of `crates/android`, Lint and Test have what every system can run, which is the phone as a speaker (`src/speaker.rs`); the rest is compiled only in the Android job. The UI of both (`crates/gui/ui/`) has the UI job. The Test job compiles the daemon without the UI, so it checks how the daemon serves files but not the real ones; the nightly release build includes them. Run `make dev` for both: it builds the UI (Node.js 22.12 or newer), checks it, then runs the Rust checks.

`main` is protected by the `protected` ruleset:

- Changes land through pull requests only.
- The branch must be up to date with `main` before it merges. GitHub re-runs the checks after an update.
- One check must pass: `CI passed`. It covers Linux, macOS and Windows.
- Repository admins can bypass the rules.

A required check is matched by its job name, so don't rename `CI passed`: that would block every merge until the ruleset is updated. Add a new PR job to its `needs` list and to its check. Don't require the other jobs in the ruleset: a skipped matrix job never reports its name, and the merge would wait forever.

The `ci` nextest profile (`.config/nextest.toml`) retries a failed test twice, because shared runners sometimes pause for tens of milliseconds. A test that only passes on a retry shows as FLAKY: fix it, don't accept it.

#### End-to-end tests of the app

`crates/gui/ui/e2e/` runs the built app in Chromium (Playwright) against a real daemon with a null output and a simulated microphone (the daemon's hidden `--simulated-mic`). It walks through the first setup, playing, editing a layout, calibrating and pairing a second device. It checks every screen with axe on a phone and a desktop, in both themes: no problem may be "serious" or worse. It compares every screen at three widths with a picture. A test also fails on anything the browser reports as an error.

`make ui-e2e` builds the app and the daemon, downloads the browser and runs them all. For one file, run `npm run e2e -- player` in `crates/gui/ui/`; build the daemon again after changing the app, because it has the app in it.

#### Screenshots of the app

The pictures in `crates/gui/ui/e2e/screenshots/` are what CI's Linux draws. When a change is meant to show, the App End to End job fails, takes new pictures and writes them into its log. Save them from there, look at each one, and commit them:

```bash
cd crates/gui/ui
gh api repos/mr-u0b0dy/audio-ninja/actions/jobs/JOB_ID/logs | node scripts/screenshots.mjs save
```

`JOB_ID` is the number after `/job/` in the address of the failed job. On Linux, `npm run e2e -- screenshots --update-snapshots=changed` usually draws the same.

#### Tests of the Android app

`crates/gui/ui/e2e-android/` installs the app on a phone or an emulator that `adb` sees and uses it through the WebView's remote debugging, against a daemon as in the tests above. It connects with a typed code and with a QR code in front of the emulator's camera, finds a daemon that announces itself, plays, pauses, goes back, saves a file and starts again, and looks for the code in the app's files. CI does this on Android 16 and 17, and on Android 10 checks that the app opens and says when the WebView is too old. On all three it locks the phone, presses the buttons on the lock screen and the volume keys, and looks at what the daemon does and what Android has in its media session. Then it makes the phone a speaker, and looks at what it plays, how far from in time that is, and what ends it. Last, the phone is the microphone of a calibration: the daemon takes the sound from its simulated microphone, and the test is that the phone records exactly while it should.

[`crates/android/README.md`](crates/android/README.md) says what building needs. Then `npm run e2e:android` in `crates/gui/ui/` runs the tests. They remove an installed Audio Ninja first, with its daemons.

To check Windows-specific code from Linux before pushing, cross-run clippy:

```bash
rustup target add x86_64-pc-windows-msvc
cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features \
  --target x86_64-pc-windows-msvc -- -D warnings
```

This needs `clang-cl` and `llvm-lib` for the few C build scripts (set `CC_x86_64_pc_windows_msvc=clang-cl` and `AR_x86_64_pc_windows_msvc=llvm-lib`). Without the Windows SDK, the `alloca` build script (pulled in by criterion) also needs a `malloc.h` on the include path that declares `void *_alloca(size_t);`. The cross-check doesn't run tests; CI does.

## Development Guidelines

### Coding Style

**Rust Style**
- Use Rust 2021 edition
- Follow `rustfmt` defaults (run `cargo fmt`)
- Address all `clippy` warnings (run `cargo clippy`)
- Prefer explicit types over inference in public APIs
- Use `anyhow` for application errors, `thiserror` for library errors

**Module Organization**
- Keep modules small and focused
- Use clear separation of concerns
- Maintain public API stability
- Document public items with `///` doc comments

**Workspace Structure**
- Core library code goes in `crates/core/src/`
- Daemon service code in `crates/daemon/src/`
- The app's UI in `crates/gui/ui/src/`, its desktop window in `crates/gui/src/`
- Shared dependencies defined in workspace root `Cargo.toml`
- Examples in `crates/core/examples/`
- Tests in `crates/core/tests/` (integration) or alongside code (unit)

**Naming Conventions**
- `snake_case` for functions, variables, modules
- `CamelCase` for types, traits, enums
- `SCREAMING_SNAKE_CASE` for constants
- Descriptive names over abbreviations

**Comments**
- Add comments for non-obvious logic
- Use doc comments (`///`) for public APIs
- Keep comments concise and up-to-date
- Prefer code clarity over excessive comments

**Testing**
- Unit tests in same file under `#[cfg(test)] mod tests`
- Integration tests in `tests/` directory
- Test edge cases and error conditions
- Use descriptive test names: `test_feature_behavior`

**Example**
```rust
// SPDX-License-Identifier: Apache-2.0

//! Module description
//!
//! Longer explanation of purpose and usage.

use std::collections::HashMap;
use anyhow::Result;

/// A spatial audio renderer using VBAP.
///
/// # Examples
///
/// ```
/// let renderer = VbapRenderer::new(speakers);
/// let gains = renderer.render(&source_position);
/// ```
pub struct VbapRenderer {
    speakers: Vec<Speaker>,
    triplets: Vec<Triplet>,
}

impl VbapRenderer {
    /// Creates a new VBAP renderer.
    pub fn new(speakers: Vec<Speaker>) -> Self {
        let triplets = Self::find_triplets(&speakers);
        Self { speakers, triplets }
    }
    
    /// Renders a source position to speaker gains.
    pub fn render(&self, source: &Vec3) -> Vec<f32> {
        // Implementation
    }
    
    fn find_triplets(speakers: &[Speaker]) -> Vec<Triplet> {
        // Helper method
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_renderer_creation() {
        let speakers = create_test_speakers();
        let renderer = VbapRenderer::new(speakers);
        assert_eq!(renderer.speaker_count(), 2);
    }
}
```

### File Headers

All source files must include the SPDX license identifier:

```rust
// SPDX-License-Identifier: Apache-2.0
```

### Licences

Audio Ninja is Apache-2.0, and everything in it must fit that.

- **No GPL, LGPL or AGPL code**, copied or linked. Don't read such a project's source to write
  ours: work from the specification, and name it (with its version) in the module's documentation.
- **Code taken from a permissively licensed project** is welcome with its notice: put the licence
  text in `crates/core/licenses/`, an entry in `NOTICE`, and the file in
  `scripts/third-party-licenses.sh`. That counts for formulas with someone's constants too.
- **Dependencies** must pass `make licences`. `deny.toml` lists the licences a crate may have,
  `crates/gui/ui/scripts/check-licenses.mjs` those of an npm package. Install its tools with
  `cargo install --locked cargo-deny` and `cargo install --locked --features cli cargo-about`.
- **Images, fonts and sounds** need a line in `assets/README.md` that says where they come from.
- **Proprietary formats** (Dolby, DTS and the like) are out of scope. Name other companies'
  products only to say what Audio Ninja works with. See the site's
  [Legal page](docs-site/src/content/docs/legal.md).

### Architecture Guidelines

**Separation of Concerns**
- `crates/iamf`: IAMF decoding (libiamf)
- `decode`, `netstream`: Opening files and streams, and decoding them
- `render`, `spatial`: Loudness, compression, and placing channels on the speakers of a room
- `bass`, `seat`: Subwoofers, and the sound at another seat
- `sink`: Outputs (local devices, network speakers, Snapcast, Sendspin, AES67, HTTP streams)
- `clock`, `timesync`, `ptp`: Engine time and clock sync
- `crates/proto`: The speaker protocol and the clock, which programs and boards share. It has to build for an ESP32 too
- `calibration`: Room measurement and correction
- `dsp`: Audio processing filters
- `room_noise`, `anti_noise`: What a microphone hears of the room's noise, and the opposite of a hum

**Transport Layer**
- Carry timestamps for synchronization
- Support PTP/NTP clock sync
- Handle packet loss gracefully

**Renderer**
- Support arbitrary layouts (2.0 to 9.1.6+)
- Implement downmix/upmix rules
- Maintain energy preservation

**Calibration**
- Measure → Solve → Apply workflow
- Export for CamillaDSP
- One seat: `seat` moves delays and levels to another

### Testing

**Test Coverage**
- Aim for high coverage of core functionality
- Test both success and failure paths
- Include edge cases and boundary conditions
- Test integration between modules

**Test Organization**
```
crates/core/tests/           # one file for each subject, such as:
  ├── calibration_tests.rs  # Calibration
  ├── mapping_tests.rs      # Layout presets
  ├── spatial_tests.rs      # Placing channels on a room
  ├── speaker_tests.rs      # Network speakers
  └── timesync_tests.rs     # Clock sync over UDP
crates/daemon/tests/         # The API, on a daemon without sound
crates/gui/ui/src/           # The app's tests, beside what they test
```

**Running Tests**
```bash
# All tests
cargo test

# Specific module
cargo test vbap

# With output
cargo test -- --nocapture

# Single test
cargo test test_name
```

### Documentation

**Code Documentation**
- Public APIs must have doc comments
- Include examples in doc comments where helpful
- Document panics, errors, and safety concerns
- Keep docs synchronized with code

**Project Documentation**
- Update the page of the docs site for user-facing changes, following
  [Write documentation](docs-site/src/content/docs/developers/writing-docs.md)
- Include usage examples
- Document breaking changes

**Commit Messages**
```
Type: Brief description (50 chars or less)

More detailed explanation if needed. Wrap at 72 characters.
Explain what changed and why, not how (code shows how).

- Bullet points are okay
- Use present tense: "Add feature" not "Added feature"

Fixes #123
```

Common types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `chore`

## Project Structure

```
audio-ninja/
├── .github/
│   ├── workflows/          # CI/CD
│   └── copilot-instructions.md
├── crates/
│   ├── core/              # Core library
│   │   ├── src/
│   │   │   ├── lib.rs     # Library root
│   │   │   ├── decode/    # Opening and decoding files
│   │   │   ├── spatial.rs # Placing channels on a room
│   │   │   ├── vbap.rs    # VBAP renderer
│   │   │   ├── hoa.rs     # HOA decoder
│   │   │   ├── hrtf.rs    # Binaural rendering
│   │   │   ├── loudness.rs # ITU-R BS.1770, compression, the limiter
│   │   │   ├── timesync.rs # Clock sync over UDP
│   │   │   ├── sink/      # Outputs: devices and network speakers
│   │   │   ├── calibration.rs # Room calibration
│   │   │   └── ...
│   │   ├── examples/      # Example programs
│   │   └── tests/         # Integration tests
│   ├── daemon/            # Background service
│   │   ├── src/
│   │   │   ├── main.rs    # Entry point
│   │   │   ├── lib.rs     # Library for testing
│   │   │   ├── api.rs     # REST API handlers
│   │   │   └── engine.rs  # State management
│   │   └── tests/         # API tests
│   ├── proto/             # Native speaker protocol (RTP), engine time, clock-offset estimation
│   ├── speaker/           # audio-ninja-speaker, the network speaker program
│   ├── board-speaker/     # What a speaker on a small board does, without the board
│   ├── iamf/, iamf-sys/   # IAMF decoding, around AOM's libiamf
│   ├── android/           # The app for Android (Tauri, Kotlin)
│   ├── gui/               # The app
│   │   ├── src/           # Desktop window (Tauri)
│   │   └── ui/            # The UI, for the desktop and browsers (React, TypeScript)
│   └── cli/               # Command-line interface
│       ├── src/
│       │   └── main.rs    # CLI implementation
│       └── README.md      # CLI documentation
├── docs-site/             # The documentation (Astro, Starlight)
├── firmware/              # Firmware for ESP32 boards, with a compiler of its own
├── packaging/             # Packages, installers and Raspberry Pi images
├── scripts/               # What builds and checks them
├── Cargo.toml            # Workspace root
├── README.md
├── CONTRIBUTING.md
└── LICENSE
```

## Workspace Commands

```bash
# Build entire workspace
cargo build --workspace --release

# Build specific crate
cargo build -p audio-ninja-daemon --release
cargo build -p audio-ninja-cli --release
cargo build -p audio-ninja-gui --release

# Run tests
cargo test --workspace

# Lint and fix
cargo clippy --workspace --fix

# Build the app, and run the daemon that serves it on http://localhost:8080
make run-daemon

# Run CLI
cargo run -p audio-ninja-cli --release -- status

# Run the desktop app
make run-gui
```

## Review Process

1. **Automated Checks**
   - All tests must pass
   - Code must be formatted (`cargo fmt`)
   - No clippy warnings
   - Documentation builds without warnings

2. **Manual Review**
   - Code quality and style
   - Test coverage
   - Documentation completeness
   - Architecture fit

3. **Merge**
   - Squash small fixup commits
   - Use descriptive merge commit message
   - Add to `CHANGELOG.md`, under **Unreleased**

## Getting Help

- **Questions**: Use [GitHub Discussions](https://github.com/mr-u0b0dy/audio-ninja/discussions)
- **Issues**: Use [GitHub Issues](https://github.com/mr-u0b0dy/audio-ninja/issues)

## License

By contributing, you agree that your contributions will be licensed under the Apache License 2.0.

---

Thank you for contributing to Audio Ninja! 🥷
