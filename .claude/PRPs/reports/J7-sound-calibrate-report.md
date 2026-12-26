# Report: J7 Sound + Calibrate views

- **Plan**: [J7-sound-calibrate.plan.md](../plans/completed/J7-sound-calibrate.plan.md)
- **Branch**: `feat/J7-sound-calibrate`
- **Status**: built; tested with the mock daemon and, in WebKitGTK on Linux, with the real daemon
  (null output, a simulated microphone and room). No real microphone or speakers; not opened in the
  packaged desktop app, on macOS, on Windows or on a touch screen

## What was built (`crates/gui/ui/src/`)

- `sound/`: the listening modes, targets and names (`settings.ts`), `useProcessing` (a dragged slider
  sends one request at a time, on top of what the daemon has), the held peak.
- `views/sound/`: listening mode, the five steps, the live peak.
- `calibration/`: whose tone plays, microphone names, the EQ's curve, the plot's scales.
- `views/calibrate/`: steps, microphone and speakers, measuring, review with the response plot.
- `components/Slider.tsx`: a slider whose label says its value.
- `api/client.ts`: `getText`, for answers that are files. `openapi.yaml` had no
  `GET /calibration/export`; it has now. The daemon is unchanged.
- `first-run/ListenStep.tsx`: a link to Calibrate, or skip it, as J8 asked for. `ComingScreen` is gone
  with the last placeholder.
- `test/calibration.ts`: `MockCalibration`, a run that goes on when the test says so.

## Done when (J5 to J8)

| Item | Result |
|---|---|
| Component tests for each state in the mockups | Yes, `views/sound/Sound.test.tsx` and `views/calibrate/Calibrate.test.tsx`: loaded, empty, error, unavailable, measuring, results, applied, stale |
| Copy matches the mockups | Yes, but for the differences below |

## Checked by eye (WebKitGTK, real daemon)

1280, 800 and 390 px wide, light and dark: modes, sliders, a file playing with its peak, and a whole
run on a 7.1 layout with 8 channels: measuring, results, Apply. The routes afterwards had every
speaker on the channel it was measured on, with the delays of the simulated room.

## A fault found in the daemon, not fixed here

`corrected_routes` in `crates/daemon/src/api.rs` (used by `/calibration/apply` and `/export`) wires an
automatic setup in the order of the layout. Since L3 the engine wires by position, so with the 7.1
preset on an 8-channel output, `apply` swaps sides and backs. The app avoids it: it writes down the
routes that play now, then applies, and offers the export only once that is done. The command line and
the previous GUI still have the fault; the calibration page warns about it. The fix is to use
`auto_channels` there. `api.rs` is a shared file, so it needs a change of its own.

The previous GUI also sends a microphone as "Name (type)", which the daemon doesn't find.
`GET /input/devices` should give an id the other calls take; until then the app sends the bare name.

## For later phases

- **N1**: the readout belongs beside the peak in `LivePeak.tsx`, the switch under Loudness.
- **N3**: the meter goes in `Setup.tsx` and `Measuring.tsx`, above the progress; the "Too noisy" stop
  shows in the note a failed run already has.
- **N4**: a section after the steps, as the spec has it.
- **I1**: the choice of head goes under Headphones mode in `SignalChain.tsx`.
- **L7**: the phone is another choice of microphone in `Setup.tsx`.

## Decisions and deviations

- **The steps are in the engine's order** (mix, loudness, spread, output, room correction). The mockup
  says "in order" but has spread and room correction before loudness.
- **A listening mode is a loudness target and a compression preset**, and nothing else changes it.
  Music leaves the sound alone, which is also how the daemon starts. "Clear dialogue" compresses the
  whole mix; there is no lift of the centre speaker yet. Custom can't be chosen, only made.
- **Not shown, because the daemon doesn't have it**: live loudness and gain reduction (only the
  peak), the date of a calibration, a switch for the room correction, distances (L6), the
  microphone's level (N3), a target curve, noise compensation, anti-noise.
- **Headphones mode** says "a simple model of a head"; the mockup says a measured one (I1).
- **No "Skip this speaker" or "Measure again" for one speaker while it runs**: the daemon makes one
  recording of all of them. Speakers are left out before the start instead, and results come at the
  end.
- **The dashed line is the response as measured**, not a target, and the solid one is with the EQ, as
  the spec asks for ("before/after").
- **Changing the IAMF mix loads the file again** at the same place, which is the only way the API has.
  The queue then doesn't go on by itself after that file; the view says so.

## Not tested

A real microphone, speakers or room; an IAMF file with several mixes (only the mock daemon had one).

## Licences of new dependencies

None added.
