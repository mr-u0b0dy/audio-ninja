---
title: Roadmap
---

What Audio Ninja can do, what is being built, and what is planned, without dates.

:::caution[Done means built, not proven on real equipment]
Almost everything marked **Done** has been tested only with simulated or virtual sound. Tests with real
speakers, phones and other devices are [on the list](#tests-on-real-equipment) themselves.
:::

The engine came first, and is done: sound placed on your layout, sent in time to
outputs of the computer, [network speakers](../speakers/network-speakers.md),
[Snapcast](../speakers/snapcast.md), [Sendspin](../speakers/sendspin.md) and [AES67](../speakers/aes67.md), and
[corrected for the room](../room/calibration.md). This page is about what was planned after it.

**Partly done** means that some of a row's items are done. The codes on the right lead to the details: look
them up in [the plan](../../../../../.claude/PRPs/prds/v0.2-platform-roadmap.prd.md), which has a card for
every item.

## What it plays

| What | Status | Items |
|---|---|---|
| [IAMF](../processing/iamf.md), the open format for 3D audio, fitted to your speakers | Done | B1, B2, B3, B4 |
| [MP3, AAC, ALAC, Vorbis and Opus files](../listen/formats.md), [internet radio and a queue](../listen/streams-and-queue.md) | Done | D2 |
| [Your music folders](../listen/music-library.md), and files sent from a browser | Done | D7 |
| [Search, artists and albums](../listen/search.md) | Done | D9 |
| [Shuffle and repeat](../listen/queue.md#shuffle-and-repeat), and [playlists](../listen/playlists.md) | Done | D8 |
| [What the computer itself plays](../listen/computer-sound.md) | Done | D1 |
| Titles, artists and covers | Done | I2 |
| [Sound sent from DLNA apps](../listen/receivers.md) | Done | D3 |
| [Sound sent over AirPlay 1](../listen/receivers.md#which-airplay-senders-work), unencrypted senders only | Done | D4 |
| [Music Assistant (Sendspin) and Snapcast servers](../listen/music-servers.md) | Done | D6 |
| [Spotify](../listen/spotify-connect.md), a guide that uses Spotify's own player. Never tried with Spotify itself | Done | D5 |

## Speakers

| What | Status | Items |
|---|---|---|
| [DLNA and Sonos speakers](../speakers/dlna.md), in stereo | Done | C1 |
| [Google Cast speakers](../speakers/google-cast.md), in stereo | Done | C2 |
| [Bluetooth speakers](../speakers/bluetooth.md), in stereo or as one speaker of the room | Done | C3 |
| [A stream for any other network player](../speakers/http-stream.md), in stereo | Done | A5 |
| Smaller streams for [Audio Ninja](../speakers/network-speakers.md) and [Snapcast](../speakers/snapcast.md) speakers on Wi-Fi | Done | C4 |
| [Headphone and stereo mixes](../speakers/network-speakers.md#headphones-and-stereo-mixes) for speakers on the network | Done | C11 |
| Pairing with [Sendspin players](../speakers/sendspin.md) and [servers](../listen/music-servers.md#pair-and-keep-others-out) | Done | C6 |
| [AES67 streams](../speakers/aes67.md#set-up-the-receiver) that show up in other makers' tools | Done | C5 |
| [Bluetooth LE Audio headphones and speakers](../speakers/le-audio.md) | Done | C7 |
| [Auracast](../speakers/auracast.md), to play to many earbuds and speakers at once (experimental) | Done | C8 |
| Ready-made [memory cards for a Raspberry Pi](../speakers/raspberry-pi.md), as a speaker or with the daemon | Done | C9 |
| Speaker firmware for [ESP32 boards](../speakers/esp32.md) | Done | C10 |
| [Battery levels](../speakers/battery.md) of wireless speakers | Done | C12 |

## Your room

| What | Status | Items |
|---|---|---|
| [Preset layouts](../room/preset-layouts.mdx), and [your own, saved and shared](../room/saved-layouts.md) | Done | L1, L2, L5 |
| [Any recording on any layout](../room/any-mix.md) | Done | L3 |
| [Bass management](../room/bass-management.md) for up to four subwoofers | Done | L4 |
| [Calibration that copes with noisy rooms](../room/calibration.md#noisy-rooms) | Done | N3 |
| [Calibration that also finds where the speakers stand](../room/measured-positions.md) | Done | L6 |
| [Finds their heights too, and needs no tape measure](../room/auto-place.md) | Planned | L8 |
| [Your phone as the calibration microphone](../room/phone-microphone.md) | Done | L7 |
| [Tap where you sit, and the sound centres there](../room/follow-the-listener.md) | Done | L9 |
| [Sound that follows you by itself](../room/follow-the-listener.md#what-it-cant-do), with a phone that has ultra-wideband | Planned | L10 |
| [Bass, treble and an equalizer](../sound/tone.md) | Done | D10 |
| [Songs without a gap](../listen/queue.md#from-one-song-into-the-next) | Done | D11 |
| [Louder when the room gets noisy](../sound/room-noise.md), and quieter again after | Done | N1 |
| [Less background noise](../sound/clean-live-input.md) from a microphone or line in | Done | N2 |
| [Less of a steady low hum](../sound/anti-noise.md) at your seat (experimental) | Done | N4 |
| [3D sound on headphones from measured ears](../sound/headphones.md#use-other-ears) | Done | I1 |

## The app and other controls

| What | Status | Items |
|---|---|---|
| [One app](../get-started/the-app.md) for the desktop and the browser | Done | J1, J2, J3, J4, J5, J6, J7, J8, J9 |
| Automatic tests of the app, accessibility included | Done | J10 |
| [Protected access from other devices](../reference/configuration.md#remote-access-and-the-api-token) | Done | A3 |
| [Live events](../api/events.md) for apps and scripts | Done | A4 |
| [Home Assistant](../home-assistant.md) | Done | E1 |
| [An Android app](../android/index.md) with the same screens | Done | K1 |
| The Android app [finds the daemon and scans its code](../android/index.md#connect-it) | Done | K2 |
| Media controls for the Android app: notification, lock screen and volume keys | Done | K3 |
| [An Android phone or tablet as a speaker](../speakers/phone-as-speaker.md) or personal headphones | Done | K4 |
| [A spare phone or tablet that stays a speaker](../speakers/spare-phone.md) | Done | K5 |
| The Android app on Google Play and F-Droid | Planned | K6 |

## Packages to install

Packages for Linux and installers for Windows and macOS are on the releases page
([Install](../get-started/install.md)). What is planned lets your system's own tools find and update them.

| What | Status | Items |
|---|---|---|
| Linux: packages for Debian, Ubuntu, Fedora and Arch, the AUR and Flatpak | Partly done | F1, F2 |
| macOS: Homebrew, beside the installer | Planned | F3 |
| Windows: winget, beside the installer | Planned | F4 |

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
| Documentation site in the app's look, sorted by what you want to do | Done | H4, H5 |
| Every page of the documentation checked and rewritten | Done | H6 |
| The machine-readable description of the API checked, and a last look at all pages before a release | Done | H2 |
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
