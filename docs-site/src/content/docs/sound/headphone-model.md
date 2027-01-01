---
title: How the headphone sound is made
---

Each channel plays from a speaker that isn't there, and Audio Ninja works out what each of your ears would hear of it.
It knows that from measured ears: those of a dummy head, or [your own](headphones.md#use-other-ears).

:::caution[Status: tested in simulation only]
Tests check the numbers below. Nobody has judged the sound by ear yet.
:::

## Three clues to where a sound is

- **Time.** A sound from the left reaches the right ear later. For a speaker 30° to one side it is about 0.24 ms, and at
  most 0.65 ms for one straight to the side.
- **The shadow of the head.** The head is in the way of high notes, and low ones go around it. So high notes are louder
  in the near ear, and much quieter in the far one.
- **The shape of the ear.** Its folds make some high notes louder and others quieter, each direction in its own way. That
  is how you tell front from back, and above from below. Between 1 and 16 kHz, a sound from straight ahead and the same
  one from behind differ by 6 dB on average.

## Where the ears come from

The ears that are included are those of KEMAR, a dummy head with ears of average size. Bill Gardner and Keith Martin of
the [MIT Media Laboratory](https://sound.media.mit.edu/resources/KEMAR.html) measured it in 1994, from 710 directions.
Your own come from a SOFA file, the usual format for such measurements.

Audio Ninja doesn't play the measurement as it is. It keeps two things of each direction: how loud every frequency
arrives at each ear, and how much later at one than at the other. These go:

- **What is the same from every direction**: the speaker and the microphone of the measurement, and the part of the ear
  that headphones are built to make up for already (*diffuse-field equalization*).
- **The echoes of the room** that it was measured in: only the first 5 ms count.
- **Differences below 150 to 350 Hz**, where small loudspeakers measure badly and a head changes little.

For a speaker between measured directions, the three around it are mixed by how near they are. Left out one at a time
and worked out from their neighbours, the included directions are off by 0.7 dB and 2 µs on average.

## Where the speakers that aren't there stand

In **Headphones mode**, each channel of what you play has its own:

| Channels | Places |
|---|---|
| Mono | Straight ahead |
| Stereo | 30° to each side |
| 3.0 | Stereo, and one straight ahead |
| Quad | 45° and 135° to each side |
| 5.0, 5.1 | 3.0, and 110° to each side |
| 6.1 | 5.1, and one straight behind |
| 7.1 | 3.0, 90° and 150° to each side |
| Other mixes, such as 7.1.4 | The [standard position](../room/any-mix.md) of each channel |

Channels without a known position play from straight ahead. The LFE goes to both ears, 6 dB quieter than it is recorded.

A network speaker with `--mode binaural` works from your layout instead: it plays the finished sound of each speaker
from where that speaker stands.

The [limiter](processing-order.md#limiter-and-headroom) comes after the mix.

## The simple model

The third choice, **None, a simple model**, has no ears at all. It uses a formula for a head shaped like a ball with a
radius of 8.75 cm: the delay is Woodworth's, and the shadow lifts high notes by up to 6 dB in the near ear and takes
up to 20 dB off them in the far one. That is the *structural model* of Brown and Duda (1998), without its parts for the
ears and the shoulders. Left and right are clear, but front, back and above sound the same. Versions up to 0.2.0-rc.2
only have this one.

It changes the tone less than measured ears do. Try it if voices sound strange to you with the others.

## What it can't do

- **They aren't your ears.** With another person's, some people hear the front as if it were behind them, or above. The
  more the ears are like yours, the better it works.
- **The sound stays near your head** more than with real speakers, because there is no room around it.
- **It doesn't follow your head.** When you turn it, the room turns along. A network speaker can be told once which
  way you face, with `--facing`.
- **It isn't made for your headphones.** There is no correction for a model.
