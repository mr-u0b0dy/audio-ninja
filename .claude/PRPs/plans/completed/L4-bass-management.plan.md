# Plan: L4 Bass management

## Summary
Bass below a crossover goes from small speakers to up to four subwoofers, together with the LFE
channel at its own gain. Rooms without a subwoofer play both on their large front speakers.

## User Story
As someone with small speakers and one or more subwoofers, I want the deep bass to go where it can be
played, so that films and music sound full without straining the small speakers.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: L4
- **Branch**: `feat/L4-bass-management`
- **Builds on**: L1 (kinds, ids), L3 (the bed, `lfe_gains`), C11 (listeners fed from the bed), J6 (editor)
- **Used by**: L6, L9 (subwoofer distances), N4 (which speakers are subwoofers), J8 (Health)

## Where the crossover sits
Everybody is fed from the *bed*: one channel per layout speaker. Crossing over there would take the
bass out of stereo zones, stereo mixes and headphones, which leave the subwoofers' channels out. So:

```text
renderer → volume → bed ─┬─ stereo zones, stereo and headphone listeners   (full range)
                         └─ [fold onto what the auto sink reaches] → bass → router / auto sink /
                                                                            channel: listeners
```

- After the volume, so that the +10 dB has room before it meets the subwoofers' limiter.
- After the fold, so that a surround folded onto a small front is crossed over with it.
- Before the router, so that a subwoofer's trim, delay and EQ are its level and delay.
- Test tone, calibration sweeps, the headphone render and rooms without a layout go past it.

## Design
- `crates/core/src/bass.rs`: `BassSettings` (per speaker id: size, crossover; LFE gain), `BassPlan`
  (what happens to each channel; equal plans sound the same), `BassManager` (runs it, no allocation),
  `BassStage` (changes while playing: glide, or carry on when only the channels moved).
- Bass goes to the subwoofers that have an output, `1/n` each. None: the large front speakers. None of
  those: speakers keep their bass and the LFE is dropped.
- A room without a subwoofer gets one more bed channel for the LFE.
- Settings by speaker id, like routes, in an optional `[bass]` section. No version bump.
- `GET`/`POST /api/v1/bass`, `audio-ninja bass`, a Bass section in the editor's `SpeakerPanel`.

## Defaults
Every speaker is large, so nobody's main speakers change. The LFE gain is +10 dB, as the card says.

## Done when (card)
- Tests verify that the crossover sums flat at the crossover frequency (±0.5 dB), and the LFE gain.
- A benchmark shows the cost per block.
