---
title: Bluetooth speakers
---

A Bluetooth speaker that is paired with the computer running Audio Ninja can play in two ways:

- **As a stereo zone** (the default): it plays a stereo mix of everything, a little behind the
  room. Nothing else changes.
- **As one speaker** of your layout, such as the rear left. Everything else then plays later, to
  stay in time with it.

:::tip[Tested in simulation / loopback only]
All of this is tested with simulated outputs. It has not been tried on a real Bluetooth speaker
yet, so expect to adjust the delay by ear.
:::

## Pair it first

Pair and connect the speaker in your system's Bluetooth settings. Audio Ninja has no Bluetooth of
its own: it plays to the output your system offers.

| System | What Audio Ninja sees |
|---|---|
| macOS, Windows | Each Bluetooth speaker by name, recognised as Bluetooth |
| Linux with BlueALSA | Outputs whose names start with `bluealsa`, recognised as Bluetooth |
| Linux with PipeWire or PulseAudio | Only `default`, `pipewire` or `pulse`, which play on whatever output the system uses. Choose the speaker as the system's output, then say that it is Bluetooth (below) |

```bash
audio-ninja sinks list
```

A recognised one has the kind `bluetooth (Stereo zone)`. If yours is not recognised, say so:

```bash
audio-ninja sinks use "cpal:pipewire" --bluetooth yes
```

`--bluetooth no` does the opposite, and `--bluetooth auto` goes back to what the system says.

## As a stereo zone

Turn it on under **Room → Stereo zones**, or add it to the zones through
[`POST /zones`](../api/reference.md#post-zones). It gets the whole layout folded into stereo, not only
the front left and right.

It plays about 0.2 seconds behind the room. That is fine in another room; in the same room you hear
it as an echo.

## As one speaker

In **Room**, press the output of the speaker you want it to be, choose the Bluetooth speaker, tick
**Use it as one speaker** and save. Or:

```bash
audio-ninja sinks use "cpal:JBL Flip 5" one-speaker
audio-ninja routing set FL=cpal:HDMI@0 FR=cpal:HDMI@1 "SL=cpal:JBL Flip 5@0"
```

What to know before you do:

- **Everything waits for it.** All other outputs play about 200 ms later. Pressing play, seeking and
  changing the volume take that much longer to be heard, and live inputs, such as a TV, are late
  against the picture.
- **Its sync can wander.** The radio link buffers as it likes and does not say how much. Audio Ninja
  follows what the device reports, but not what happens after that.
- **It carries that one speaker only**, on both of its sides if it is a stereo speaker.
- **It leaves the stereo zones.** When you wire the speaker to something else in the app, the
  Bluetooth speaker becomes a stereo zone again. From the command line, use
  `audio-ninja sinks use "cpal:JBL Flip 5" auto`.

## Set the delay

Few systems say how late a Bluetooth speaker really is. Audio Ninja takes the device's word if it
reports 100 ms or more, and assumes 200 ms otherwise. If the speaker is ahead of or behind the rest,
change **Bluetooth delay** in its wiring, or:

```bash
audio-ninja sinks use "cpal:JBL Flip 5" --latency 240     # 0 to 350 ms, or auto
```

More delay moves the Bluetooth speaker earlier against the others. As one speaker it can also be
measured with a microphone: [calibration](../processing/calibration.md) sets the remaining difference
in the speakers' delays.

**Health** in the app shows how far it is from the others while it plays, as far as it reports, and how
long everything waits for it. `GET /api/v1/sinks` has the same: `added_delay_ms` (how long everything waits),
and for each open output `timeline_error_ms` (how far it is from its schedule now) and
`slipped_frames` (what was corrected so far).

## Any other output as a stereo zone

An ordinary output with two channels, such as a USB sound card in the kitchen, can be a zone too:

```bash
audio-ninja sinks use "cpal:USB Audio" stereo-zone
```

It then plays the stereo mix in time with the room. An output with more channels can't be one: its
channels are for speakers of their own.
