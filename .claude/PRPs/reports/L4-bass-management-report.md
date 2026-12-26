# Report: L4 Bass management

- **Plan**: [L4-bass-management.plan.md](../plans/completed/L4-bass-management.plan.md)
- **Branch**: `feat/L4-bass-management`
- **Status**: built and tested in simulation only (computed signals, null outputs, loopback network
  speakers). No subwoofer was connected and nobody has listened to it.

## What was built

- `crates/core/src/bass.rs` (new): settings, plan, the crossovers and the subwoofer mix.
- `dsp.rs`: Butterworth low- and high-pass biquads. `listener.rs`: its limiter is shared.
- `spatial.rs`: `lfe_gains` shares one LFE as `1/n` instead of `1/√n`.
- Engine: `sink_fold` now folds onto the reached speakers in layout order, bass management follows,
  then the wiring. `EngineSnapshot::bass`: settings, `plays_on`, `crossed_over`.
- `GET`/`POST /api/v1/bass`, `bass` in the `config` event, `[bass]` in the setup file.
- CLI: `bass show`, `bass set`. App: a Bass section for the selected speaker in the layout editor.
- Docs: new page `processing/bass_management.md`, API reference, OpenAPI, and the pages that touch it.

## "Done when" check

| Item | Evidence |
|---|---|
| Sums flat at the crossover (±0.5 dB) | `bass_tests::test_crossover_sums_flat`: within 0.05 dB from 20 Hz to 10 kHz, for 40, 80, 120 and 250 Hz at 44.1, 48 and 192 kHz |
| LFE gain | `test_lfe_gain`; through the engine, `test_lfe_plays_10_db_up_with_a_layout` |
| Up to 4 subwoofers | `test_subwoofers_share_the_bass`: 1 to 4, with any number of them wired |
| No allocation | `bass_alloc_tests` counts none |
| Cost per block | below |

`cargo bench -p audio-ninja --bench main_benchmarks -- bass_`, one core of a cloud x86-64 machine, a
block of 1024 frames (21.3 ms at 48 kHz) of 7.2.4:

| Speakers | Time per block | Share of a core |
|---|---|---|
| all large | 1.9 µs | 0.01 % |
| all small | 49 µs | 0.23 % |

## Decisions and deviations

- **After the bed forks** (see the plan). Headphones, stereo mixes and stereo zones sound as before.
- **Every speaker is large by default.** The layout doesn't say what a speaker can play, and small by
  default would change every existing room.
- **+10 dB is the default as the card says**, and changes existing setups with a subwoofer. An AV
  receiver adds it too: with one, it has to be set to 0. The changelog and the guide say so. There is no
  reliable way to tell a receiver from another HDMI device.
- **Without a layout nothing is managed**: what is connected is unknown, and often a receiver.
- **Per-sub level and delay are the route's trim and delay**, not a second pair of numbers. Calibration
  already writes them. Automatic wiring has none; applying a calibration makes routes.
- **Rooms without a subwoofer** play the LFE on the large fronts, which L3 dropped. Small ones are
  spared it.
- **`1/n` between subwoofers**: the same low signal from several adds up in amplitude. L3 used `1/√n`.
- **No hard limit of four**: more subwoofers work the same way. Tests cover one to four.
- **Subwoofers have their own limiter**, so that loud effects don't pull the whole mix down.
- **Settings by speaker id, not in the layout**: exports don't carry them.
- **The app's panel applies at once** instead of with "Save layout", for the same reason.
- **Health view**: J8 hasn't built it. Subwoofer levels are in `speaker_levels` (meters, room plan,
  `levels`), and per subwoofer in `GET /bass`.

## For later phases

- **J8**: `GET /bass` has a level for each subwoofer.
- **N4**: `EngineSnapshot::bass.plays_on` says which speakers play bass now.
- **B3**: the bed's LFE channels are raw; their gain comes later. A renderer that makes its own bed puts
  the LFE on the subwoofers' channels, or without one on the channel after the last speaker.

## Known limits

- A network subwoofer that joins or leaves without wiring moves the bass from one block to the next,
  without a glide.
- The CamillaDSP export has no crossovers.
- No extra low-pass on the LFE.

## Licensing

No new dependencies.

## Needs a human

- Listen, with a real subwoofer: the level after calibration, and the crossover with small speakers.
