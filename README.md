# Audio Ninja

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/banner-dark.svg">
  <img src="assets/github/banner-light.svg" alt="Audio Ninja: a ninja in the middle of a ring of seven speakers" width="100%">
</picture>

[![CI](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mr-u0b0dy/audio-ninja/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.97%2B-orange.svg)](https://www.rust-lang.org/)

Audio Ninja plays music, radio and 3D sound on the speakers you have. You tell it where each speaker
stands, and it fits every recording to your room, from a single speaker to 22.2. The speakers can be wired
to the computer or be other devices on your network, and it keeps them in time with each other. It runs on
your own computer, without an account.

> [!IMPORTANT]
> **Almost everything here has been tested only with simulated or virtual sound.** Nobody has recorded a
> test yet with real speakers, a phone, a Raspberry Pi, an ESP32 board, a Google Cast, DLNA, Sonos, Bluetooth or
> AirPlay device, AES67 equipment, or the Music Assistant app. Every version to
> [download](https://github.com/mr-u0b0dy/audio-ninja/releases) so far is a test version. If you try it on real equipment, please
> [say what worked and what didn't](https://github.com/mr-u0b0dy/audio-ninja/issues).
>
> This page describes the newest code. The [changelog](CHANGELOG.md) says what each version has.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/github/app-dark.png">
  <img src="assets/github/app-light.png" alt="The app while a surround recording plays: its cover and title, the volume, and a plan of the living room, where each of the eight speakers glows as loud as it plays" width="100%">
</picture>

## What it does today

### Plays your music

- Music files: WAV, FLAC, MP3, AAC, ALAC, Ogg Vorbis and Opus
- [IAMF](https://mr-u0b0dy.github.io/audio-ninja/processing/iamf/), the open format for 3D audio, with
  the reference decoder of the Alliance for Open Media. All 298 of its test streams that can be compared
  on speakers match
- [Internet radio](https://mr-u0b0dy.github.io/audio-ninja/listen/streams-and-queue/), and
  [a queue](https://mr-u0b0dy.github.io/audio-ninja/listen/queue/) without pauses between songs, with shuffle and repeat, which you can save as
  [playlists](https://mr-u0b0dy.github.io/audio-ninja/listen/playlists/)
- [Your music folders](https://mr-u0b0dy.github.io/audio-ninja/listen/music-library/), which you can
  [search or browse by artist and album](https://mr-u0b0dy.github.io/audio-ninja/listen/search/), and files sent from
  a browser
- [A line in, a microphone, or whatever the computer plays](https://mr-u0b0dy.github.io/audio-ninja/listen/live-input/).
  The computer's own sound has only run on Linux so far
- [What apps send it over DLNA, or programs over AirPlay 1](https://mr-u0b0dy.github.io/audio-ninja/listen/receivers/).
  AirPlay works only without encryption, so iPhones, iPads and Macs may not work
- [What a Snapcast or Sendspin server plays](https://mr-u0b0dy.github.io/audio-ninja/listen/music-servers/)

### Fits it to your room

- [27 speaker layouts](https://mr-u0b0dy.github.io/audio-ninja/room/preset-layouts/) to start from, and
  [your own](https://mr-u0b0dy.github.io/audio-ninja/room/saved-layouts/) with each speaker where it stands
- [Any recording on any layout](https://mr-u0b0dy.github.io/audio-ninja/room/any-mix/), placed by position
- [Calibration with a microphone](https://mr-u0b0dy.github.io/audio-ninja/room/calibration/), or with
  [an Android phone](https://mr-u0b0dy.github.io/audio-ninja/room/phone-microphone/): the delay, level and bass
  correction of each speaker, and [where it stands](https://mr-u0b0dy.github.io/audio-ninja/room/measured-positions/)
- [The sound centred on the seat that you tap](https://mr-u0b0dy.github.io/audio-ninja/room/follow-the-listener/)
- [Bass management](https://mr-u0b0dy.github.io/audio-ninja/room/bass-management/) for up to four subwoofers
- [Bass, treble and an equalizer](https://mr-u0b0dy.github.io/audio-ninja/sound/tone/) for your taste, apart from the room
  correction
- Even [loudness](https://mr-u0b0dy.github.io/audio-ninja/sound/loudness/),
  [compression](https://mr-u0b0dy.github.io/audio-ninja/sound/drc/) for quiet listening, and a limiter
- [3D sound on headphones](https://mr-u0b0dy.github.io/audio-ninja/sound/headphones/), from measured ears: a dummy head's, or your own
- [Louder while the room is noisy](https://mr-u0b0dy.github.io/audio-ninja/sound/room-noise/), and
  [less noise](https://mr-u0b0dy.github.io/audio-ninja/sound/clean-live-input/) from a microphone or line in
- [Less of a steady low hum at your seat](https://mr-u0b0dy.github.io/audio-ninja/sound/anti-noise/), such as a
  fridge's. This is an experiment: it isn't in the downloads, so you build it in yourself

### Uses many kinds of speakers at once

| Speakers | What each one plays | Tested with |
| --- | --- | --- |
| [Outputs of the computer](https://mr-u0b0dy.github.io/audio-ninja/speakers/wired/): analogue, USB, HDMI | One speaker of your layout per channel | Simulated and virtual outputs |
| [Another computer](https://mr-u0b0dy.github.io/audio-ninja/speakers/network-speakers/) running `audio-ninja-speaker` | One speaker, a stereo mix, or a mix for headphones | The program itself, on one computer |
| [A Raspberry Pi](https://mr-u0b0dy.github.io/audio-ninja/speakers/raspberry-pi/) with the ready-made image | One speaker, a stereo mix, or a mix for headphones | An emulated Raspberry Pi |
| [An Android phone](https://mr-u0b0dy.github.io/audio-ninja/speakers/phone-as-speaker/) with the app, or [a spare one](https://mr-u0b0dy.github.io/audio-ninja/speakers/spare-phone/) for good | One speaker, a stereo mix, or a mix for headphones | Emulated phones |
| [An ESP32 board](https://mr-u0b0dy.github.io/audio-ninja/speakers/esp32/) with an amplifier or a DAC (experimental) | One speaker, or a stereo mix | Emulated boards |
| [Snapcast clients](https://mr-u0b0dy.github.io/audio-ninja/speakers/snapcast/) | One speaker | The standard client, on one computer |
| [Sendspin players](https://mr-u0b0dy.github.io/audio-ninja/speakers/sendspin/) | One speaker | The library Music Assistant uses, on one computer |
| [AES67 receivers](https://mr-u0b0dy.github.io/audio-ninja/speakers/aes67/) | Up to 8 speakers in one stream | Receivers written for the tests |
| [Bluetooth speakers](https://mr-u0b0dy.github.io/audio-ninja/speakers/bluetooth/) | A stereo mix of the whole room, or one speaker. Also over [LE Audio](https://mr-u0b0dy.github.io/audio-ninja/speakers/le-audio/) on Linux and Windows 11 | Simulated outputs |
| [Google Cast](https://mr-u0b0dy.github.io/audio-ninja/speakers/google-cast/), [DLNA and Sonos](https://mr-u0b0dy.github.io/audio-ninja/speakers/dlna/) | A stereo mix of the whole room | Simulated devices |
| [Auracast](https://mr-u0b0dy.github.io/audio-ninja/speakers/auracast/) speakers and earbuds, any number at once (experimental). From Linux only, and not in the downloads: you build it in yourself | A stereo mix of the whole room | An emulated Bluetooth adapter |

### You control it

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/phone-playing-dark.png">
    <img src="assets/github/phone-playing-light.png" alt="The app on a phone: the living room on top, and the track with its controls below" width="38%">
  </picture>
  &nbsp;
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/github/phone-room-dark.png">
    <img src="assets/github/phone-room-light.png" alt="The layout editor on a phone: a speaker is picked on the plan of the room, with its name and position below" width="38%">
  </picture>
</p>

- **[The app](https://mr-u0b0dy.github.io/audio-ninja/get-started/the-app/)**: in a browser, on a phone too, or in a
  window of its own
- **[The Android app](https://mr-u0b0dy.github.io/audio-ninja/android/)**: the same screens. It connects by QR code, and
  you can pause and skip from the lock screen. You install it by hand, and it has run only on emulated phones so far
- **[Home Assistant](https://mr-u0b0dy.github.io/audio-ninja/home-assistant/)**, the
  **[command line](https://mr-u0b0dy.github.io/audio-ninja/reference/command-line/)**, or your own programs through the
  **[HTTP API](https://mr-u0b0dy.github.io/audio-ninja/api/reference/)**

### What it doesn't do

- Decode Dolby Atmos, DTS or other formats that need a licence
  ([why](https://mr-u0b0dy.github.io/audio-ninja/legal/)). HE-AAC (AAC+), which some radio stations use,
  and AAC inside IAMF don't play either
- Send surround to Google Cast, DLNA, Sonos or Bluetooth speakers: they take stereo
- Play different things in different rooms at the same time
- AirPlay 2, in either direction

## Try it

[Download it](https://github.com/mr-u0b0dy/audio-ninja/releases) for Linux, macOS or Windows: the page says which file is
for your system. The [quick start](https://mr-u0b0dy.github.io/audio-ninja/get-started/quick-start/) goes on from there.

### Build it yourself

Audio Ninja is made for Linux, macOS and Windows. Its tests pass on all three, but outside the tests it has only
run on Linux.

You need [Rust](https://rustup.rs) 1.97 or newer, [Node.js](https://nodejs.org) 22.12 or newer, CMake 3.16 or
newer and a C and C++ compiler. On Debian or Ubuntu, this installs what's needed besides Rust and Node.js:

```bash
sudo apt install git build-essential cmake pkg-config libasound2-dev
```

Then build it and start it:

```bash
git clone https://github.com/mr-u0b0dy/audio-ninja.git
cd audio-ninja
make run-daemon
```

The first build takes a while. When it prints "Open the app in a browser", go to <http://localhost:8080> on the
same computer. The app asks which speakers you have, then lets you play a tone on each one.

To check it from the command line, in a second terminal:

```bash
cargo run -p audio-ninja-cli --release -- status
```

- **From a phone or another computer**: they can't reach it until you
  [let them in](https://mr-u0b0dy.github.io/audio-ninja/get-started/phone-and-other-computers/).
- **As a desktop app**: `make run-gui`, while the daemon runs. On Linux it also needs `libwebkit2gtk-4.1-dev`
  and `libgtk-3-dev`.
- **Windows, and more ways to install**: see the
  [installation guide](https://mr-u0b0dy.github.io/audio-ninja/get-started/install/).

## How it works

A background program, the daemon, does all the work: it reads the sound, places it on your layout, corrects it
and sends it to every speaker on one clock. The app, the command line and Home Assistant only tell it what to do.

```mermaid
flowchart LR
  Sources[Files, radio,<br/>inputs, phones] --> Daemon
  Clients[App, command line,<br/>Home Assistant] -->|HTTP and MQTT| Daemon
  Daemon[audio-ninja-daemon<br/>decode, place, correct, time] --> Wired[Wired speakers<br/>and headphones]
  Daemon --> Network[Network speakers]
  Daemon --> Zones[Cast, DLNA, Bluetooth<br/>stereo mix]
```

| Folder | What is in it |
| --- | --- |
| [`crates/core`](crates/core) | The audio library: decoding, placing, processing, outputs and clocks |
| [`crates/daemon`](crates/daemon) | The daemon and its HTTP API |
| [`crates/gui`](crates/gui) | The app |
| [`crates/android`](crates/android) | The app for Android |
| [`crates/cli`](crates/cli) | `audio-ninja`, the command line |
| [`crates/speaker`](crates/speaker) | `audio-ninja-speaker`, which makes another computer a speaker |
| [`crates/proto`](crates/proto), [`crates/board-speaker`](crates/board-speaker), [`firmware`](firmware) | What speakers and the daemon say to each other, and the firmware for ESP32 boards |
| [`crates/iamf`](crates/iamf), [`crates/iamf-sys`](crates/iamf-sys) | IAMF decoding |
| [`docs-site`](docs-site) | The documentation |

## What comes next

More ways to install, and tests on real speakers. The
[roadmap](https://mr-u0b0dy.github.io/audio-ninja/todo/) lists what is done and what is planned, and
[the plan behind it](.claude/PRPs/prds/v0.2-platform-roadmap.prd.md) has the details of every item.

## Help and contributing

- **Documentation**: <https://mr-u0b0dy.github.io/audio-ninja/>
- **Something doesn't work**: [open an issue](https://github.com/mr-u0b0dy/audio-ninja/issues)
- **You want to change something**: [CONTRIBUTING.md](CONTRIBUTING.md). `make dev` runs the checks

## License

[Apache License 2.0](LICENSE). [NOTICE](NOTICE) lists the other people's code and the font inside, and
[assets/README.md](assets/README.md) where the images come from. The
[Legal page](https://mr-u0b0dy.github.io/audio-ninja/legal/) covers formats, protocols and trademarks.
