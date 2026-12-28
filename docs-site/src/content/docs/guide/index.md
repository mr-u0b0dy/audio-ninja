---
title: Getting Started Guide
---

Welcome to Audio Ninja! This guide will help you get up and running with the wireless immersive audio platform.

## What is Audio Ninja?

Audio Ninja is an open-source wireless immersive audio platform with:

- **IAMF**: Beds, objects and ambisonics rendered for your speakers ([checked against the official test
  files](../processing/iamf.md#checked-against-the-official-test-files); no AAC-LC)
- **3D Spatial Audio**: Multiple rendering algorithms (VBAP, HOA, HRTF)
- **Network Transport**: Wireless speaker delivery with sync and error correction
- **Room Calibration**: Automatic acoustic measurement and optimization
- **REST API**: Complete control interface for clients
- **Production Ready**: 250+ tests, benchmarks, and cross-platform CI

## Key Concepts

### Architecture

Audio Ninja uses a modular **daemon-first** architecture:

```text
App, CLI → REST API (port 8080) → Audio Ninja Daemon → Core Engine → Speakers
```

The core engine handles:

- WAV and FLAC decoding
- Spatial audio calculations (VBAP, HOA, HRTF)
- Network speakers (RTP, Snapcast, Sendspin, AES67)
- Room calibration and DSP
- Speaker synchronization

### Spatial Rendering

Choose the best algorithm for your use case:

| Algorithm | Use Case | Strength |
|-----------|----------|----------|
| **VBAP** | Discrete point sources | Sharp localization |
| **HOA** | Ambient soundfields | Smooth, diffuse sounds |
| **Binaural** | Headphones | Each channel from its virtual speaker (spherical-head model) |

### Speaker Layouts

Audio Ninja supports flexible speaker layouts:

- **Stereo**: 2.0 (Left, Right)
- **Surround**: 5.1, 7.1, 7.1.4
- **Immersive**: 9.1.6+
- **Custom**: Any arbitrary layout

## Next Steps

1. **[Installation](installation.md)** - Set up Audio Ninja on your system
2. **[Quick Start](quick-start.md)** - Get the daemon running in 5 minutes
3. **[Configuration](configuration.md)** - Customize for your environment
4. **[Spatial Audio](../spatial/index.md)** - Deep dive into rendering algorithms
