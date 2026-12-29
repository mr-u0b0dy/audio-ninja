---
title: How sound is placed
---

A speaker plays what was mixed for its place. A sound that belongs between two speakers is played by both, and you
hear it from the place between them. This page says how that is worked out. [How any mix fits your
room](../room/any-mix.md) says which speakers are chosen.

:::caution[Status: tested in simulation only]
Tests check the numbers. Nobody has judged the result by ear on real speakers yet.
:::

## Between two speakers

When the same sound comes from two speakers, you hear one sound, nearer to the louder one. The usual formula for how
loud each has to be is *VBAP*, vector base amplitude panning (Pulkki, 1997). Audio Ninja uses it for the two speakers
next to the place, on one level.

For example, a 5.1 room has no speaker at 90° to the left, where a 7.1 film has its side channel. The neighbours are
front left at 30° and side left at 110°:

| Speaker | Gain | Share of the energy |
|---|---|---|
| Side left, 20° away | 0.93 | 87 % |
| Front left, 60° away | 0.37 | 13 % |

The shares always add up to 100 %, so the sound is as loud as from one speaker.

This works well in front of you. At your side, hearing is less exact about sounds between two speakers, so a speaker
in the right place is better than any formula.

## Sounds that aren't channels

Some [IAMF files](../processing/iamf.md) hold more than channels:

- **Objects**: a sound and the place it is at, which can move.
- **Ambisonics**: the sound around one point, not tied to any speakers.

libiamf, the decoder made by the authors of IAMF, turns both into the channels of the standard layout nearest to yours.
From there on they are channels like any others.

## On headphones

There are no speakers, so each ear gets what it would hear of them. See
[How the headphone sound is made](headphone-model.md).

## What it can't do

- **It doesn't pan between levels.** A height channel plays on the height speakers or at ear level, never on both.
- **It goes by the direction from your seat.** Away from it, sounds move to the nearer speaker, as with any speakers.
- **It doesn't use every speaker.** A song in stereo plays on two, also in a 9.1.6 room, unless you
  [spread it](../room/any-mix.md#stereo-in-a-surround-room).

[The library](library.md) also has a panner for triangles of speakers and an ambisonics decoder. The player uses
neither.
