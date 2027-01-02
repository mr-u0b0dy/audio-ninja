---
title: Change bass and treble
---

More bass, softer highs, or a curve of your own: turn the sound the way you like it. It works on everything that plays,
on the room's speakers, on headphones and in other rooms.

:::caution[Status: tested in simulation only]
The curves are calculated and checked with test tones. Nobody has judged them by ear yet.
:::

## Turn it up or down

In the app, on a computer or a phone, open **Sound**. Under **Tone** are **Bass** and **Treble**, each from −12 to +12 dB.
You hear a change at once, and it is saved. 3 dB is easy to hear, and 6 dB is a lot.

**Equalizer** opens ten more sliders, from the lowest notes to the highest:

| Slider | What you hear there |
|---|---|
| 31 and 62 Hz | The deepest bass: organ, kick drum, explosions. Small speakers hardly play it |
| 125 and 250 Hz | Bass guitar, the warmth of voices. Too much sounds muddy |
| 500 Hz and 1 kHz | The body of voices and most instruments |
| 2 and 4 kHz | How clear speech is. Too much sounds harsh |
| 8 and 16 kHz | Cymbals, hiss, "air" |

On the command line:

```bash
audio-ninja tone set --bass 4 --treble -2
audio-ninja tone set --band 62=3,1k=-2   # the equalizer: 31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k
audio-ninja tone show
```

## Turn it off

- **For a moment, to compare**: untick **Tone controls on**, or `audio-ninja tone off`. The settings are kept, and moving
  a slider turns them on again.
- **For good**: **Set all to 0**, or `audio-ninja tone flat`. **Reset to defaults** does it too, with the rest of the
  Sound view.

## Tone and room correction

These are two things, and neither changes the other:

- **[Calibration](../room/calibration.md)** corrects what the room does to each speaker, one by one.
- **Tone** is your taste, the same for all speakers, on top of that.

So you can calibrate again without losing your bass, and a new curve doesn't touch the correction. The measuring itself
plays without the tone. To make only the subwoofers louder, use [the bass settings](../room/bass-management.md) instead.

## What to expect

- **Near full volume, a strong boost is held back.** There is no room above full level, so the
  [limiter](processing-order.md#limiter-and-headroom) turns loud moments down, and they can sound squashed. With the
  volume at least as far down as the boost goes up, that doesn't happen: a boost of 6 dB needs a volume of −6 dB or less.
- **A speaker can't play what it isn't built for.** Much more bass makes a small one work hard without getting deeper.
  Give its bass to [a subwoofer](../room/bass-management.md) instead.
- **The listening modes and the loudness stay as they are.** The loudness goes by the title as it was made.

## If something is wrong

- **Nothing changes** → see that **Tone controls on** is ticked. 31 Hz and 16 kHz are hard to hear in most music: try
  **Bass** and **Treble**.
- **Loud bass sounds squashed or pumps** → the limiter is at work → turn the volume down, or the boost.
- **There is no Tone in the Sound view** → the daemon that the app is connected to is older than the app →
  [update it](../get-started/update.md).

## How it works

[What happens to the sound, in order](processing-order.md#tone) says where the tone comes in, and why there.
