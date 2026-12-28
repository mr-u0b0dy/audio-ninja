# Plan: N3 Calibration noise rejection

- **Card**: N3 in `prds/v0.2-platform-roadmap.prd.md` (track Noise)
- **Branch**: `feat/N3-calibration-noise`
- **Builds on**: the calibration engine, J7 (Calibrate view), J10 (app tests)

## Goal

Calibration gives trustworthy results in real homes, or says clearly why it can't.

## Design

**One recording, as now.** For each speaker: 2 s of quiet, then N sweeps (default 3), each with its
second of decay. The first speaker plays once more at the end. Only the plan of starts changes.

**What counts as noise.** The room's noise goes through the same division by the sweep as the
recording, and the same 300 ms window. That gives the error it leaves in the measured response, in
the response's own units. The signal-to-noise ratio of a band is the speaker's level over the
largest such error in the band. A small speaker that plays no deep bass therefore isn't "too noisy" there
until the noise could be mistaken for a room peak. The noise window is cut in four and the median taken,
so a click in it doesn't count.

**Averaging.** Sweeps of one speaker are lined up by cross-correlation (which also gives the clock
drift), and every pair is compared. The difference between two sweeps is noise. The pair that agrees
best is kept, and every other sweep that agrees about as well; the others are dropped (a door slam). The
kept ones are averaged as impulse responses, which lowers steady noise by 10·log10(N) dB.

**Stopping.** After averaging, the bands the corrections use (20 Hz–2 kHz, or 20–200 Hz for the LFE)
need 15 dB, which keeps the reading within about 1.5 dB. The run stops after the first speaker that
doesn't get there, not at the end.

**Louder.** The failed run offers a level 6 dB up, never above the existing limit of −3 dBFS and
never so loud that the microphone would overload. It is only an offer: someone has to press it.

## Steps

1. Core (`calibration.rs`): sequence with noise windows and repeats, analysis speaker by speaker.
   Simulated tests with steady noise, a hum, a slam, both together, and a dead speaker.
2. `Recorder::read_from`: read a recording while it runs.
3. Daemon: `repeats`, stop early, `step`, live `mic` level and noise floor, `louder_db`.
4. App: noise meter while measuring, "Measure louder", number of repeats, tones left out.
5. CLI: `--repeats`, what it is doing, the louder hint.
6. Docs, API reference, OpenAPI and types, changelog, PRD row, report.

## Not in scope

Several microphone positions, noise compensation (N1), real rooms (G3).
