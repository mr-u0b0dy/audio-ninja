---
title: Get started
---

Audio Ninja is a program that runs on one computer in your home and plays to your speakers. You control it from the
app, in a window or in a browser.

:::caution[Early version, tested with simulated sound]
Audio Ninja has not been measured on real speakers yet. You build it from source, which takes some patience with a
command line.
:::

1. **[Install](install.md)**: get the source and build it, on Linux, macOS or Windows.
2. **[Quick start](quick-start.md)**: start it, open the app, choose your speakers and play a file.
3. **[The app](the-app.md)**: what each screen does, and how to open it on your phone.

Then go to [Your room](../room/index.md) to match it to your speakers, or to [Listen](../listen/index.md) for
everything it can play.

## How it fits together

```text
the app, the command line, Home Assistant  →  the daemon  →  your speakers
```

- **The daemon**, `audio-ninja-daemon`, does all the work: it opens the music, places it in your room, corrects the
  sound and keeps the speakers in time. It runs in the background on the computer your speakers are connected to.
- **The app** shows what the daemon does and tells it what to do. You can close it while music plays.
- **`audio-ninja`** is the [command line](../reference/command-line.md) for the same things.
- **`audio-ninja-speaker`** turns another computer, such as a Raspberry Pi, into a
  [network speaker](../speakers/network-speakers.md).

## Words you will meet

- **Layout**: which speakers you have and where they stand, such as stereo, 5.1 or one you made.
- **Output**: something that sound can go to, such as a sound card or a network speaker. The command line and the API
  call it a *sink*.
- **Wiring**: which output, and which of its channels, each speaker of the layout plays on. The API calls it *routes*.
- **Stereo zone**: a device that plays a stereo mix of the whole room, such as a Cast speaker.
