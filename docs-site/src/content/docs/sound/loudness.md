---
title: Play everything equally loud
---

One song is quiet, the next one is loud, and you reach for the volume. Audio Ninja can measure how loud each title is and
bring them all to the same loudness.

:::caution[Status: tested in simulation only]
Checked with test signals and calculated loudness, not by ear. One fault is known: **a change of the volume makes the sound
jump** for a few seconds. See [If something is wrong](#if-something-is-wrong).
:::

## Turn it on

In the app, open **Sound** and tick **Same loudness for every title**. **Target** says how loud, from −31 to −10 LUFS.
Closer to 0 is louder. The listening modes Movie, Night and Clear dialogue turn it on too, at −23 LUFS.

On the command line:

```bash
audio-ninja processing set --loudness streaming_music   # a name from the table
audio-ninja processing set --loudness -18               # or a number, −40 to 0
audio-ninja processing set --loudness off
```

| Name | LUFS | Meant for |
|---|---|---|
| `television` | −23 | Broadcast (EBU R 128) |
| `streaming_music` | −14 | Music, as streaming services do |
| `film_theatrical` | −27 | Films at cinema level |
| `film_home` | −20 | Films at home |

A lower target sounds quieter, so turn the volume up to match. It also leaves more room for loud moments.

## What you will hear

- **The gain settles in the first seconds** of a title, because it is measured while it plays. The first second or two can
  be louder or quieter than the rest.
- **Quiet passages stay quiet.** The gain settles on one value for the title and doesn't follow the music.
- **An IAMF file is right from the start** if it says how loud it is. With [compression](drc.md) on, it is measured like
  the others.
- **Very quiet titles stay a little quieter**: it turns up by at most 12 dB, and down by at most 24 dB.

## Measuring a file

To see how loud a file is, you don't need the daemon:

```bash
audio-ninja loudness song.wav --target streaming_music
```

```text
song.wav (48000 Hz, 2 ch, 20.0 s)
Integrated:     -12.8 LUFS
Loudest 400 ms: -12.8 LUFS
Sample peak:    -12.0 dBFS
Gain to -14.0 LUFS: -1.2 dB
```

`--json` prints the first four as JSON.

## Check it worked

```bash
audio-ninja processing show
```

The first line names the target. Then play a quiet and a loud title one after the other: after the first seconds, both are
about as loud.

## If something is wrong

- **The sound jumps when you change the volume**, up to as much as the gain, and settles again in a few seconds → a known
  fault: any change of the volume or in the Sound view starts the measurement again → set the volume before you play, or
  turn this setting off.
- **A title is still too quiet** → it would need more than 12 dB → raise the target, or [make quiet parts louder](drc.md).
- **Loud titles sound squashed** → the target is so high that the [limiter](processing-order.md#limiter-and-headroom) works
  all the time → lower it, and turn the volume up instead.

## How it works

[What happens to the sound, in order](processing-order.md#loudness) says how loudness is measured.
