---
title: Live input
---

Audio Ninja can play a live input instead of a file: a line in, a turntable preamp, a
microphone, or the computer's own audio. It goes through the same rendering,
processing and outputs as a file, so a stereo source can play in every room, on
network speakers, or through the room correction.

:::caution[Experimental]
Live input is tested in simulation / loopback only, not yet with real capture hardware.
The computer's own audio is tested on Linux with PipeWire and PulseAudio and virtual
outputs; on Windows and macOS it has never been run.
Please report what works and what doesn't.
:::

## Play an input

```bash
audio-ninja input list                      # find the device
audio-ninja transport load-input --device input_1
audio-ninja transport play
```

For the computer's own audio, the device is `system`: see [below](#what-the-computer-plays).

Without `--device`, the input chosen with `audio-ninja input select` is used, or else
the system's default input. In the app, choose the device under **Sources → This computer** and
click **Play this input**, or click **Play the computer's sound**.

Loading a file afterwards replaces the input, and loading an input replaces the file.

## What the computer plays

In the app, click **Play the computer's sound** under **Sources → This computer**. On the
command line:

```bash
audio-ninja input system                    # can it, and what is left to do
audio-ninja transport load-input --device system
audio-ninja transport play
```

What happens next depends on the system the daemon runs on.

### Linux

While it plays, the computer has one more output, called **Audio Ninja**. Choose it in the
sound settings, for everything or for a single program. What plays there plays through Audio
Ninja and not on the computer's own speakers, and its volume control works. Load something
else, or stop the daemon, and the output is gone: programs go back to the output they had.

- It needs PipeWire or PulseAudio, and the daemon has to run as the user who is logged in. A
  daemon that runs as a system service with its own user can't reach your sound.
- Audio Ninja can still play on this computer's speakers: its own sound is kept off the
  "Audio Ninja" output, so nothing goes round in circles.
- Programs with more than two channels are mixed down to stereo.
- With PulseAudio, the first sound can take two seconds to arrive.

To capture what another output plays while it goes on playing, choose its "Monitor of …"
input. Audio Ninja can't play on that same output: the capture then ends with an error.

### Windows

Everything that plays on the default output also plays through Audio Ninja. That output goes
on playing, so turn its speakers down, or make an output without speakers the default.
Audio Ninja has to play somewhere else: network speakers, or another output of the computer. It
refuses to play on the output it captures.

### macOS

macOS doesn't let a program capture the system's sound this way, so it needs a virtual sound
device. Install one, such as [BlackHole](https://existential.audio/blackhole/), and choose it as
the output in **System Settings → Sound**. Audio Ninja finds BlackHole, Loopback, Soundflower,
VB-Cable and Background Music by name. If yours is part of an aggregate device, play that
device as an input. Choose another output for Audio Ninja itself; it refuses to play on the
device it captures.

## Latency

About 30 ms of audio waits between the input and the outputs, plus what the outputs add.
A local device adds its own buffer. Network speakers add their lead time: Snapcast and
Sendspin players need a few hundred milliseconds, which suits music but not lip sync
with video.

The input and the outputs run on separate clocks that drift apart slowly. Audio Ninja
holds the latency where it settled in the first second by dropping or repeating a single
sample now and then.

## Limits

- **No seeking.** Pause and stop hold the outputs. Play starts again with the newest
  audio.
- **An output, not an application.** To play one program's audio, send that program to the
  output that is captured, in the system's sound settings.
- **Up to 8 channels**, captured at 48 kHz, or 44.1 kHz if the device can't do 48. Pass
  `--rate` for another rate.

`audio-ninja transport status` shows the device. `GET /transport/playback-status` also
shows how it is doing: backlog, overruns, underflows and slipped samples. See the
[API reference](../api/reference.md#post-transportload-input).
