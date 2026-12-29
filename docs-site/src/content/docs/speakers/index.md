---
title: Speakers
---

You can mix every kind of speaker on this page. All of them play the same music.

There are two ways a speaker can take part, and the difference matters:

- **As one speaker of the room.** It plays its own channel, such as the rear left, in time with the others. That is what
  makes surround work.
- **As a stereo zone.** It plays a stereo mix of the whole room, some time after the others. That is fine in another
  room, and sounds like an echo in the same one.

| Speaker | Takes part as | Behind the room | Tested with |
|---|---|---|---|
| [Wired to the computer](wired.md): line out, USB, HDMI | One speaker per channel | In time | Simulated outputs |
| [Another computer](network-speakers.md) with the speaker program | One speaker. Can also play a headphone or stereo mix | In time | The speaker program on one computer |
| [Snapcast](snapcast.md) clients | One speaker each | In time | Real `snapclient` programs on one computer |
| [Sendspin](sendspin.md) players | One speaker each | In time | Test players |
| [AES67](aes67.md) equipment | Up to 8 speakers | In time | Test receivers |
| [Bluetooth](bluetooth.md) | A stereo zone, or one speaker if you choose | About 0.2&nbsp;s | Simulated outputs |
| [DLNA and Sonos](dlna.md) | A stereo zone | [Varies by device](dlna.md#delay-line-it-up-with-your-other-speakers) | A simulated device |
| [Google Cast](google-cast.md) | A stereo zone | A few seconds | A simulated device |
| [Anything that opens a web address](http-stream.md), such as VLC | A stereo zone | About a second | Players on one computer |

:::caution[Status: tested in simulation only]
None of these has been tried on real speakers yet, so "in time" is what the design does and the tests show, not a
measurement in a room. [How speakers stay in time](sync.md) explains it, and has a way to measure yours.
:::

## Planned

| What | Roadmap task |
|---|---|
| [LE Audio speakers and headphones](le-audio.md) | C7 |
| [Auracast broadcast](auracast.md) | C8 |
| [Raspberry Pi image](raspberry-pi.md) | C9 |
| [ESP32 speaker firmware](esp32.md) | C10 |
| [Battery levels](battery.md) | C12 |
| [Your phone as a speaker](phone-as-speaker.md) | K4, K5 |
