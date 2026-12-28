# Report: N3 Calibration noise rejection

- **Plan**: [N3-calibration-noise.plan.md](../plans/completed/N3-calibration-noise.plan.md)
- **Branch**: `feat/N3-calibration-noise`
- **Status**: built and tested in simulation only (computed rooms, noises and microphones). No real
  microphone, speaker or room was used.

## What was built

- **Core `calibration.rs`**: `SweepSequence::repeated` (quiet before each speaker, several sweeps),
  `SequenceAnalyzer` (analyses speaker by speaker while the recording runs), `MeasureError` (the plain
  messages), signal-to-noise ratio by band. `analyze_sequence` is still there, on top of it.
- **`Recorder::read_from`**: read a recording while it goes on.
- **Daemon**: `repeats`; `step`, `sweep`, `mic`, `request` and `louder_db` in the status; `bands` and
  `sweeps_used` per result. A run that doesn't fit in the 10 minutes a recorder keeps is refused.
- **App**: microphone meter with the room's noise, "Measure louder", number of repeats, tones left out.
  After a run the setup keeps what it was started with.
- **CLI**: `--repeats`, the room's noise, the louder hint, sweeps left out.

## "Done when" check

`crates/core/tests/calibration_noise_tests.rs`, with three speakers, one of them with a room mode:

| Case | Result |
|---|---|
| Steady hiss | delays within 0.05 ms, levels within 0.7 dB, the mode found; three sweeps gain 3–7 dB (4.8 in theory) |
| A slam in one sweep of two speakers | both sweeps left out, same tolerances |
| A slam while listening to the room | ignored |
| A slam in the last check | a warning; the drift comes from the repeats |
| Slams in two of three sweeps | stops: "noises came and went" |
| A fan | stops: "too noisy below 200 Hz"; passes with louder sweeps |
| A fan that starts after the quiet | stops: "noises came and went" |
| A small speaker in a room that rumbles | passes, no false EQ |
| A speaker that is off | stops: "barely above the noise" |

Over HTTP with null outputs (`crates/daemon/tests/calibration_tests.rs`): the run stops after the first
speaker, offers a louder level, and the same request passes when loud enough.

## Decisions and deviations

- **What the ratio compares**: the speaker's level in its own level band with the largest error the noise
  makes anywhere in the band. Comparing with what the speaker plays in the same band would fail every small
  speaker in the deep bass, where noise does no harm unless it looks like a room peak.
- **15 dB** in the bands the corrections use (up to 2 kHz, or 200 Hz for the LFE). Higher bands are
  reported only.
- **Louder is an offer**, up to 6 dB, limited by the existing −3 dBFS and by 1 dB of headroom at the
  microphone. The daemon never raises the level by itself.
- **A speaker that is off stops the run.** It used to be a warning, and the other speakers would have been
  turned down to its level.
- **The meter shows while measuring**, not before Start: opening the view shouldn't open the microphone.
- **One last sweep of the first speaker**, not three: with repeats it is no longer needed for the clocks,
  only to see that nothing moved.

## Known limits

- With one or two sweeps a sudden noise can't be told apart; the docs say so.
- A run takes about three times as long as before by default.
- Sound that repeats exactly with the sweeps would count as the speaker's.

## Licensing

No new dependencies.

## Needs a human

- G3: a real room with a fan, a door and a measurement microphone; whether 15 dB and 6 dB are the right
  numbers there.
