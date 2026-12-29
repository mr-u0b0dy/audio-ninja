---
title: Add wired speakers
---

Speakers on the computer's own outputs: the line out, a USB interface, or an AV receiver on HDMI. Each channel of an
output plays one speaker of your layout. You can use several outputs together.

:::caution[Status: tested in simulation only]
Tested with outputs that make no sound and with virtual ones, not with real speakers.
:::

## What you need

- The daemon [running](../get-started/quick-start.md) on the computer the speakers are connected to
- An output with a channel for each speaker, or several outputs
- A [layout](../room/preset-layouts.mdx) that matches your speakers

## If one output has all the speakers

Choose it in the app under **Settings → Outputs and inputs**, or on the command line:

```bash
audio-ninja sinks list
audio-ninja sinks default cpal:HDMI
```

`sinks list` shows the outputs with their names, and `*` marks the one in use. Write the name as it is there, in
quotes if it has spaces.

The speakers then share that output's channels in the usual order: front left, front right, centre, LFE, and then the
surrounds. With eight channels, the rears come before the sides. A layout with other speakers fills the channels in
its own order.

:::note[Surround on Linux: wire the speakers yourself]
On Linux, every output that can play stereo opens in stereo, even if it has more channels. The front speakers then
play everything, and the others show **No channel left** in **Room**. Wire each speaker to its channel as below: the
output then opens as many as you use.
:::

## If you want to choose the channels

In the app, open **Room**, press what a speaker plays on, choose its output and channel, and press **Save wiring**.
The app counts channels from 1.

On the command line, give every speaker its output and, after the `@`, its channel. **Here the first channel is 0**:

```bash
audio-ninja layout set 5.1
audio-ninja routing set \
  FL=cpal:USB@0 FR=cpal:USB@1 C=cpal:USB@2 LFE=cpal:USB@3 \
  SL=cpal:HDMI@0 SR=cpal:HDMI@1
```

This replaces the whole wiring, and a speaker you leave out is silent, so list them all. Add `,trim=-3` or
`,delay=1.5` after a channel to change that speaker's level in dB or delay in ms. `audio-ninja routing auto` goes back
to one output for all.

Two devices never run at exactly the same speed. Audio Ninja [follows the drift](sync.md#staying-in-time) of each, so
they stay together.

## Use an output as a stereo zone

A stereo output can also play a [mix of everything](stereo-zones.md), for example a USB sound card with speakers in
the kitchen. It plays in time with the room.

1. Say what the output is for:

   ```bash
   audio-ninja sinks use "cpal:USB Audio" stereo-zone
   ```

2. In the app, turn it on under **Room → Stereo zones**.

`audio-ninja sinks use "cpal:USB Audio" auto` makes it an ordinary output again. An output with more than two channels
can't be a zone: its channels are for speakers of their own.

## Check it worked

Pause the music, then:

```bash
audio-ninja routing tone SL
audio-ninja routing tone-off
```

The tone comes from that speaker only, and from any stereo zone that is on. In the app, use **Test** in the speaker's
row under **Room**. `audio-ninja routing show` lists what each speaker is wired to.

## If something is wrong

- **An output is missing from the list** → it was connected a moment ago, or another program uses it alone → press
  **Look again** under **Settings → Outputs and inputs**. If that doesn't help, close the other program, or start the
  daemon again.
- **"speaker SL is not in the layout"** → your layout has other speakers → `audio-ninja layout get` shows their ids.
- **A speaker shows "No channel left" in Room** → the output opened with fewer channels than the layout has speakers →
  wire the speakers yourself as above, choose a smaller layout, or add another output.
- **"pause or stop playback before playing the test tone"** → music is playing → pause it.
- **Speakers on two outputs are apart right after you wired them** → an output that was just opened can start late,
  which happened with virtual ones → stop the music and play again. **Health** in the app shows how far each is off.
- **The tone comes from the wrong speaker** → two are swapped → change their channels in **Room**.
