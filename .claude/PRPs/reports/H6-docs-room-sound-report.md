# Report: H6 docs, "Your room" and "Sound"

- **Scope**: two of H6's sections: `room/` (PR 112) and `sound/`. The H6 row stays open until the other sections are in.
- **Status**: rewritten and checked against the code. Commands were run on a debug build of main at dedbd24, with
  `--output null --no-config`, calibration with `--simulated-mic`.

## Pages

| Before | Now |
|---|---|
| `room/calibration` | How-to, and `room/how-calibration-works` |
| `room/bass-management` | How-to, and `room/how-bass-works` |
| `room/saved-layouts` | How-to, and `room/layout-file` (reference) |
| `sound/loudness`, `sound/drc`, `sound/headphones` | How-to each; the explanations are in `sound/processing-order` and `sound/headphone-model` |
| `sound/rendering`, `sound/comparison` | `sound/rendering`: what the player really does |
| `sound/vbap`, `sound/hoa` | `sound/library`, with examples that compile and run |

## Faults found in the code (not fixed here)

| Fault | Where | Seen |
|---|---|---|
| With loudness on, any change of the processing settings, the volume included, starts the loudness gain again at 0 dB | `ProcessingConfig::apply` makes a new `LoudnessNormalizer` each time | A −14 dB gain: `volume -1` made the sound 13 dB louder, back after about 2 s |
| While one channel is limited, the others start each block at its gain and recover in about 4 ms | `HeadroomManager::apply_limiting` keeps one gain for all channels and works on them one after the other | A steady 0.1 in the second channel reads 0.071 at the start of every block of 1024 |
| 6.1 in Headphones mode plays from straight ahead, the LFE too | `hrtf::virtual_speakers` has no 7 channels, but `render.rs` takes 7 for a usual count | Only the left channel playing: both ears equal |
| `POST /layout` works while a calibration runs, and the run then fails with "barely above the noise" | `api::set_layout`; activating a saved layout is refused | `layout set stereo` during a run |
| Ambisonics decoder: ready-made layouts have left and right swapped; second and third order are wrong | `hoa.rs`, library only | Source on the left: front right 0.21, front left 0.02 |
| VBAP: silence in stereo and above ear level in 5.1, and the first triangle instead of the smallest | `vbap.rs`, library only | `crates/core/examples/README.md` has such an example |
| The command line panics when its output is closed | `println!` | `audio-ninja layout presets \| head` |
| The attack times of the compression presets are never used | `DynamicRangeControl::process` | |
| The test tone is 1 kHz for subwoofers too | `audio_engine` | |

The first three are named on the pages for the people they affect. Take the notes out when they are fixed.

## Not checked

- Real speakers, a real microphone, CamillaDSP: nobody has tried them yet.
- The app's steps were checked against its source and the pictures of its tests, not by clicking.
