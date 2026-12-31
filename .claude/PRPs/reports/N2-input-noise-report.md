# Report: N2 Live-input noise suppression

- **Plan**: [N2-input-noise.plan.md](../plans/completed/N2-input-noise.plan.md)
- **Branch**: `feat/N2-input-noise`
- **Status**: built and tested with recordings only. No real microphone was used

## What was built

- **`crates/core/src/denoise/`**: `Cleaner`, `light.rs` (RNNoise), `strong.rs` (DeepFilterNet 3) and its weights.
- **`LiveInput::set_cleaner`**, and `noise_reduction` in the input's status.
- **`POST /api/v1/input/noise-reduction`**, `noise_reduction` for each input in `GET /input/devices`, `[[inputs]]` in the
  setup file (absent without a setting, so the file's version stays).
- **Reduce background noise** under the input in Sources; a tile in Health; `audio-ninja input noise`.

## "Done when" check

A recorded voice (7 s, LibriVox) and a noise of the same power, `crates/core/tests/denoise_tests.rs`. The number is the
scale-invariant ratio of the voice to everything else:

| Noise | Before | Light | Strong |
|---|---|---|---|
| Calculated fan (low hiss and a 50 Hz hum) | 0.1 dB | 3.6 dB | 7.3 dB |
| Recorded knocks | −0.8 dB | 6.6 dB | 10.1 dB |
| The fan without the voice, after 1 s | | 50 dB quieter | 31 dB quieter |
| The voice without noise | | 11.7 dB | 31.3 dB |

Light changes the phase of a voice, which this measure counts as noise: that is why it can't get past 12 dB.

| | Light | Strong |
|---|---|---|
| Added delay at 48 kHz | 20.0 ms | 40.0 ms |
| One block of 21.3 ms, stereo, one core of a 4-core x86-64 cloud computer | 0.13 ms (0.6 %) | 1.4 ms (6.5 %) |

`cargo bench -p audio-ninja --features denoise -- denoise` measures the last row. A Raspberry Pi wasn't measured.

**The network against its reference**: on the example of the DeepFilterNet repository, whose own test expects 20.01 dB,
`strong.rs` reaches 20.01 dB, and so does a separate version in Python on another inference engine. (That recording may
not be used commercially, so it isn't in our tests.)

## Decisions and deviations

- **Nothing of the network is skipped.** The reference leaves parts out when a frame seems to be only noise or only
  voice. What those parts remember is out of date afterwards, which cost 13 dB on its own example with `tract` 0.23.
- **One network for all channels.** It hears their sum, and its filter is applied to each. That keeps the stereo picture
  and costs half.
- **Strong takes music out** (39 dB quieter for calculated chords), as it learnt that only speech stays. The app and the
  docs say so where it is chosen. Light took 1 dB off the same music.
- **A hum with overtones can stay**: 100 Hz with six overtones passed both. A filter for it would be a feature of its own.
- **Not offered for what the computer plays**, monitors included, though D1 is in the card: it has no background noise.
- **Added latency** is in the input's status. The router lines outputs up with each other; a delay before it is the same
  for all of them.
- **Only the daemon** is built with it. The Android app and the speaker program have no inputs to clean.

## Known limits

- Never tried with a real microphone, sound card or turntable.
- The first half second after turning it on is still noisy, while it learns the noise.

## Licensing

| New | Licence |
|---|---|
| `nnnoiseless` 0.5.2, with the weights of RNNoise | BSD-3-Clause |
| `tract-onnx`, `tract-pulse` 0.23 and what they need | MIT or Apache-2.0, and others on our list |
| Weights of DeepFilterNet 3; `strong.rs` follows its `libDF` | MIT or Apache-2.0 (`crates/core/licenses/deepfilternet.txt`) |
| Test recordings | Public domain, CC0 (`NOTICE`) |

They add 8 MB of weights to the daemon.
