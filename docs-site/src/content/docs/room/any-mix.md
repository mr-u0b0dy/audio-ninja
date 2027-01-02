---
title: How any mix fits your room
---

Audio Ninja plays each channel at the place it was mixed for, whatever speakers you have. A 7.1 film plays on a 5.1.2
room, a 22.2 mix on 7.1.4, and stereo on anything. There is nothing to set.

:::caution[Status: tested in simulation only]
Tests check which speaker gets how much of each channel, and that the loudness stays the same. Nobody has judged it by
ear on real speakers yet.
:::

## How a channel finds its speaker

Every channel has a standard position, with a label from ITU-R BS.2051: `M+030` is front left, `U-135` is the rear right
height speaker. For each channel, the first of these that fits decides:

1. **The speaker with that label** plays it, wherever the speaker really stands.
2. **A front speaker on the same side** plays front left or front right, so stereo keeps its width.
3. **A speaker close to that position** plays it alone: within 15° at ear level, or 30° for heights, if no other speaker
   is nearly as close.
4. **The two speakers around it** share it. A side channel at 90°, between a front speaker at 30° and a side speaker at
   110°, plays mostly on the side speaker.
5. **The nearer speaker** plays it if the two are too far apart to share a sound, more than 160°. This is how the side
   channels of a film play on a stereo pair. A channel straight behind you goes to both.

For the example in 4, the share is worked out with *pairwise panning*, which
[How sound is placed](../sound/rendering.md) explains.

**Heights and lows**: a height channel plays at ear level in the same direction if your room has no height speakers
there. A channel straight above you is shared by all height speakers. Low channels play at ear level unless you have low
speakers.

**Loudness**: a channel is as loud on one speaker as shared by five. With a single speaker in the room, everything but the
centre plays 3 dB lower: left and right are mostly the same signal, and would add up.

The [limiter](../sound/processing-order.md#limiter-and-headroom) works after all this, on what each speaker gets. A loud
film folded into two speakers doesn't clip.

## What the channels are

| What plays | Where the positions come from |
|---|---|
| WAV | The channel mask in the file. Without a real one, the number of channels |
| FLAC, Vorbis, Opus, ALAC, MP3, AAC | The channel order of the format |
| IAMF | The layout it is rendered to: yours, or the [nearest standard one](../processing/iamf.md) |
| Radio and other streams | As for a file in the same format |
| Live inputs | The number of channels |

When only the number is known, 1 to 8 channels mean mono, stereo, 3.0, quad, 5.0, 5.1, 6.1 and 7.1, in the order of WAV
files. In 7.1, the backs come before the sides. 10 channels are 5.1.4, 12 are 7.1.4, and 24 are 22.2 in the order of
BS.2051. Any other number has no positions: the first channel plays on your first speaker, and so on.

## The LFE channel

It goes to the subwoofers, 10 dB louder than it is recorded. Without a subwoofer, large front speakers play it. See
[Where the bass goes](how-bass-works.md).

## Stereo in a surround room

Stereo plays on the front pair only. Mono plays on the centre speaker, or on both fronts if there is none. To hear them
from every speaker, choose **Sound → Spread → Fill the room**, or:

```bash
audio-ninja processing set --spread fill
audio-ninja processing set --spread front   # back to the front speakers
```

The left channel then plays on every speaker on the left, and the right channel on every speaker on the right. The side
and rear speakers play 3 dB below the fronts and the heights 6 dB, and the whole stays as loud as before. Subwoofers
don't take part, and films in surround don't change.

## What it can't do

- **It goes by angle, not by distance.** That a speaker is nearer or louder than the others is corrected by
  [calibration](calibration.md), and for another place than the main seat by [the seat you tap](follow-the-listener.md).
- **On headphones, a height is only heard as above you** if the [ears it plays for](../sound/headphones.md#use-other-ears)
  are like yours.
- **Stereo zones** get the finished room folded into two channels, with the centre, sides and heights 3 dB lower.
