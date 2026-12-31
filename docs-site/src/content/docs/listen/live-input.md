---
title: Play a turntable, a TV or a microphone
---

Audio Ninja can play what comes in on the computer instead of a file: a line input, a turntable's preamp, a USB sound
card or a microphone. It goes through the same processing to the same speakers, so a turntable can play in every room.

:::caution[Status: tested in simulation only]
Tested with virtual inputs on Linux. Nobody has tried it with a real sound card yet.
:::

To play a program or everything the computer plays, see [Play the computer's sound](computer-sound.md).

## What you need

- The daemon [running](../get-started/quick-start.md) on the computer the device is connected to
- For a turntable, a preamp for records (phono), in the turntable, the amplifier or a box of its own
- For a microphone, speakers that it can't hear, or it will howl

## Play it

In the app, open **Sources → This computer**, choose the **Input** and click **Play this input**. If you control another
computer, the section is called **The computer running Audio Ninja**.

On the command line, take the `name` of the device from the list:

```bash
audio-ninja input list
audio-ninja transport load-input --device "USB Audio CODEC"
audio-ninja transport play
```

The `id` works too, but it can change when you plug something in. Of two devices with the same name, the second has `#2`
at the end. Without `--device` you get the system's default input.

What plays goes on until you load something else. Loading a file replaces the input, and the other way round.

## Take noise out of it

A fan or hiss in the background? Choose **Reduce background noise** under the input. See
[Clean up a noisy input](../sound/clean-live-input.md).

## Check it worked

```bash
audio-ninja transport status
audio-ninja levels
```

`status` shows the input's name after `live`, and `levels` moves while there is sound.

## What the computer plays

That has [a page of its own](computer-sound.md).

## Good to know

- **Delay**: Audio Ninja holds about 30 ms of sound between the input and the outputs, and the outputs add their own. A
  sound card adds little. Network speakers add a few hundred milliseconds: fine for music, but not for the sound of a
  film, which comes later than the picture.
- **Less noise**: taking noise out adds 20 or 40 ms to that.
- **Channels**: up to 8, stereo if the device offers it.
- **Sample rate**: 48 kHz, or 44.1 kHz if the device can't do that. `--rate 96000` asks for another.
- **Clocks**: the input and the outputs never run at exactly the same speed. Audio Ninja leaves out or repeats a single
  sample now and then to keep the delay where it was.
- **Pause** holds the outputs. When you press play again, it goes on with what comes in then. You can't go back.

## If something is wrong

- **"device not found"** → the name is different, or the device was unplugged → copy the `name` from
  `audio-ninja input list`.
- **It loads, but `levels` doesn't move** → the input is muted or turned down in the system's sound settings, or another
  input is chosen there → check it there.
- **Clicks or gaps** → look at `live` in the answer of `curl http://localhost:8080/api/v1/transport/playback-status`:
  `overruns` and `underflows` count sound that was lost, and `error` says why the input stopped.

The API is in the [reference](../api/reference.md#post-transportload-input).
