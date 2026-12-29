---
title: Dynamic Range Control (DRC)
---

DRC narrows the gap between loud and quiet passages. It is useful at night, or
for film dialogue that is hard to hear under the effects.

## How it works

DRC is a peak compressor. Every channel shares one detector, so all channels get
the same gain and the stereo or surround image does not shift. Above the threshold,
the level rises by only 1 dB for every *ratio* dB of input. The compressor reacts
to peaks at once and recovers over the release time.

Make-up gain then adds back what the compressor takes off a full-scale peak:
`−threshold × (1 − 1/ratio)`. A full-scale peak still plays at full scale, and quiet
passages are lifted by the make-up gain. For example, a 4:1 ratio with a −20 dB
threshold lifts quiet audio by 15 dB.

## Presets

| Preset | Ratio | Threshold | Release | Make-up |
|---|---|---|---|---|
| `speech` | 3:1 | −16 dB | 80 ms | +10.7 dB |
| `music` | 4:1 | −18 dB | 100 ms | +13.5 dB |
| `cinema` | 2:1 | −14 dB | 150 ms | +7 dB |

## Turning it on

```bash
audio-ninja processing set --drc music
audio-ninja processing set --drc off
audio-ninja processing show
```

The setting applies to playback straight away and is saved with the rest of the
setup. The same settings are at `GET`/`POST /api/v1/processing`. The limiter that
follows (`--headroom`) still catches anything above its ceiling.

## See also

- [Loudness Normalization](loudness.md)
- [Configuration Guide](../reference/configuration.md)
