---
title: Loudness and ITU-R BS.1770
---

Audio Ninja measures loudness as ITU-R BS.1770-4 defines it, and can bring playback
to a target loudness.

## What is loudness?

Loudness is measured in **LUFS** (Loudness Units relative to Full Scale). The signal
is K-weighted, which boosts high frequencies a little for the head and cuts the
lowest bass, then averaged in 400 ms blocks. Surround channels count 1.5 dB more,
and the LFE does not count. Blocks quieter than −70 LUFS are ignored, as are blocks
more than 10 LU below the average of the rest. Silence and quiet passages therefore
do not drag the result down.

## Measuring a file

```bash
audio-ninja loudness song.flac --target streaming_music
```

```text
song.flac (44100 Hz, 2 ch, 214.3 s)
Integrated:     -9.8 LUFS
Loudest 400 ms: -6.1 LUFS
Sample peak:    -0.1 dBFS
Gain to -14.0 LUFS: -4.2 dB
```

This works without the daemon. `--json` prints the same figures as JSON.

## Normalizing playback

```bash
audio-ninja processing set --loudness streaming_music   # or television, -18, off
```

| Target | LUFS | Use |
|--------|------|-----|
| `television` | −23 | Broadcast (EBU R 128) |
| `streaming_music` | −14 | Music streaming services |
| `film_theatrical` | −27 | Cinema mixes |
| `film_home` | −20 | Home film |

The daemon measures each file as it plays and sets the gain that brings it to the
target:

- The gain follows the measurement quickly for the first few seconds, then slowly.
  It settles on one value for the track instead of riding the music's dynamics, so
  quiet passages stay quiet.
- Silence does not move the gain.
- The gain is held between −24 dB and +12 dB. The limiter (`--headroom`) catches
  peaks a boost pushes too high.

The measurement starts again for each file. The first second or two of a track
can be louder or quieter than the rest while the gain settles. An IAMF file usually
states its loudness; then the gain is right from the start and nothing is measured,
unless a compression preset is on, which changes the loudness.

Channels count as BS.1770-4 says: those at your sides (60° to 120°) 1.5 dB more, the LFE
not at all.

## See also

- [DRC (Dynamic Range Control)](drc.md)
- [Configuration Guide](../reference/configuration.md)
