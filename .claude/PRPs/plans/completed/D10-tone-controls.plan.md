# Plan: D10 bass, treble and an equalizer

- **Card**: D10 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/D10-tone-controls`

## Design

- **A part of the processing settings** (`tone`), not of the routes, where calibration writes. So neither can overwrite
  the other, and the events, the setup file and older clients work as they are. Setup files without it are flat.
- **Where**: after compression and loudness, before the headphone mix and the placing.
  - Later than the placing would work too, with more channels to filter. After the limiter, a boost could clip.
  - After the volume, zones and headphones of others would miss it.
  - Before the loudness, the normalizer would work against the listener, slowly.
- **The same filters on every channel, the LFE too**, because bass management adds the main channels' bass to the LFE, and
  a filter shifts phase.
- **Filters**: RBJ shelves at 150 Hz and 5 kHz, ten peaking bands an octave apart. The bands' gains are worked out
  together, so that the curve goes through the sliders.
- **Clipping**: the limiter comes before the volume. Turning everything down by the boost would make the top of the volume
  slider useless, or the music quieter with each slider. Instead the limiter's ceiling goes up by the boost, as far as the
  volume takes it off again. Without a boost nothing changes.
- **Changes glide** at 60 dB a second, in steps of 16 frames.

## Steps

1. Core: shelves, `tone.rs`, the renderer, the limiter's allowance.
2. Daemon: the setting, its limits, the volume for the renderer.
3. `audio-ninja tone show|set|on|off|flat`.
4. The app: a Tone section in Sound, and a step in the chain.
5. Measure the curves and the processor time.
6. Docs, changelog, roadmap, report.
