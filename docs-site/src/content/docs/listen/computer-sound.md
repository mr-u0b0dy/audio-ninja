---
title: Play the computer's sound
---

Play whatever the computer that runs Audio Ninja plays: a browser, a game, or a music service's own program.

:::caution[Status: tested in simulation only]
Tested on Linux with PipeWire and PulseAudio and virtual outputs, without a sound card. On Windows and macOS it is
built, but it has never been run.
:::

## Turn it on

In the app, open **Sources → This computer** and click **Play the computer's sound**. Or on the command line:

```bash
audio-ninja input system                    # can it, and what is left to do
audio-ninja transport load-input --device system
audio-ninja transport play
```

What you do next depends on the system.

### Linux

While it plays, the computer has one more output, called **Audio Ninja**. Choose it in the sound settings, for
everything or for a single program. What plays there plays through Audio Ninja, and not on the computer's own speakers.
Its volume control works.

:::caution[It can suddenly be loud]
When you load something else in Audio Ninja or stop the daemon, this output is gone. Programs that still play move to
the computer's normal output, and Audio Ninja no longer turns them down. In a test with Audio Ninja's volume at -20 dB,
the sound came back 20 dB louder. It also stayed there when the "Audio Ninja" output was back, until the program was
started again. Pause what plays before you load something else.
:::

- It needs PipeWire or PulseAudio, and the daemon has to run as the user who is logged in. As a system service with a
  user of its own, it can't reach your sound.
- Audio Ninja can still play on this computer's speakers. Its own sound is kept off the "Audio Ninja" output, so nothing
  goes round in circles.
- It is stereo. Programs with more channels are mixed down.
- With PulseAudio, the first sound can take two seconds.

To let an output go on playing and take a copy of its sound, play its "Monitor of …" input instead, like [any other
input](live-input.md#play-it). Audio Ninja can't play on that same output: the input then stops with an error.

### Windows

Everything that plays on the default output also plays through Audio Ninja. That output goes on playing, so turn its
speakers down, or make an output without speakers the default. Audio Ninja has to play somewhere else, such as network
speakers or another output. It refuses to play on the output it listens to.

### macOS

macOS lets no program take its sound directly, so you need a virtual sound device. Install one, such as
[BlackHole](https://existential.audio/blackhole/), and choose it as the output in **System Settings → Sound**. Audio
Ninja finds BlackHole, Loopback, Soundflower, VB-Cable and Background Music by name. If yours is part of an aggregate
device, play that device as an [input](live-input.md#play-it). Choose another output for Audio Ninja itself: it refuses
to play on the device it listens to.

## Check it worked

Play something in another program. `audio-ninja levels` moves, and so does the room plan in **Now playing**.

## Good to know

- **Films and games**: the sound comes later than the picture, by about 30 ms and what your outputs add. That is hard to
  notice on a sound card, and easy on network speakers, which add a few hundred milliseconds.
- **One program only**: send that program to the output Audio Ninja listens to, in the system's sound settings.

## If something is wrong

- **"Not available", or no button in the app** → the text beside it says what is missing: a sound server on Linux, a
  virtual device on a Mac.
- **Nothing is heard on Linux** → the program still plays on another output → choose "Audio Ninja" for it in the sound
  settings while it plays.
- **"Audio Ninja would play on …, the output it captures"** → the sound would go round in circles → choose
  [another output](../speakers/wired.md) for Audio Ninja.
