# Any mix on any room

Audio Ninja places each channel of what you play at the position it was mixed for, whatever
speakers you have. A 7.1 film plays on a 5.1.2 room, a 22.2 mix on 7.1.4, and stereo on
anything.

## How a channel finds its speaker

Every channel has a standard position, named by its ITU-R BS.2051 label (`M+030` is front
left, `U-135` top rear right). For each one, in this order:

1. **The speaker with that label** plays it, wherever the speaker really stands.
2. **A speaker close to that position** plays it alone: within 15° at ear level and 30° for
   heights, when no other speaker is nearly as close. The main left and right always go to one
   front speaker on their side, so stereo keeps its width.
3. **The two speakers around it** share it, with pairwise VBAP: a side channel at 90° between a
   front speaker at 30° and a surround at 110° plays mostly on the surround.
4. **The nearer speaker** takes it when the gap is too wide to pan across (over 160°), as with
   surround channels on a stereo pair.

A channel from a height layer that your room doesn't have plays at ear level in the same
direction. A channel straight above is shared by all height speakers. Channels below ear level
play at ear level unless you have low speakers.

Panning never changes how loud a channel is: its energy is the same on one speaker as shared
by five. The one exception is a room with a single speaker, where everything but the centre
is 3 dB lower, because left and right are mostly the same signal and would add up.

The limiter runs after the channels are placed, so a loud surround mix folded into two speakers
does not clip.

## What the channels are

| Source | Where the positions come from |
|---|---|
| WAV | The channel mask; without a real one, the channel count |
| FLAC, Vorbis, Opus, ALAC, MP3, AAC | The format's channel order |
| IAMF | The layout it is rendered to: yours, or the [nearest standard one](../processing/iamf_decoder.md#fitted-to-your-speakers) |
| Radio and other streams | As for the same format in a file |
| Live inputs | The channel count |

By count, 1 to 8 channels mean mono, stereo, 3.0, quad, 5.0, 5.1, 6.1 and 7.1 in WAVE order
(7.1 has its backs before its sides), 10 is 5.1.4, 12 is 7.1.4 and 24 is 22.2 in BS.2051 order.
Other counts have no positions: channel 1 plays on your first speaker, and so on. The load
response lists the positions as `channel_labels`.

## The LFE channel

Until bass management arrives (roadmap phase L4), the LFE channel is passed on as it is: to every
subwoofer, sharing its energy, or for a mix with two LFE channels to the subwoofers labelled
`LFE1` and `LFE2`. A room without a subwoofer drops it. There is no +10 dB in-band gain and no
crossover yet.

## Stereo in a surround room

Stereo plays on the front pair only, and mono on the centre speaker (or as a phantom centre
between the front pair). To hear them from every speaker, set the spread:

```bash
audio-ninja processing set --spread fill
audio-ninja processing set --spread front   # back to the front speakers
```

With `fill`, the left channel plays on every speaker on the left and the right channel on
every speaker on the right, surrounds 3 dB and heights 6 dB below the fronts, at the same
total energy as before. Subwoofers stay out of it, and surround content is not changed.

## Limits

- Tested in simulation only: the gains and the rendered energy are checked by tests, not by
  listening.
- Speaker distance does not change the panning; delays and trims come from
  [calibration](../processing/calibration.md).
- [Binaural rendering](./hrtf.md) goes by the same positions, but its model has no ears: a
  height is not heard as above.
- Stereo zones carry their own fold of the whole layout, with centre, surrounds and heights
  3 dB down.
