---
title: Sound
---

What happens to the music between the file and your speakers, and what you can change. In the app, all of it is in the
**Sound** view.

| You want | Page |
|---|---|
| The same loudness from song to song | [Loudness](loudness.md) |
| To hear quiet parts at night, or speech under loud effects | [Dynamic range control](drc.md) |
| The whole room on headphones | [Headphones](headphones.md) |
| More or less bass from the subwoofers | [Bass management](../room/bass-management.md) |
| To correct what the room does | [Calibration](../room/calibration.md) |

:::caution[Status: tested in simulation only]
The processing was checked by calculation and with test signals. Nobody has judged it by ear on real speakers yet.
:::

## How sound is placed

[Any mix on any room](../room/any-mix.md) says what the player does with each channel. These pages explain the methods
behind it, for people who are curious or who use the library in their own program:

- [Overview](rendering.md) and [comparison](comparison.md)
- [VBAP](vbap.md): between speakers
- [Ambisonics (HOA)](hoa.md): a decoder in the library. The player doesn't use it: ambisonics in IAMF files are
  [decoded by libiamf](../processing/iamf.md#what-it-decodes)

## Planned

| What | Roadmap task |
|---|---|
| [Stay audible over room noise](room-noise.md) | N1 |
| [Clean up a noisy input](clean-live-input.md) | N2 |
| [Cancel hum at your seat](anti-noise.md) | N4 |
| Headphone sound from measured ears (SOFA files) | I1 |
