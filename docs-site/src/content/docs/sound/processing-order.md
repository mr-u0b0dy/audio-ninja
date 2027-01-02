---
title: What happens to the sound, in order
---

Everything that plays takes the same way. Each step can be off, and then changes nothing. Only a microphone or line input
has a step before all of these, which [takes noise out](clean-live-input.md) of it.

1. **[Compression](#compression)**: quiet parts up.
2. **[Loudness](#loudness)**: one loudness for every title.
3. **[Tone](#tone)**: your bass, treble and equalizer.
4. **[The headphone mix](headphone-model.md)**, in Headphones mode.
5. **[Placing](rendering.md)**: each channel to the speakers at its position.
6. **[The limiter](#limiter-and-headroom)**: no speaker gets more than full level.
7. **The volume.** Because it comes this late, it doesn't change what the loudness measures. The limiter looks at it only
   when the [tone](#tone) turns something up. [Room noise](room-noise.md) adds to the volume, up to full.
8. **[Bass](../room/how-bass-works.md)**: the bass of small speakers and the LFE go to the subwoofers.
9. **EQ, level and delay of each speaker**, from [calibration](../room/calibration.md) or set by hand.

[Another seat](../room/follow-the-listener.md) than the main one changes the room's speakers just before and after
step 8.

The app shows these steps in the **Sound** view, except the volume and the bass, which have their own places.

**Headphones of others and stereo zones** branch off after step 7: they get the volume, the tone, the loudness and the
compression, but not the crossovers and corrections that are made for the speakers of the room. The test tone and
calibration skip steps 1 to 8, so the volume doesn't change them. [Anti-noise](anti-noise.md) skips all of them, and plays
only while nothing else does.

:::caution[Status: tested in simulation only]
The order and the numbers below are checked by tests with calculated signals.
:::

## Compression

Above a certain level, the sound rises by only 1 dB where it would have risen by 2, 3 or 4: the *ratio*. Then
everything is turned up by what that took off the loudest possible peak. So the loudest moment is as loud as before,
and quiet passages come up by the whole amount: with a ratio of 4:1 from −18 dBFS on, by 18 × (1 − ¼) = 13.5 dB.

It reacts to a peak within 5 to 20 thousandths of a second, so the start of a drum beat keeps its punch, and lets go
within about a tenth of a second. The limiter catches what would be too loud until then. All channels are turned down
together, so nothing moves to a side.

## Loudness

Loudness is measured in LUFS, as [ITU-R BS.1770-4](https://www.itu.int/rec/R-REC-BS.1770) defines it:

- **Weighted like hearing**: high notes count a little more, and the lowest bass less.
- **In blocks of 400 ms.** Blocks below −70 LUFS don't count, and neither do those more than 10 LU below the average
  of the rest. Silence and quiet passages therefore don't pull the result down.
- **By position**: channels at your sides (60° to 120°) count 1.5 dB more. The LFE doesn't count.

The gain is the difference to the target. It follows the measurement quickly for the first three seconds and slowly
after that. The measurement starts again with each title, and the gain glides there from where it is. Between two songs
of the same album that [follow each other in the queue](../listen/queue.md#from-one-song-into-the-next), it goes on
instead, so that they keep the loudness they have to each other.

## Tone

[Bass, treble and the equalizer](tone.md) are filters for the listener's taste. Where they stand in the order matters:

- **After compression and loudness.** Turned-up bass doesn't make the compressor pump. And a title is measured as it was
  made, so moving a slider changes only the notes it is for, and not slowly the level of everything else.
- **Before the headphone mix and the placing.** So the room, headphones of others and stereo zones all get it.
- **Before the limiter**, which catches what a boost makes too loud.
- **Apart from step 9.** Room correction belongs to a speaker and the tone to the listener. They are saved in different
  places, and neither overwrites the other.

**Every channel gets the same filters, the LFE too.** Bass is often shared between the main channels and the LFE, and
comes together again in the subwoofer. Filters on only one of them would shift its waves against the other's, and the two
could cancel each other out.

**Bass** is a low shelf and **Treble** a high shelf: the gain at one end, half of it at 150 Hz or 5 kHz, nothing at the
other end. The equalizer has ten bands, an octave apart and an octave wide. Neighbours overlap, so the gain of each is
worked out from all ten: at each slider's frequency, the sound gets what the slider says. Calculated with a tone through
the filters, in dB:

| | 30 Hz | 50 Hz | 100 Hz | 150 Hz | 300 Hz | 1 kHz | 3 kHz | 5 kHz | 8 kHz | 15 kHz |
|---|---|---|---|---|---|---|---|---|---|---|
| Bass at +6 | 6.0 | 5.9 | 5.0 | 3.0 | 0.4 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |
| Treble at +6 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.7 | 3.0 | 5.3 | 6.0 |

With 60 random curves, the equalizer was within 0.01 dB of its sliders. That is the signal before the speakers; what they
and the room make of it isn't in these numbers.

**Clipping.** A boost would often run into the limiter, which comes before the volume and doesn't know that the sound will
be turned down. So when the tone turns something up, the limiter's ceiling goes up with it, as far as the volume takes
that off again afterwards. At a volume of −20 dB, +12 dB of bass is heard in full. At full volume there is no such room,
and the limiter holds loud bass back. What goes to the speakers stays below the same ceiling either way.

A change takes less than a second, in steps too small to click. With everything at 0, or turned off, the sound passes
unchanged, to the bit.

## Limiter and headroom

The limiter is always on. It looks 3 ms ahead and turns the sound down just before a peak would pass the ceiling, then
lets go again within a few tenths of a second. That is slow enough not to bend the wave of a low note. The ceiling is
3 dB below full level. You can move it with **Headroom** in the Sound view, or:

```bash
audio-ninja processing set --headroom 6   # 0.1 to 20
```

More headroom leaves more space for what comes after: EQ and bass. Less headroom lets loud titles be louder.

Each speaker is limited by itself, so a loud one leaves the others alone. [Stereo zones](../speakers/stereo-zones.md) have
a limiter of their own, because their mix of all speakers can be louder than any of them.
