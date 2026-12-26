# Report: J8 Health, Settings, First run

- **Plan**: [J8-health-settings-first-run.plan.md](../plans/completed/J8-health-settings-first-run.plan.md)
- **Branch**: `feat/J8-health-settings-first-run`
- **Status**: built; tested with the mock daemon and, in the desktop window on Linux (Xvfb, Vite's
  dev server), with the real daemon (null outputs, an HTTP stream zone, `audio-ninja-speaker` as room
  speakers and as headphones). Not opened on macOS, Windows or a phone; no real speakers

## What was built

- **Daemon**: `GET /sinks/active`: `active` and `listeners` of `GET /sinks` without looking for
  devices, which `GET /sinks` does each time. Additive, with a test, OpenAPI and reference.
- **Health** (`views/health/`): `health.ts` makes the rows, the summary and the totals from J6's
  wiring, the counters, the zones and the listeners. `HealthRows.tsx`: a table, or a list on a phone,
  with details per row. `report.ts`: the diagnostics report.
- **Settings** (`views/settings/`): `AccessSection` (the code), `OutputsSection`, `ReceiversSection`,
  `LibrarySection`, `SetupSection`, `AboutSection`, and `parts.tsx` (`Section`, `Switch`, `CopyCode`).
- **First setup** (`first-run/`, `#/first-run`): four steps around J3's pairing form, J4's plan and
  J6's words. `choices.ts` fits presets to outputs and makes the routes.

## Done when (J5 to J8)

| Item | Result |
|---|---|
| Component tests for each state in the mockups | Yes: `Health.test.tsx`, `Settings.test.tsx`, `FirstRun.test.tsx`, `App.test.tsx`: loaded, empty, error, unavailable, phone |
| Copy matches the mockups | Yes, but for the differences below |

## Checked by eye (desktop window, real daemon)

1280, 800 and 390 px, light and dark: the whole first setup, starting before the daemon did; a 5.1
preset on an 8-channel output; two network speakers swapped; an output that isn't there, speakers
without one, a zone and headphones in Health; a new code, a receiver and a music folder in Settings;
the report saved and searched for private data.

## Not shown, because nothing measures or offers it

- **Network traffic and lost packets** (mockup): `GET /stats/network` is an estimate from the number
  of speakers, and its packet counts are always 0. `GET /stats/sync` is as old. Neither is used.
- **Sync error of network speakers** (mockup: 0.8 ms for a Snapcast client): the daemon's number for
  them only says that it sends on time. Speakers would have to report theirs.
- **"Dropouts, last hour"**: the counters start when an output opens, so that is what it says.
- **CPU and memory** off Linux: the daemon answers zeros there; the view says it isn't measured.
- **Batteries** (C12), **CPU per feature** (N2), **QR code** (K2), **Home Assistant** (E1),
  **updates and licences** (A6), **import and export of the setup**: no backend.

## Decisions and deviations

- **"Allow control from this network" is a sentence, not a switch**: only a start option or the setup
  file changes it. The view says what holds and how to change it.
- **The code** is the 64-character API token. The API doesn't give it out, so the view shows it only
  if this device has it, or right after making a new one.
- **Theme** keeps J3's "Light, Dark, System" (spec) and not "Match system" (mockup).
- **Outputs, receivers and the music library** have no mockup in Settings: the spec and D7 ask for
  them. Folders are typed; a folder dialog on the desktop could come later.
- **Receivers have a switch in Sources (J5) too**, with the same words. Name, port and the takeover
  rule are only in Settings.
- **The first setup opens only from the home view**, so a link to another view still works, and it can
  be skipped, which the mockup doesn't show.
- **8 channels suggest 5.1**, as in the mockup: such an output is most often a receiver.
- **An output that is stereo until asked for more** gets routes for the layout, because automatic
  wiring opens an output only with its default channels.
- **Calibrate or skip**: the screen is J7, so "Hear it" says that measuring comes later, under
  Calibrate, and leads nowhere yet.
- **No polling** is J2's rule for screens; Health is the exception, for counters no event carries.

## For later phases

- **J7**: put a link to `#/calibrate` under "Fine-tune it later" in `first-run/ListenStep.tsx`, with the
  mockup's choice to skip.
- **C12**: batteries go in `HealthRow` and in the summary's kinds (`TROUBLES`).
- **N2**: CPU per feature goes next to the daemon's numbers.
- **E1, A6**: a file each in `views/settings/`.
- **J9**: in the web UI "Nothing answers on this computer" must not show: the page came from a daemon.
- **J10**: the first setup needs a daemon without a layout (`--config` with a new file).

- **Deleting one sent file** (from J5's list) isn't in Settings: they are deleted by themselves, and
  `audio-ninja library delete` removes one now.

## Licences of new dependencies

None added.
