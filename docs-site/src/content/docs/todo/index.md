---
title: Roadmap
---

What Audio Ninja can do, what is being built, and what is planned, without dates.

:::caution[Done means built, not proven on real equipment]
Almost everything marked **Done** has been tested only with simulated or virtual sound. Tests with real
speakers, phones and other devices are [on the list](#tests-on-real-equipment) themselves.
:::

The engine came first, and is done: sound placed on your layout, sent in time to
outputs of the computer, [network speakers](../guide/network-speakers.md),
[Snapcast](../guide/snapcast.md), [Sendspin](../guide/sendspin.md) and [AES67](../guide/aes67.md), and
[corrected for the room](../processing/calibration.md). This page is about what was planned after it.

**Partly done** means that some of a row's items are done. The codes on the right lead to the details: look
them up in [the plan](../../../../../.claude/PRPs/prds/v0.2-platform-roadmap.prd.md), which has a card for
every item.

## What it plays

| What | Status | Items |
|---|---|---|
| [IAMF](../processing/iamf.md), the open format for 3D audio, fitted to your speakers | Done | B1, B2, B3, B4 |
| [MP3, AAC, ALAC, Vorbis and Opus files](../processing/codecs.md), [internet radio and a queue](../guide/streams-and-queue.md) | Done | D2 |
| [Your music folders](../guide/music-library.md), and files sent from a browser | Done | D7 |
| [What the computer itself plays](../guide/live-input.md#what-the-computer-plays) | Done | D1 |
| Titles, artists and covers | Done | I2 |
| [Sound sent from DLNA apps](../guide/receivers.md) | Done | D3 |
| [Sound sent over AirPlay 1](../guide/receivers.md#which-airplay-senders-work), unencrypted senders only | Done | D4 |
| [Music Assistant (Sendspin) and Snapcast servers](../guide/music-servers.md) | Done | D6 |
| Spotify Connect, as an experiment that needs Spotify Premium | Planned | D5 |

## Speakers

| What | Status | Items |
|---|---|---|
| [DLNA and Sonos speakers](../guide/dlna.md), in stereo | Done | C1 |
| [Google Cast speakers](../guide/google-cast.md), in stereo | Done | C2 |
| [Bluetooth speakers](../guide/bluetooth.md), in stereo or as one speaker of the room | Done | C3 |
| [A stream for any other network player](../guide/http-stream.md), in stereo | Done | A5 |
| Smaller streams for [Audio Ninja](../guide/network-speakers.md) and [Snapcast](../guide/snapcast.md) speakers on Wi-Fi | Done | C4 |
| [Headphone and stereo mixes](../guide/network-speakers.md#headphones-and-stereo-mixes) for speakers on the network | Done | C11 |
| Pairing with [Sendspin players](../guide/sendspin.md) and [servers](../guide/music-servers.md#pair-and-keep-others-out) | Done | C6 |
| AES67 streams that show up in other makers' tools | Planned | C5 |
| Bluetooth LE Audio headphones and speakers | Planned | C7 |
| Auracast, to play to many earbuds and speakers at once (experimental) | Planned | C8 |
| Ready-made speaker software for a Raspberry Pi and for ESP32 boards | Planned | C9, C10 |
| Battery levels of wireless speakers | Planned | C12 |

## Your room

| What | Status | Items |
|---|---|---|
| [Preset layouts](../guide/preset-layouts.md), and [your own, saved and shared](../guide/saved-layouts.md) | Done | L1, L2, L5 |
| [Any recording on any layout](../spatial/position.md) | Done | L3 |
| [Bass management](../processing/bass_management.md) for up to four subwoofers | Done | L4 |
| [Calibration that copes with noisy rooms](../processing/calibration.md#noisy-rooms) | Done | N3 |
| Calibration that also finds where the speakers stand | Planned | L6, L8 |
| Your phone as the calibration microphone | Planned | L7 |
| Sound that follows where you sit | Planned | L9 |
| Louder when the room gets noisy, and quieter again after | Planned | N1 |
| Less background noise from a microphone or line in | Planned | N2 |
| Less of a steady low hum at your seat (experimental) | Planned | N4 |
| 3D sound on headphones from measured heads | Planned | I1 |

## The app and other controls

| What | Status | Items |
|---|---|---|
| [One app](../guide/gui-quick-reference.md) for the desktop and the browser | Done | J1, J2, J3, J4, J5, J6, J7, J8, J9 |
| Automatic tests of the app, accessibility included | Done | J10 |
| [Protected access from other devices](../guide/configuration.md#remote-access-and-the-api-token) | Done | A3 |
| [Live events](../api/events.md) for apps and scripts | Done | A4 |
| [Home Assistant](../guide/home-assistant.md) | Done | E1 |
| An Android app that finds the daemon and has media controls | Planned | K1, K2, K3 |
| An Android phone or tablet as a speaker or personal headphones | Planned | K4, K5 |
| The Android app on Google Play and F-Droid | Planned | K6 |

## Packages to install

Until these are done, you [build Audio Ninja from source](../guide/quick-start.md).

| What | Status | Items |
|---|---|---|
| Linux: `.deb` and `.rpm`, the AUR and Flatpak | Planned | F1, F2 |
| macOS: Homebrew and a disk image | Planned | F3 |
| Windows: an installer and winget | Planned | F4 |

## Tests on real equipment

These need people with the equipment. If you have some, please
[say what worked and what didn't](https://github.com/mr-u0b0dy/audio-ninja/issues).

| What | Status | Items |
|---|---|---|
| How closely real speakers keep in time | Planned | G1 |
| Real devices of every kind it works with | Planned | G2 |
| Calibration with a real microphone | Planned | G3 |
| How long a new user needs from installing to the first sound | Planned | G4 |

## The project itself

| What | Status | Items |
|---|---|---|
| Every change tested on Linux, macOS and Windows | Done | A1 |
| Unfinished old code removed | Done | A2 |
| Licences of everything inside checked, and a [Legal page](../legal.md) | Done | A6 |
| README and this page rewritten | Done | H1 |
| Documentation site in the app's look, sorted by what you want to do | Partly done | H4, H5 |
| Every page of the documentation checked and rewritten | Planned | H2, H6 |
| Documentation written along with each new feature | Ongoing | H3 |
| One look for the logo, the site and the stores | Planned | M1 |

## Not planned

- Surround sound over Google Cast, DLNA, Sonos, AirPlay or Bluetooth. They carry stereo, so they get a stereo mix
- Different things in different rooms at the same time
- AirPlay 2, Dolby Atmos and Dante ([why](../legal.md))

## Help build it

Pick an item, read its card and the Agent Rules in
[the plan](../../../../../.claude/PRPs/prds/v0.2-platform-roadmap.prd.md), and see
[CONTRIBUTING.md](../../../../../CONTRIBUTING.md).
