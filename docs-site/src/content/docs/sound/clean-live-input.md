---
title: Clean up a noisy input
---

A fan, hiss or a hum behind somebody's voice: Audio Ninja can take it out of a microphone or line input before it plays.
Files, radio, what the computer plays and what your phone sends are never touched.

:::caution[Status: tested in simulation only]
Tested with a recorded voice mixed with recorded knocks and a calculated fan. Nobody has tried it with a real microphone
yet.
:::

## Turn it on

You need Audio Ninja [0.2.0-rc.2 or newer](../get-started/update.md#which-version-a-page-is-about).

In the app, open **Sources → This computer**, choose the **Input**, and under it choose **Reduce background noise**:

| Setting | What it does | Extra delay |
|---|---|---|
| **Off** | Nothing. This is how every input starts | None |
| **Light** | Takes out steady noise, like a fan or hiss. Most music stays, but can lose quiet parts | 20 ms |
| **Strong, for voices only** | Leaves only voices. It takes music out as well | 40 ms |

If the input plays, you hear the change after about half a second. The setting is kept for that input, so another
microphone has its own.

On the command line:

```bash
audio-ninja input noise light                              # the input that plays
audio-ninja input noise strong --device "USB Audio CODEC"
audio-ninja input noise off
```

**For a turntable**, try Light and listen to a quiet passage. If something is missing, turn it off. Strong is wrong for
music: it leaves almost nothing.

## What it can do

Measured with a voice and a noise that were equally loud:

| Noise | Light | Strong |
|---|---|---|
| A fan | 3.5 dB better | 7 dB better |
| Knocks and rattling | 7 dB better | 11 dB better |

"Better" is how far everything that isn't the voice sinks below it. While nobody speaks, a fan becomes 30 to 50 dB
quieter, which is next to nothing.

- **A hum from the mains can stay.** By itself, with its overtones, it is close enough to a low voice that both settings
  can take it for one. A better cable or another socket helps more.
- **Other people talking stay too.** Both keep voices, whoever they belong to.
- **It doesn't stop howling** when the microphone hears the speakers.

## What it costs

While it is on, **Health** shows how much of the processor it takes. On the computer we tested with, Light took under
1% of one core and Strong 7%. A Raspberry Pi needs several times that. If the sound breaks up with Strong, use Light.

## How it works

Both are small neural networks that have learnt what speech sounds like. They look at the sound a hundred times a second
and turn down the parts of the spectrum that aren't speech. Light is [RNNoise](https://jmvalin.ca/demo/rnnoise/),
Strong is [DeepFilterNet 3](https://github.com/Rikorose/DeepFilterNet). They run on your computer: no sound leaves it.

The API is in the [reference](../api/reference.md#post-inputnoise-reduction).
