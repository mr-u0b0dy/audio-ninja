# Live input

Audio Ninja can play a live input instead of a file: a line in, a turntable preamp, a
microphone, or the computer's own audio. It goes through the same rendering,
processing and outputs as a file, so a stereo source can play in every room, on
network speakers, or through the room correction.

::: warning Experimental
Live input is tested with simulated capture, not yet with real capture hardware.
Please report what works and what doesn't.
:::

## Play an input

```bash
audio-ninja input list                      # find the device
audio-ninja transport load-input --device input_1
audio-ninja transport play
```

Without `--device`, the input chosen with `audio-ninja input select` is used, or else
the system's default input. In the app, choose the device under **Sources → This computer** and
click **Play this input**. (In the previous GUI it is under **Sources → Input**.)

Loading a file afterwards replaces the input, and loading an input replaces the file.

## The computer's own audio

Pick a device that records what the computer plays:

| System | Device |
|--------|--------|
| Linux (PipeWire or PulseAudio) | "Monitor of …" for the output whose audio you want |
| Windows | "Stereo Mix", if the sound card offers it (enable it in Sound settings → Recording) |
| macOS | A virtual device such as BlackHole, set as the system output |

Don't route Audio Ninja's own output into the device it records, or the sound feeds back.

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
- **A device, not an application.** To play one program's audio, route that program to
  a loopback or monitor device.
- **Up to 8 channels**, captured at 48 kHz, or 44.1 kHz if the device can't do 48. Pass
  `--rate` for another rate.

`audio-ninja transport status` shows the device. `GET /transport/playback-status` also
shows how it is doing: backlog, overruns, underflows and slipped samples. See the
[API reference](../api/reference.md#post-transport-load-input).
