# Plan: N2 Live-input noise suppression

- **Card**: N2 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/N2-input-noise`

## Steps

1. `denoise/` in the core, behind the feature `denoise`: RNNoise through `nnnoiseless`, and DeepFilterNet 3 on `tract`.
2. A `Cleaner` that fits them to any block and any sample rate, with a constant delay of at most 20 and 40 ms.
3. `LiveInput` owns it: a change while playing is a crossfade, a pause forgets what it held, and the status says what it
   costs.
4. The daemon keeps the setting by the input's name: `POST /input/noise-reduction`. Never for receivers, monitors or
   what the computer plays.
5. Under the input in Sources, a tile in Health, `audio-ninja input noise`.
6. Tests on a recorded voice with recorded and calculated noise. Benchmark. Docs.

## Not in N2

The room's noise (N1). Hum filters. Echo: a microphone that hears the speakers still howls.
