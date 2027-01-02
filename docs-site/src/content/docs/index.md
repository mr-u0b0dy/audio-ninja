---
title: Audio Ninja
description: Open-source software that plays music on the speakers you have as one surround system.
template: splash
hero:
  tagline: Open-source software that plays music on the speakers you have as one surround system.
  actions:
    - text: Get started
      link: /audio-ninja/get-started/
    - text: Which speakers work
      link: /audio-ninja/speakers/
      variant: secondary
    - text: GitHub
      link: https://github.com/mr-u0b0dy/audio-ninja
      variant: secondary
---

:::caution[Early version, tested with simulated sound]
Every version to [download](https://github.com/mr-u0b0dy/audio-ninja/releases) so far is a test version. Nearly
everything on this page was tested with simulated or virtual sound only, not with real speakers, microphones, phones, or
Bluetooth, Cast and DLNA devices. Expect to find problems, and please [report them](https://github.com/mr-u0b0dy/audio-ninja/issues).

These pages describe the newest code. What a download doesn't have yet [says so](get-started/update.md#which-version-a-page-is-about).
:::

![The app's Now playing screen: a track with its play button and volume on the left, and a plan of a 5.1 room on the right.](../../../../crates/gui/ui/e2e/screenshots/now-playing-desktop.png)

## What it does today

<div class="home-columns">

<div>

### Plays what you have

- [Files](listen/formats.md) in FLAC, WAV, MP3, AAC, Ogg Vorbis, Opus and ALAC, and surround mixes in
  [IAMF](processing/iamf.md)
- Your [music folders](listen/music-library.md) with [search](listen/search.md), [playlists](listen/playlists.md) and
  [internet radio](listen/streams-and-queue.md)
- [A line input, or what the computer plays](listen/live-input.md)
- What [music apps](listen/receivers.md) and [Music Assistant or Snapcast](listen/music-servers.md) send it

</div>

<div>

### Fits your room

- [27 ready-made layouts](room/preset-layouts.mdx), from one speaker to 22.2, or
  [your own](room/saved-layouts.md)
- Each channel is [placed where it belongs](room/any-mix.md), whatever speakers you have
- [Subwoofers](room/bass-management.md) take the bass that small speakers can't play
- [Calibration](room/calibration.md) with a microphone or [your phone](room/phone-microphone.md) sets level, delay and EQ
- The sound [centres on the seat](room/follow-the-listener.md) that you tap
- [Bass, treble and an equalizer](sound/tone.md) for your taste
- [3D sound on headphones](sound/headphones.md), as measured ears hear it

</div>

<div>

### Uses many kinds of speakers

- [Wired ones](speakers/wired.md), and [other computers](speakers/network-speakers.md) such as a
  [Raspberry Pi](speakers/raspberry-pi.md)
- [Android phones](speakers/phone-as-speaker.md), as a speaker or your own headphones, and small
  [ESP32 boards](speakers/esp32.md)
- [Snapcast](speakers/snapcast.md), [Sendspin](speakers/sendspin.md) and [AES67](speakers/aes67.md) devices
- [DLNA and Sonos](speakers/dlna.md), [Google Cast](speakers/google-cast.md) and
  [Bluetooth](speakers/bluetooth.md), which play a stereo mix of everything

</div>

<div>

### Is yours to control

- [One app](get-started/the-app.md), in a window, in a browser or [on Android](android/index.md)
- [Home Assistant](home-assistant.md), a [command line](reference/command-line.md) and an [API](api/index.md)
- It runs on your own computer, without an account
- Free under the [Apache 2.0 licence](legal.md)

</div>

</div>

## What it doesn't do

- **Surround over Bluetooth, Cast, DLNA or Sonos.** They get a stereo mix, and play later than the other speakers.
  A Bluetooth speaker can also be [one speaker of the room](speakers/bluetooth.md#as-one-speaker).
- **Different music in different rooms.** Everything plays the same thing.
- **Dolby Atmos, TrueHD or DTS.** They need a licence, so they are [not planned](legal.md#audio-formats).
- **AirPlay from every device.** iPhones, iPads and Macs
  [may not work](listen/receivers.md#which-airplay-senders-work).

The [roadmap](todo/index.md) says what comes next.

## Find your page

| You want to | Go to |
|---|---|
| Install it and hear the first sound | [Get started](get-started/index.md) |
| Play music from somewhere | [Listen](listen/index.md) |
| Tell it where your speakers stand, or calibrate | [Your room](room/index.md) |
| Add a speaker | [Speakers](speakers/index.md) |
| Change how it sounds, or use headphones | [Sound](sound/index.md) |
| Look up a command, a setting or an API call | [Reference](reference/index.md) |
| Work on Audio Ninja | [Developers](developers/index.md) |
