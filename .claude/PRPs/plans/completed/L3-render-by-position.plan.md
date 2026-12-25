# Plan: L3 Render content by position

Card: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase L3. Branch `feat/L3-render-by-position`.

## Goal

Any content layout plays correctly on any room layout: channels go where they belong in
the room, not to the speaker that happens to have the same index.

## Today

`meter::fit_channels` maps by channel count and index: a 7.1 file (WAVE order: backs before
sides) on the 7.1 preset (sides before rears) swaps sides and rears, 7.1.4 on 5.1.2 loses
channels, and a custom layout gets whatever its order says. `mapping::downmix_channels` /
`upmix_channels` are used by tests only.

## Steps

1. **What each content channel is** (`MediaInfo.channel_labels`, BS.2051 labels in channel
   order): from symphonia's channel mask (WAV mask, FLAC, Vorbis, Opus, ALAC, MP3, AAC), from
   the IAMF decode layout (B2), else from the channel count (live inputs, masks that are only
   "the lowest N bits"). A 24-channel file without a usable mask is 22.2 in the BS.2051
   system H order. Unknown counts have no labels and are copied by index.
2. **Position renderer** (new `crates/core/src/spatial.rs`): `PositionMap::new(content, room,
   spread)` gives a gain matrix:
   - same label → straight there; a speaker close enough → straight there; otherwise 2D VBAP
     between the neighbours in the same height layer; across a gap no pair can cover (behind a
     stereo pair) → the nearer edge;
   - a missing height layer folds down to ear level at the same azimuth; bottom folds up;
     straight above spreads over the upper layer;
   - every main channel keeps its energy (Σg² = 1).
3. **LFE until L4**: `lfe_gains()` is separate from the main panning: one LFE plays on every
   subwoofer, two go to the sub with their label, and without a subwoofer the LFE is dropped
   (as the BS.775 fold-down did). No +10 dB, no crossover: L4 replaces this one function.
4. **22.2 until L2**: only the *content* side needs 22.2 (a label list in `spatial.rs`); no
   22.2 room preset is added, L2 owns it.
5. **Spread**: `processing.spread` = `front` (default, as today) or `fill` (stereo and mono
   also play on the surrounds and heights, same total energy). Additive in the setup file;
   old files load unchanged (test). CLI `processing set --spread`.
6. **Engine**: the map runs inside `ReferenceRenderer`, after loudness/DRC and before the
   limiter, so the limiter protects what the speakers actually get. Its output is the bed
   (one channel per layout speaker); auto routing without a layout uses the standard layout
   for the sink's channel count, and with one puts each speaker on its own channel of the
   device (WAVE order), so a 7.1 device keeps its backs and sides. Map changes ramp over one
   block.
7. **Remove** `downmix_channels`, `upmix_channels`, `fit_channels`.

## Decisions

- **No HOA for dense layouts**: content channels are fixed points; in a dense layout VBAP
  already lands on (or between) the nearest speakers, while an HOA decode would smear each
  channel over many. HOA stays for scene-based content (B3).
- **Energy, not BS.775 levels**: the card asks for energy preservation, so surrounds folded
  into stereo keep full level instead of −3 dB. Stereo zones (A5) keep their own fold.

## Tests first

Core: 7.1 → 5.1.2, 22.2 → 7.1.4, 5.1 → 2.0, 2.0 → 9.1.6 (energy; matching positions
untouched), left/right symmetry over every preset pair, label detection per format, LFE rules,
custom rooms. Daemon: a 7.1 file reaches the right speakers through the engine; spread; old
setup file.
