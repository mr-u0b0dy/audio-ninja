# Audio Ninja 🥷

![Audio Ninja Banner](assets/github/banner.png)

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.88%2B-orange.svg)](https://www.rust-lang.org/)
[![CI](https://github.com/mr-u0b0dy/audio-ninja/workflows/CI/badge.svg)](https://github.com/mr-u0b0dy/audio-ninja/actions)
[![codecov](https://codecov.io/gh/mr-u0b0dy/audio-ninja/branch/main/graph/badge.svg)](https://codecov.io/gh/mr-u0b0dy/audio-ninja)

Audio Ninja is a wireless immersive audio platform that plays IAMF, the open format for 3D audio, on the speakers you have, with a daemon-first engine, thin clients, and a full calibration + DSP pipeline.

## Highlights
- Daemon exposes a REST API on port 8080; the app (on the desktop and in the browser) and the CLI are thin clients
- Real-time playback engine: WAV/FLAC files or a live input (line-in, or what the
  computer itself plays), played to
  local audio devices (cpal) and network speakers at the same time, kept in sync by one
  clock with per-output drift following
- Network speakers: the bundled `audio-ninja-speaker` receiver (RTP), Snapcast clients,
  Sendspin players (partial: player role, PCM/FLAC) and AES67 receivers (software PTP,
  SAP announcement)
- Plays what others send: DLNA apps, AirPlay 1 senders, Sendspin servers such as Music
  Assistant, and Snapcast servers (tested in simulation)
- [IAMF](docs-site/src/content/docs/processing/iamf.md) files with Opus, FLAC or LPCM audio, rendered for your layout by AOM's
  reference decoder. The 298 official test streams that can be compared on speakers all match.
  AAC audio in IAMF is not supported
- Shows up in Home Assistant through an MQTT broker, off until you set one
- 3D spatial rendering: VBAP, HOA, and a modelled binaural downmix
- Measured room calibration: per-speaker sweeps give trims, delays and EQ
- Processing: DRC, BS.1770 loudness normalisation, limiter and volume
- Built-in discovery (mDNS) and flexible speaker layouts (2.0 to 9.1.6+)
- CI-backed workspace with fuzz-style parser tests, benches, and 500+ tests

## Architecture
```mermaid
flowchart LR
  Clients[App / CLI / HTTP] --> Daemon[audio-ninja-daemon<br/>REST 8080]
  Daemon --> Core[audio-ninja core<br/>decode, render, DSP]
  Core --> Transport[UDP/RTP transport<br/>clock sync]
  Transport --> Speakers[Speakers /<br/>Headphones]
```

## Quick Start
- Prerequisites: Rust 1.88+, CMake 3.16+ and a C compiler (for the bundled IAMF decoder), Node.js 22.12+ for the app, and on Linux `webkit2gtk-4.1`, `gtk3` and `openssl` for the desktop app

```bash
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja
./scripts/dev-setup.sh    # installs deps, builds workspace
make run-daemon           # then open http://localhost:8080 for the app
cargo run -p audio-ninja-cli --release -- status
```

## Workspace Commands
- make dev - fmt + clippy + tests
- make run-daemon - build the app and launch the daemon, which serves it on port 8080
- make run-gui - launch the desktop app

## Documentation

### Quick Links
- 📖 **[Full Documentation Site](docs-site/)** - Guides and API reference, also at <https://mr-u0b0dy.github.io/audio-ninja/>
- 🚀 **[Quick Start Guide](docs-site/src/content/docs/get-started/quick-start.md)** - Get up and running in 5 minutes
- 🎯 **[Installation Guide](docs-site/src/content/docs/get-started/install.md)** - Platform-specific setup
- 🔌 **[REST API Reference](docs-site/src/content/docs/api/reference.md)** - Complete API documentation
- 🖥️ **[The App](docs-site/src/content/docs/get-started/the-app.md)** - How to open and use it
- 🎨 **[UI Spec](docs-site/src/content/docs/design/ui-spec.md)** - Design of the app

### Component Documentation
- **Daemon**: [crates/daemon/README.md](crates/daemon/README.md) - REST API service
- **CLI**: [crates/cli/README.md](crates/cli/README.md) - Command-line interface
- **Core**: [crates/core/](crates/core/) - Audio processing library

## Status
- Completed: IAMF playback, VBAP/HOA, real-time engine with device and network-speaker
  outputs, live input, calibration + DSP, the app and the CLI
- Tested against loopback and simulated devices only so far: real-hardware validation of
  network speakers, AES67, Sendspin, live capture and calibration is still to do

## Roadmap
- Summary: [docs-site/src/content/docs/todo/index.md](docs-site/src/content/docs/todo/index.md)
- Detailed task cards (v0.2: IAMF, stereo zones for Cast/DLNA/Bluetooth, receivers,
  packaging, API auth, Home Assistant): [.claude/PRPs/prds/v0.2-platform-roadmap.prd.md](.claude/PRPs/prds/v0.2-platform-roadmap.prd.md)

## License

Apache License 2.0. See LICENSE for details. Third-party code and the
app's font are listed in [NOTICE](NOTICE), images in [assets/README.md](assets/README.md). Protocols,
formats and trademarks: [Legal](docs-site/src/content/docs/legal.md).
