---
title: How the headphone sound is made
---

Each channel plays from a speaker that isn't there, and Audio Ninja calculates what each of your ears would hear of
it. It uses a formula for a head shaped like a ball, not a measurement of real ears.

:::caution[Status: tested in simulation only]
Tests check the numbers below. Nobody has judged the sound by ear yet.
:::

## Two clues to where a sound is

- **Time.** A sound from the left reaches the right ear later. For a speaker 30° to one side it is 0.26 ms, and at
  most 0.66 ms for one straight to the side. The formula is Woodworth's, for a head with a radius of 8.75 cm.
- **The shadow of the head.** The head is in the way of high notes, and low ones go around it. High notes that go
  straight into an ear are up to 6 dB louder, and up to 20 dB quieter on the far side. Low notes stay as they are.

Together these are the *structural model* of Brown and Duda (1998), without the parts for the ears and the shoulders.

## Where the speakers that aren't there stand

In **Headphones mode**, each channel of what you play has its own:

| Channels | Places |
|---|---|
| Mono | Straight ahead |
| Stereo | 30° to each side |
| 3.0 | Stereo, and one straight ahead |
| Quad | 45° and 135° to each side |
| 5.0, 5.1 | 3.0, and 110° to each side |
| 7.1 | 3.0, 90° and 150° to each side |
| Other mixes, such as 7.1.4 | The [standard position](../room/any-mix.md) of each channel |

Channels without a known position play from straight ahead. So does everything in 6.1, which is a fault. The LFE goes to
both ears, 6 dB quieter than it is recorded.

A network speaker with `--mode binaural` works from your layout instead: it plays the finished sound of each speaker
from where that speaker stands.

The [limiter](processing-order.md#limiter-and-headroom) comes after the mix.

## What it can't do

- **Front and back sound much the same.** The outer ear tells them apart, and the model has none. For the same reason,
  a height speaker isn't heard as above you.
- **The sound stays near your head** more than with real speakers, because there is no room around it.
- **It doesn't follow your head.** When you turn it, the room turns along. A network speaker can be told once which
  way you face, with `--facing`.
- **It isn't made for your headphones.** There is no correction for a model.

Loading measured ears (SOFA files) is planned: task I1 on the [roadmap](../todo/index.md).
