# Plan: J7 Sound + Calibrate views

- **Card**: J7 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J7-sound-calibrate`
- **Builds on**: J2 (store), J3 (shell), J6 (wiring), L3 (`spread`), B3 (IAMF mixes), the
  calibration engine and its API

## Goal

Set how things sound, and measure and correct the room, in the new app.

## Steps

1. **Claim**: J7 row `in-progress` with the branch, first commit.
2. **Sound settings** (`src/sound/`, no React): the listening modes, the loudness target as a
   number, which speakers are corrected, the names of IAMF mixes, the peak.
3. **Calibration** (`src/calibration/`, no React): the step a run is at, microphones, what an EQ does to
   a response, the routes to write down before a correction is applied.
4. **Sound view** (`src/views/sound/`): modes, the five steps in the engine's order, the live peak.
5. **Calibrate view** (`src/views/calibrate/`): microphone, measuring, review, apply or export.
6. **API**: `/calibration/export` is missing from `openapi.yaml`; add it, and text answers to the client.
7. **Tests first** for 2 and 3; component tests for each state: loaded, empty, error, unavailable.
8. **Look at it** in WebKitGTK at three widths and both themes, against a real daemon.
9. **Docs**: GUI quick reference, calibration page, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Not in scope

Noise compensation (N1), the microphone's level and noise floor (N3), anti-noise (N4), measured
head models (I1), distances (L6) and the phone's microphone (L7): nothing is shown for them until
their backend is there.
