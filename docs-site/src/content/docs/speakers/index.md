---
title: Speakers
---

You can use every kind of speaker on this page at once. All of them play the same music.

## Two ways to take part

- **As one speaker of the room.** It plays its own channel, such as the rear left, in time with the others. That is
  what makes surround work.
- **As a stereo zone.** It plays a [stereo mix of the whole room](stereo-zones.md), usually some time after the
  others. That is fine in another room, and sounds like an echo in the same one.

| Speaker | Takes part as | Behind the room | Tested with |
|---|---|---|---|
| [Outputs of the computer](wired.md): analogue, USB, HDMI | One speaker per channel | In time | Simulated and virtual outputs |
| [Another computer](network-speakers.md) with the speaker program | One speaker. Or a stereo or headphone mix | In time | The program itself, on one computer |
| [An Android phone](phone-as-speaker.md) with the app | One speaker. Or a stereo or headphone mix | In time | Emulated phones |
| [A spare Android phone](spare-phone.md) that starts by itself | One speaker. Or a stereo mix | In time | Emulated phones |
| [A Raspberry Pi](raspberry-pi.md) with the ready-made image | One speaker. Or a stereo or headphone mix | In time | An emulated Raspberry Pi |
| [An ESP32 board](esp32.md) with an amplifier or a DAC (experimental) | One speaker. Or a stereo mix | In time | Emulated boards |
| [Snapcast](snapcast.md) clients | One speaker each | In time | The standard client, on one computer |
| [Sendspin](sendspin.md) players | One speaker each | In time | The library Music Assistant uses, on one computer |
| [AES67](aes67.md) equipment | Up to 8 speakers in one stream | In time | Receivers written for the tests |
| [Bluetooth](bluetooth.md) speakers | A stereo zone, or one speaker if you choose | About 0.2&nbsp;s | Simulated outputs |
| [LE Audio](le-audio.md) speakers and headphones | A stereo zone, or one speaker if you choose | About 0.1&nbsp;s | An emulated device on Linux |
| [Auracast](auracast.md) speakers and earbuds, any number (experimental) | One stereo zone together | About 0.1&nbsp;s | An emulated adapter on Linux |
| [DLNA and Sonos](dlna.md) speakers | A stereo zone | Often 1 to a few seconds | A simulated device |
| [Google Cast](google-cast.md) devices | A stereo zone | A few seconds | A simulated device |
| [Anything that opens a web address](http-stream.md), such as VLC | A stereo zone | About a second | Players on one computer |

:::caution[Status: tested in simulation only]
Nobody has recorded a test of any of these with real speakers yet. "In time" is what the design does and what the
tests show, not a measurement in a room. The delays of Bluetooth, DLNA and Google Cast are assumptions. [How speakers
stay in time](sync.md) explains the design, and you can [measure yours](measure-sync.md).
:::

## Look something up

- [Battery levels](battery.md): which speakers show their charge, and when the app warns you
- [Network protocols](protocols.md): what Audio Ninja supports of Snapcast, Sendspin and AES67, and how its own
  speaker protocol works
- [Daemon options](../reference/configuration.md#daemon-options): all options that start speakers
