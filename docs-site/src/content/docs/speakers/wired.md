---
title: Add wired speakers
---

Speakers on the computer's own outputs: the line out, a USB interface, or an AV receiver on HDMI. Each channel of an
output plays one speaker of your layout. You can use several outputs together.

:::caution[Status: tested in simulation only]
Tested with outputs that make no sound, not with real sound cards.
:::

## What you need

- The daemon [running](../get-started/quick-start.md) on the computer the speakers are connected to
- An output with a channel for each speaker, or several outputs
- A [layout](../room/preset-layouts.mdx) that matches your speakers

## If one output has all the speakers

Choose it in the app under **Settings → Outputs and inputs**, or:

```bash
audio-ninja sinks list
audio-ninja sinks default cpal:HDMI
```

`sinks list` shows the outputs with their names and channels, and `*` marks the one in use. Take the name as it is there.
The speakers of the layout get its channels in order.

## If they are on several outputs

In the app, open **Room**, press what a speaker plays on, and choose its output and channel. On the command line, give
every speaker its output and, after the `@`, its channel, counted from 0:

```bash
audio-ninja routing set \
  FL=cpal:USB@0 FR=cpal:USB@1 \
  SL=cpal:HDMI@0 SR=cpal:HDMI@1
```

This replaces the whole wiring, so list every speaker. `audio-ninja routing auto` goes back to one output for all.

Two devices never run at exactly the same speed. Audio Ninja follows the drift of each, so they stay together.

## Check it worked

```bash
audio-ninja routing show
audio-ninja routing tone SL
audio-ninja routing tone-off
```

The tone comes from that speaker only. In the app, use **Test** in the speaker's row under **Room**.

## If something is wrong

- **An output is missing from the list** → it was connected after the daemon started, or another program has it → close
  that program, or start the daemon again.
- **A speaker shows "No channel left" in Room** → the layout has more speakers than the output has channels → choose a
  smaller layout, or wire that speaker to another output.
- **The tone comes from the wrong speaker** → two are swapped → change their channels in **Room**.
