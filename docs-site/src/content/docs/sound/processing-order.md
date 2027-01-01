---
title: What happens to the sound, in order
---

Everything that plays takes the same way. Each step can be off, and then changes nothing. Only a microphone or line input
has a step before all of these, which [takes noise out](clean-live-input.md) of it.

1. **[Compression](#compression)**: quiet parts up.
2. **[Loudness](#loudness)**: one loudness for every title.
3. **[The headphone mix](headphone-model.md)**, in Headphones mode.
4. **[Placing](rendering.md)**: each channel to the speakers at its position.
5. **[The limiter](#limiter-and-headroom)**: no speaker gets more than full level.
6. **The volume.** Because it comes this late, it changes neither what the loudness measures nor when the limiter works.
   [Room noise](room-noise.md) adds to it, up to full volume.
7. **[Bass](../room/how-bass-works.md)**: the bass of small speakers and the LFE go to the subwoofers.
8. **EQ, level and delay of each speaker**, from [calibration](../room/calibration.md) or set by hand.

[Another seat](../room/follow-the-listener.md) than the main one changes the room's speakers just before and after
step 7.

The app shows these steps in the **Sound** view, except the volume and the bass, which have their own places.

**Headphones of others and stereo zones** branch off after step 6: they get the volume, the loudness and the
compression, but not the crossovers and corrections that are made for the speakers of the room. The test tone and
calibration skip steps 1 to 7, so the volume doesn't change them. [Anti-noise](anti-noise.md) skips all of them, and plays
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
after that. The measurement starts again with each title.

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
