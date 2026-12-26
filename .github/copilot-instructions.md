# Copilot Instructions

## Scope
This repo is an OSS wireless immersive audio platform (IAMF-first) with flexible speaker layouts, networked transport/sync, DSP, and room calibration.

**Architecture**: Cargo workspace with client-server design
- `crates/core/` - Core library (audio-ninja crate)
- `crates/daemon/` - Background engine service with REST API
- `crates/gui/` - The app: one React UI (`ui/`) for the desktop (Tauri) and for browsers (served by the daemon)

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
- SPDX: Apache-2.0 in sources; LICENSE file present. Avoid adding other licensed code without notice.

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

## Documentation Site (VuePress Theme Hope)

**Location**: `docs-site/` with VuePress Theme Hope 2.x

**Docs & Roadmap Locations**
- Primary roadmap: docs-site/src/todo/README.md
- Design of the app: docs-site/src/design/ui-spec.md
- Navbar/sidebar wiring: docs-site/src/.vuepress/config.ts

**Theme Configuration**:
- **Config file**: `src/.vuepress/config.ts` - Main VuePress and theme configuration
- **Styles**: `src/.vuepress/styles/` - SCSS and CSS customizations
  - `config.scss` - SCSS variable definitions for `$theme-color`
  - `palette.scss` - Theme color variables (`$sidebar-active-color`, `$badge-*`)
  - `index.scss` - Custom styles and CSS variables

**Current Color Scheme** (Dark Orange/Magma Theme):
- **Void Black** (#050203): Main page background
- **Deep Bronze** (#26140D): Card backgrounds, footers, sidebars
- **Magma Orange** (#E65100): Primary buttons, CTAs - Main theme color for links and interactive elements
- **Neon Amber** (#FF8C00): Hover states, icons, gradients - Sidebar highlights, badges, secondary accents
- **Blade Glow** (#FFD580): Text highlights, glowing borders - Accent highlights
- **Mist White** (#F5F5F5): Primary body text and headings

**Setting Theme Colors** (VuePress Theme Hope):

The theme color is configured in `src/.vuepress/styles/config.scss` through the `$theme-color` variable. You can set it in various ways:

**Single color (default):**
```scss
$theme-color: #E65100;
```

**Light and dark mode support:**
You can set different colors for light mode and dark mode:
```scss
$theme-color: (
  light: #E65100,
  dark: #FF8C00,
);
```

**Multiple colors (enables theme color picker):**
If you set multiple theme colors, the first color becomes the default, and the theme provides a color picker:
```scss
$theme-color: #E65100, #FF8C00, #FFD580;
```

**Mixed multiple colors with light/dark modes:**
You can explicitly specify colors for light and dark modes for one or more theme colors:
```scss
$theme-color: (
  (
    light: #E65100,
    dark: #FFD580,
  ),
  #FF8C00,
  #FFD580,
);
```

**To change colors, update:**
1. `src/.vuepress/styles/config.scss` - Set `$theme-color` variable (primary theme color, supports single, multiple, and light/dark modes)
2. `src/.vuepress/styles/palette.scss` - Update `$sidebar-active-color`, `$badge-tip-color`, `$badge-warning-color`
3. `src/.vuepress/styles/index.scss` - Update CSS custom properties `--accent-*`, `--bg-*`, `--text-*`
4. `src/.vuepress/config.ts` - Update `themeColor` object labels for picker display

**Building Documentation**:
```bash
cd docs-site
npm install
npm run docs:build     # Production build
npm run docs:dev       # Development server (localhost:8080)
npm run docs:clean     # Clear cache
```

**Features**:
- Markdown-based content with theme support for callouts, code blocks, mermaid diagrams
- Automatic deployment to GitHub Pages on main branch push
- Theme color picker for visitor customization (when multiple colors defined)
- Responsive design for mobile/tablet/desktop
- Search functionality built-in
- Reference: https://theme-hope.vuejs.press/guide/interface/theme-color.html

## Backlog (working TODO)

### Infrastructure (Completed)
- ✅ Cargo workspace structure with crates/core, crates/daemon, crates/gui
- ✅ Daemon service with REST API (Axum on port 8080)
- ✅ The app (React + TypeScript), on the desktop (Tauri) and in browsers
- ✅ Systemd service file for Linux deployment
- ✅ GitHub Actions CI: fmt, clippy, build, test, benchmarks, doc
- ✅ GitHub Actions Release: automated binary builds (x86_64/aarch64 Linux)

### Core Modules (Completed)
- ✅ crates/iamf, crates/iamf-sys: libiamf decoder (not wired into playback yet)
- ✅ speaker_proto, speaker, sink: native RTP speakers, Snapcast, Sendspin and AES67 outputs
- ✅ clock, timesync, ptp: engine clock, UDP time sync, software PTP
- ✅ latency: latency budget and alignment per output path
- ✅ mapping: VBAP stereo panning, layout presets (2.0 to 9.1.6)
- ✅ spatial: content rendered by position onto any layout (labels, pairwise VBAP, spread)
- ✅ vbap: full 3D VBAP for arbitrary speaker arrays with elevation support
- ✅ hoa: Higher-Order Ambisonics (1st/2nd/3rd order, Basic/Max-rE/In-Phase modes)
- ✅ hrtf: Binaural rendering with 4 headphone profiles (Flat, ClosedBack, OpenBack, IEM)
- ✅ loudness: ITU-R BS.1770-4 measurement, normalization, headroom management
- ✅ drc: Dynamic Range Control with Speech/Music/Cinema presets
- ✅ decode: WAV and FLAC files
- ✅ calibration: Sweep generation, IR analysis, FIR/IIR filter design, DSP export

### Format Support & Codecs
- Wire the libiamf decoder into playback
- Add FFmpeg bindings for AC-3, E-AC-3, TrueHD decoding (licensing permitting)
- Dolby Atmos metadata parser for object positioning and mix presentations
- Support additional codecs: Opus, AAC, FLAC beyond PCM
- Add bitstream validation and conformance tests

### Spatial Renderer & Object Positioning
- ✅ Implement full VBAP for 3D speaker arrays (beyond stereo)
- ✅ Add HOA (Higher-Order Ambisonics) decoder for scene-based elements
- ✅ HRTF processing for binaural downmix
- ✅ Headroom management and loudness normalization per ITU-R BS.1770
- ✅ DRC (Dynamic Range Control) handling
- ✅ Support all layouts: 2.0, 2.1, 3.1, 4.0, 5.1, 5.1.2, 7.1, 7.1.4, 9.1.6, custom

### Transport & Networking
- ✅ Real UDP/RTP sender and receiver (replace loopback)
- ✅ mDNS service discovery for speaker announcement/discovery
- WiFi Direct peer-to-peer mode
- RTSP session management
- Sample-accurate sync across speakers (±5ms tolerance initially, ±1ms target)
- Adaptive bitrate for varying network conditions

### Control Plane & API
- ✅ REST API endpoints: speaker management, layout config, transport control, calibration
- ✅ The app, on the desktop and in browsers
- ✅ CLI tool for command-line control (audio-ninja binary)
- Speaker registration and capability negotiation
- Firmware update mechanism
- Low-bandwidth BLE audio fallback (LC3/BIS for stereo)

### Room Calibration
- ✅ Sweep generation (log sweep, MLS) for impulse response capture
- ✅ IR analysis: peak detection for delay, magnitude response for EQ
- ✅ FIR filter design (linear-phase, windowed sinc)
- ✅ IIR biquad cascade design (PEQ, shelf, high/low-pass)
- ✅ Export to CamillaDSP/BruteFIR config formats
- Microphone input handling (ALSA/PortAudio)
- Multi-point averaging and target curve selection
- Calibration verification loop (re-measure after applying filters)

### DSP Pipeline Integration
- ✅ CamillaDSP integration: config generation, process communication
- BruteFIR integration: convolution engine control
- JACK/PipeWire/ALSA backend selection
- Per-speaker DSP profiles with hot-reload
- Safety limits (clipping prevention, thermal protection)
- Crossover filters for active speaker designs

### SDK & Integration APIs
- ✅ CLI tool for command-line control (10 tests passing)
- Speaker registration API
- Stream configuration API
- Object positioning API (real-time updates)
- Format negotiation and capability exchange
- C API for embedded integration
- Python bindings for scripting
- Example applications (CLI player, web controller)

### Testing & Quality
- ✅ Unit tests: serialization, codec round-trip, renderer mapping (55 tests passing)
- ✅ Integration tests: end-to-end decode→render→transport with loopback
- ✅ Latency measurement and profiling
- ✅ Multi-speaker sync validation (phase alignment)
- ✅ CI pipeline: fmt, clippy, test, benchmark
- ✅ Daemon API endpoint tests (21 tests passing)
- ✅ CLI tests (10 tests passing)
- ✅ End-to-end daemon ↔ CLI integration tests (5 tests passing)
- End-to-end daemon ↔ app tests (roadmap J10)
- Fuzz testing: more parsers (see `crates/core/fuzz`)
- Benchmarking suite with regression tracking (VBAP, HRTF, loudness performance)

### Tooling & Documentation
- ✅ Build instructions (Linux, macOS, embedded targets)
- ✅ API documentation with examples
- ✅ Architecture diagrams
- ✅ Contribution guidelines
- ✅ OpenAPI/Swagger spec for REST API
- REST API usage examples (curl, HTTP clients)
- Daemon usage examples and workflow guides
- Calibration workflow documentation
- Performance benchmarks and latency/throughput specs
- Sequence diagrams for data flow
- Add NOTICE file if third-party code included

## Priority Tasks (Next Steps)

### High Priority (Completed ✅)
1. ✅ **Fix clippy warnings**: Applied auto-fixes to 13 files
2. ✅ **Add daemon tests**: 21 API endpoint tests with full coverage
3. ✅ **Create CLI tool**: `audio-ninja-cli` crate with 10 tests
4. ✅ **Update repository metadata**: Updated GitHub URLs to mr-u0b0dy
5. ✅ **Tag v0.1.0 release**: Tagged baseline version

### Medium Priority (In Progress 🚧)
6. ✅ **Add API documentation**: OpenAPI/Swagger spec for REST API endpoints
7. ✅ **Create integration tests**: End-to-end daemon ↔ CLI tests
8. ✅ **Optimize build**: Added Cargo profiles, reduced binaries to ~2-6 MB
9. ✅ **Add benchmarks**: Track VBAP, loudness, Vec3 performance with `cargo bench`
10. ✅ **Developer tooling**: Makefile, setup script, VS Code configs
11. ✅ **Audio I/O Architecture**: Complete input/output abstraction with 3 source types, manager pattern, 7 REST API endpoints, 18 tests ✅

### Low Priority (Later)
11. ✅ **Fuzz testing**: Added `cargo-fuzz` for the speaker protocol, time sync and PTP parsers
12. ✅ **Cross-platform**: Test on macOS, add Windows support
13. ✅ **Release automation**: GitHub Actions workflow for binary builds and releases
14. ✅ **Design proper icons**: Icon design guide and generation script
15. **More codecs**: Opus and others (WAV and FLAC play today)
16. ✅ **Firmware update mechanism**: Complete OTA update system with rollback
17. **IAMF decoder**: Integrate libiamf/AOM reference implementation
18. **ARM/embedded**: Configure cross-compilation targets
19. **Demo applications**: Example projects using the daemon API

### The App
- Lives in `crates/gui/ui/` (React, TypeScript, Vite); `crates/gui/README.md` explains the code
- Design: `docs-site/src/design/ui-spec.md`. Colours only in `ui/src/styles/tokens.css`
- One build for the desktop app and the daemon's web page; no view is desktop-only
- `make ui` builds it, `make ui-check` lints and tests it (Node.js 22.12+)
- Still to do: accessibility checks and end-to-end tests (J10), Android (track K)

### Audio I/O & Streaming (Completed ✅)
- ✅ **Local Audio Output**: Trait-based abstraction ready for ALSA/PulseAudio/CoreAudio backends
- ✅ **Audio Input Capture**: Multi-source input with system audio, application routing, external devices
- ✅ **Input Source Management**: Support for System Audio, Application Audio (app-specific routing), External Devices
- ✅ **Input→Render→Output Pipeline**: Architecture complete with capture thread pool, source routing, per-frame latency
- ✅ **File Playback + Live Streaming**: Daemon support for loading files and simultaneous live input with modes
- ✅ **REST API Extensions**: 7 endpoints for I/O device enumeration, source selection, transport control
- ✅ **CLI/TUI Input/Output Controls**: Complete command set and screen layouts
- ✅ **Latency Management**: Architecture ready with <50ms target, jitter buffer, timestamp tracking
- ✅ **Spatial Audio Test Content**: Guide for IAMF/HOA test files
- 🚧 **Backend Implementation**: Ready for ALSA/PulseAudio/CoreAudio bindings (Phase 3)

**Architecture Details**:
- **crates/core/src/output.rs**: Device abstraction with ALSA/PulseAudio backends, playback stream management, format negotiation
- **crates/core/src/input.rs**: Input source enum (System/Application/External), capture callbacks, device enumeration, source routing
- **crates/daemon/src/engine.rs**: PlaybackDevice, InputSource, and stream state management; capture thread pool integration
- **crates/daemon/src/api.rs**: Endpoints for GET /api/v1/input/devices, POST /api/v1/input/select, GET /api/v1/output/devices, POST /api/v1/transport/load-file
- **crates/cli/src/main.rs**: Commands for `audio-ninja input list`, `audio-ninja input select`, `audio-ninja output list`, `audio-ninja transport mode`
- **crates/cli/src/tui/ui.rs**: Input/output device panels, source selection menu, playback progress bar, input level visualization

**Further Considerations**:
- **Mixing Strategy**: File playback pauses during live input capture (simplest) vs. automatic mixing at configurable levels vs. user-selectable mode toggle (implemented user-selectable)
- **App-Level Routing**: Initial MVP targets loopback (system audio) + external devices; per-app routing deferred to Phase 2 with PulseAudio module scripting
- **Latency Target**: Real-time streaming with <50ms capture→render→output latency; jitter buffer tuning required for variable network conditions
- **Dependencies**: Add alsa-sys or pulse-binding for audio I/O; evaluate cpal for cross-platform abstraction (Linux/macOS/Windows support)

## Phase 3: Backend Audio I/O Implementation (Production-Ready)

**Objective**: Implement real audio I/O backends with ALSA, PulseAudio, CoreAudio, and FFmpeg codec support.

**Current Status**: ✅ Architecture complete and tested | 🚧 Backend bindings needed

**Production-Ready Components**:
- ✅ Trait-based audio I/O abstraction (`crates/core/src/input.rs`, `output.rs`)
- ✅ Manager pattern for device enumeration and source routing
- ✅ 7 REST API endpoints for I/O control (fully functional)
- ✅ Daemon engine integration (ready for real backends)
- ✅ CLI and TUI support (ready for live devices)
- ✅ 18 unit tests + 276 total tests (all passing)
- ✅ Comprehensive documentation and error handling

**Remaining Work** (Phase 3 Scope):
1. **ALSA Bindings** (Linux audio I/O)
   - Add `alsa-sys` or `alsa` crate to `crates/core/Cargo.toml`
   - Implement `PlaybackStream` trait for ALSA PCM devices
   - Implement `CaptureStream` trait for ALSA input recording
   - Device enumeration via ALSA mixer and control interfaces
   - Format negotiation (sample rates, channels, bit depths)
   - Estimated effort: 20-30 hours

2. **PulseAudio Bindings** (System audio routing)
   - Add `pulse` or `pulseaudio-binding` crate
   - Implement PulseAudio sink/source abstractions
   - App-specific routing with module-loopback
   - Default device fallback mechanism
   - Estimated effort: 15-20 hours

3. **CoreAudio Bindings** (macOS audio I/O)
   - Add `core-audio-sys` or `coreaudio` crate
   - Implement HAL device abstractions
   - Input/output device enumeration
   - Support headphone and speaker detection
   - Estimated effort: 20-30 hours

4. **FFmpeg Codec Support**
   - Add `ffmpeg-next` or `ffmpeg4-rust` bindings
   - Codec support: Opus, AAC, FLAC, AC-3, E-AC-3, TrueHD
   - Streaming demux/decode with frame-accurate seeking
   - Format auto-detection and negotiation
   - Estimated effort: 25-35 hours

5. **Testing & Optimization**
   - Unit tests for each backend (ALSA, PulseAudio, CoreAudio)
   - Integration tests with real devices
   - Latency profiling and optimization
   - Cross-platform validation (Linux, macOS, Windows)
   - Performance targets: <50ms latency, 99% reliability
   - Estimated effort: 15-20 hours

**Total Phase 3 Effort**: 95-135 hours (3-4 months with 1-2 developers)

**Implementation Notes**:
- Start with Linux (ALSA + FFmpeg) as it has most documentation
- Use conditional compilation (`#[cfg(target_os)]`) for platform-specific code
- Maintain trait abstractions for future backend additions
- Each backend is independent; can be implemented in parallel
- Consider creating separate crate for each backend (e.g., `crates/alsa-backend/`)
- Add feature flags to `Cargo.toml` for optional backends

**References**:
- ALSA Documentation: https://www.alsa-project.org/wiki/Main_Page
- PulseAudio Docs: https://www.freedesktop.org/wiki/Software/PulseAudio/
- CoreAudio Docs: https://developer.apple.com/documentation/coreaudio
- FFmpeg Docs: https://ffmpeg.org/documentation.html
