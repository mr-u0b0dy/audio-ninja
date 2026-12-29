---
title: Set up the bass
---

Small speakers can't play deep bass, and films carry a bass channel of their own, the LFE. Tell Audio Ninja which
speakers are small, and it sends both to the subwoofers. Without a subwoofer, the large speakers at the front take them.

:::caution[Status: tested in simulation only]
The crossovers and levels were checked with test signals. No real subwoofer has been connected yet.
:::

## What you need

- A [layout](preset-layouts.mdx) with your speakers, and with your subwoofer if you have one
- The data sheets of your speakers, or a guess: a speaker that fits on a shelf is usually small

:::caution[If an AV receiver plays your speakers]
A receiver connected over HDMI does this work itself. Leave every speaker large and set the LFE channel to 0 dB.
Otherwise both do it, and the bass is far too loud.
:::

## In the app

1. Open **Room → Edit layout** and select a speaker.
2. Under **Bass**, choose **Small** for a speaker that can't play deep bass, and leave the others **Large**. Every speaker
   is large until you change it.
3. Set the **Crossover** of a small speaker: below it, the bass goes to the subwoofers. 80 Hz fits most. Choose it a
   little above the lowest note the speaker plays well: if its data sheet says "from 65 Hz", take 80 Hz. You can choose
   40 to 250 Hz.
4. Leave **LFE channel** at +10 dB. Films are recorded so that it has to play 10 dB louder than the other channels.

Each change applies at once. It belongs to the speaker, not to the layout: it holds in every layout with that speaker,
and stays when you move it.

## From the command line

```bash
audio-ninja bass set --small all --large FL,FR    # everything but the fronts is small
audio-ninja bass set --small C --crossover 100
audio-ninja bass set --lfe-gain 0                 # for an AV receiver
audio-ninja bass set --lfe-gain 10                # back to the usual
```

## Several subwoofers

Some [presets](preset-layouts.mdx) have two. To add one yourself, press **Add speaker** in the layout editor and tick
**Subwoofer**. One to four were tested. All of them play the same bass, each at an equal share.

Then [wire each to an output](../speakers/wired.md). One without an output gets no bass, and the others take its share.

How loud and how late a subwoofer plays is part of its wiring. [Calibration](calibration.md) measures both. To set them
by hand, press what the subwoofer plays on in **Room** and change **Trim** and **Delay**, or:

```bash
audio-ninja routing set FL=null:8@0 FR=null:8@1 \
  LFE=null:8@2,trim=-3,delay=4.5 LFE2=null:8@3,trim=-1
```

`null:8` is an output that makes no sound: put [your own](../speakers/wired.md) in its place. This replaces the whole
wiring, so list every speaker.

## Without a subwoofer

You don't need to do anything if your front speakers are large: they play the LFE and the bass of the small speakers.

If the front speakers are small too, set them to small all the same. Every speaker then keeps its own bass, and the LFE
is left out, because nothing in the room could play it.

## Check it worked

Play something with bass, then:

```bash
audio-ninja bass show
```

```text
LFE gain: 10.0 dB

speaker      name                     size
FL           Front left               large
FR           Front right              large
C            Centre                   small, below 90.0 Hz
SL           Side left                small, below 90.0 Hz
SR           Side right               small, below 90.0 Hz

Subwoofer LFE: automatic wiring, plays at -12.6 dBFS
The bass plays on LFE
```

The last lines say what plays the bass, and how loud it is now.

## If something is wrong

- **The bass is far too loud** → an AV receiver adds the 10 dB as well → set the LFE channel to 0 dB.
- **The subwoofer is silent** → it has no output → [wire it](../speakers/wired.md), and look at `audio-ninja bass show`
  again.
- **The test tone on the subwoofer is hardly heard** → the tone is 1 kHz, which a subwoofer isn't made for → play
  something with bass instead.
- **The subwoofer plays, but almost nothing comes from it with music** → music in stereo has no LFE, and large speakers
  keep their bass → make the speakers small.

## How it works

[Where the bass goes](how-bass-works.md) says what happens to it, what stays as it is, and what the limits are.
