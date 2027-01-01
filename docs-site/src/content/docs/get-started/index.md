---
title: Get started
---

Audio Ninja is a program that runs on one computer in your home and plays to your speakers. You control it from the
app, in a browser or in a window of its own.

:::caution[Status: tested in simulation only]
Nobody has reported trying Audio Ninja on real speakers yet. The version to download is a test version.
:::

1. **[Install](install.md)**: download it, or build it from its source code.
2. **[Quick start](quick-start.md)**: start it, choose your speakers and play a file.

Then, as you need them:

- [The app](the-app.md): what is on each screen
- [Control it from your phone or another computer](phone-and-other-computers.md), or with the [Android app](../android/index.md)
- [Run it in the background](background-service.md), and give it options there
- [Update it](update.md): it tells you when a newer version is out. Also, which version a page is about
- [Set it up from the command line](from-the-command-line.md), for a computer without a screen
- [Your room](../room/index.md), to match it to your speakers, and [Listen](../listen/index.md), for everything it can
  play

## How it fits together

```text
the app, the command line, Home Assistant  →  the daemon  →  your speakers
```

- **The daemon**, `audio-ninja-daemon`, does all the work: it opens the music, places it in your room, corrects the
  sound and keeps the speakers in time. It runs on the computer your speakers are connected to.
- **The app** shows what the daemon does and tells it what to do. The daemon has it inside, and gives it to your browser.
  You can close it while music plays.
- **`audio-ninja`** is the [command line](../reference/command-line.md) for the same things.
- **`audio-ninja-speaker`** turns another computer, such as a Raspberry Pi, into a
  [network speaker](../speakers/network-speakers.md). An Android phone can be one [with the app](../speakers/phone-as-speaker.md).

## Words you will meet

- **Layout**: which speakers you have and where they stand, such as stereo, 5.1 or one you made.
- **Output**: something that sound can go to, such as a sound card or a network speaker. The command line and the API
  call it a *sink*.
- **Wiring**: which output, and which of its channels, each speaker of the layout plays on. The API calls it *routes*.
- **Stereo zone**: a device that plays a stereo mix of the whole room, such as a Google Cast speaker.
- **Code**: what another device needs to control the daemon. The command line and the API call it the *token*.
