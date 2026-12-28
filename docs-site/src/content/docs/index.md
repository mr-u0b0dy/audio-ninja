---
title: Audio Ninja
template: splash
hero:
  tagline: Wireless Immersive Audio Platform with IAMF Support
  actions:
    - text: Get started
      link: /audio-ninja/guide/
    - text: Spatial audio guide
      link: /audio-ninja/spatial/
      variant: secondary
    - text: GitHub
      link: https://github.com/mr-u0b0dy/audio-ninja
      variant: secondary
---

<div class="home-columns">

**IAMF**<br />
Beds, objects and ambisonics rendered for your speakers with the AOM reference decoder (libiamf)

**3D Spatial Audio**<br />
VBAP, HOA (Ambisonics), and HRTF binaural rendering for immersive audio experiences

**Network Transport**<br />
Native RTP speakers, Snapcast, Sendspin and AES67 outputs kept in time by one clock, with mDNS discovery

**Room Calibration**<br />
Automatic measurement, impulse response analysis, and EQ filter generation

**Flexible Layouts**<br />
Support for arbitrary speaker layouts from 2.0 stereo through 9.1.6+ configurations

**REST API**<br />
Complete REST API on port 8080 for daemon control and monitoring

</div>

<div class="home-columns">

<div>

## Key Capabilities

- **Daemon-first architecture** with thin client design
- **250+ tests** with comprehensive test coverage
- **Performance benchmarks** for VBAP, HOA, and HRTF
- **Cross-platform CI** with automated releases
- **DSP Pipeline** with loudness (ITU-R BS.1770) and dynamic range control

</div>

<div>

## Production Ready

- Optimized binaries (2-6 MB)
- Automated deployment with systemd
- Real-time audio sync across speakers
- Zero-downtime firmware updates
- Comprehensive error handling and logging
- Full API documentation with examples

</div>

<div>

## Active Development

- Regular security and performance updates
- Community-driven feature requests
- Open source (Apache 2.0 licensed)
- Extensive documentation and examples
- Responsive issue tracking and support
- Roadmap transparency and planning

</div>

</div>

## Quick Links

**[Documentation](guide/index.md)** • **[Installation](guide/installation.md)** •
**[API Reference](api/index.md)** • **[GitHub](https://github.com/mr-u0b0dy/audio-ninja)**

## Latest Features

### Version 0.1.0 Release

- ✅ VBAP 3D spatial rendering
- ✅ HOA (Higher-Order Ambisonics) decoder
- ✅ HRTF binaural processing
- ✅ REST API daemon service
- ✅ CLI tool for command-line control
- ✅ One app for the desktop and the browser
- ✅ Room calibration system
- ✅ Network transport with sync

## Documentation Structure

- **[Getting Started](guide/index.md)** - Installation, quick start, and configuration
- **[Spatial Audio](spatial/index.md)** - VBAP, HOA, and HRTF rendering guides
- **[Audio Processing](processing/index.md)** - Loudness, DRC, calibration, codecs
- **[Deployment](api/index.md)** - Daemon, CLI, API, firmware updates, releases

## Try It Out

```bash
# Clone the repository
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja

# Build in release mode
cargo build --workspace --release

# Start the daemon
cargo run -p audio-ninja-daemon --release

# Query status via CLI
cargo run -p audio-ninja-cli --release -- status
```

See [Installation Guide](guide/installation.md) for detailed setup instructions.
