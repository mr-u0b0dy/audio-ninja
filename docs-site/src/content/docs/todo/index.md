---
title: Project Roadmap
---

**Last updated**: December 24, 2026

The detailed roadmap, with a task card for every item, lives in the repository at
[`.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`](https://github.com/mr-u0b0dy/audio-ninja/blob/main/.claude/PRPs/prds/v0.2-platform-roadmap.prd.md).
This page summarises it.

## Done (engine milestone)

The real-time engine and its speaker outputs are complete
([previous plan](https://github.com/mr-u0b0dy/audio-ninja/blob/main/.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md)):

- Decode (WAV/FLAC) and live device input → render (VBAP, HOA, binaural) → outputs, on one clock
- Outputs: local devices (cpal), Snapcast clients, the native `audio-ninja-speaker` (RTP),
  Sendspin players and AES67 receivers
- Per-speaker trim, delay and EQ; measured room calibration with CamillaDSP/BruteFIR export
- DRC, BS.1770 loudness, limiter; real meters
- Persistent configuration; the app, the CLI and the TUI

Tested in simulation and with loopback devices. Measurements on real speakers are still to do.

## Next (v0.2 platform)

All tracks run in parallel.

| Track | What | Status |
|-------|------|--------|
| A. Foundations | Windows CI, removal of placeholder code, a licence and proprietary-code audit (with checks in CI), API token auth (localhost by default), WebSocket live events, HTTP audio stream server | Planned |
| B. IAMF | Real IAMF decoding via AOM libiamf, rendered to your layout, with conformance tests | Done, not yet heard on real speakers |
| C. Speaker reach | DLNA/UPnP, Google Cast and Bluetooth as labelled **stereo zones** (Bluetooth can also be one speaker, opt-in); LE Audio outputs and an experimental Auracast broadcaster; a ready-to-flash Raspberry Pi image and ESP32 firmware for the Audio Ninja speaker; Opus for RTP/Snapcast; AES67 mDNS discovery; Sendspin pairing | Planned |
| D. Inputs | System-audio capture; MP3/AAC/Vorbis/Opus files; internet radio and a play queue; receivers: UPnP renderer, AirPlay 1, Spotify Connect (experimental), Snapcast/Sendspin source | Planned |
| L. Speaker layouts | Every standard layout (ITU-R BS.2051 up to 22.2, IAMF layouts, 7.2.4/9.2.6, 9.1 to 13.1 with heights, small rooms), fully custom named layouts you can save and share, bass management for up to 4 subs, any content played correctly on any layout, speakers placed automatically (by sound, plus UWB where devices have it), and a sweet spot that follows where you sit | Planned |
| J. The app | One app with a room-plan look, light and dark themes, the same on desktop and in the browser ([UI spec](../design/ui-spec.md)). Accessibility checks and end-to-end tests are next; Android is track K | Mostly done |
| K. Android app | Control the daemon from your phone, and use the phone as a speaker: personal headphones in sync with the TV, an extra room speaker, or a stereo zone; turn a spare phone into a permanent speaker. Play Store and F-Droid | Planned |
| N. Noise | Stay audible over room noise (fan, dishwasher) without touching the volume; clean background noise from mic and line-in sources; calibration that copes with noisy rooms; experimental anti-noise for low hums at your seat | Planned |
| E. Integration | [Home Assistant](../guide/home-assistant.md) via MQTT | Done |
| F. Packaging | .deb/.rpm + systemd, AUR, Flatpak, Homebrew, .dmg, MSI, winget | Planned |
| G. Validation | Sync, interop and calibration measured on real hardware; a timed first-install walkthrough | Planned |
| H. Docs | README and roadmap rewrite; full docs and API reference audit; a docs site rebuilt on new tech (Astro + Starlight) with the app's look, an honest homepage, sections by task, every page rewritten in one plain voice, and link checks | Rebuilt site done; the rest planned |
| Could | Measured HRTFs (SOFA) | Planned |
| Could | Track names and covers in the app, the TUI and the API | Built; tested in simulation and loopback only |

## Not planned

- Surround over Cast, DLNA, Sonos, AirPlay or Bluetooth: these carry stereo only and are shown as stereo zones
- Different audio in different rooms at the same time (multi-zone)
- AirPlay 2, Dolby Atmos decoding, Dante ([why](../legal.md))

## Contributing

Pick a task card from the roadmap file, follow its Agent Rules (one PR per task, docs in the
same PR), and see [CONTRIBUTING.md](https://github.com/mr-u0b0dy/audio-ninja/blob/main/CONTRIBUTING.md).
