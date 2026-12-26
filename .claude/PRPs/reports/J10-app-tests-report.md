# Report: J10 Accessibility pass, end-to-end and visual tests

- **Plan**: [J10-app-tests.plan.md](../plans/completed/J10-app-tests.plan.md)
- **Branch**: `feat/J10-app-tests`
- **Status**: done; runs in CI on Linux with a null output, a simulated microphone and Chromium

## Done when

| Item | Result |
|---|---|
| Suite runs in CI on Linux | Yes, the job App End to End, needed by `CI passed`. About 2 minutes, beside the other jobs |
| No axe violation at "serious" or above | Yes: every screen on a phone and a desktop, light and dark, and Calibrate while measuring and with its result |

## What it found in the app

The app worked in a real browser on the first run: loading, pairing, live events, playing, dragging,
downloads and the content security policy.

- **Accessible names without the visible text** (axe `label-content-name-mismatch`, serious), so voice
  control could miss them: speakers on the room plan and in the layout editor, rows of the phone's speaker
  list, rows of Sources. "Play all" was called "Play everything in …". Fixed.
- **Health on a tablet** broke "Ready" and "Details" in the middle of the word. Fixed.

## Decisions

- **The real daemon, not the mock**: the unit tests have the mock. Each test starts its own with an empty setup.
- **`--simulated-mic`**: a hidden flag, because a test can't put a recorder into the finished program. It
  warns in the log that its corrections are made up. The list of inputs is the one answer the tests fake.
- **Pictures come from CI**: a cloud agent has no such browser, and artifacts can't be downloaded everywhere.
  The log carries them (`scripts/screenshots.mjs`).
- **One browser**: Chromium. WebKit (the desktop app on macOS and Linux) and Firefox would each add a run.

## Not covered

- Firefox, Safari/WebKit, the desktop window (Tauri), a real phone, a screen reader.
- Real outputs, microphones, network speakers, receivers, radio, uploads from another device, zones.
- axe on the tablet's width (its screens are the desktop's with a narrower rail), and what opens on a press
  apart from a library folder and a selected speaker.
- Pictures show the light theme and the top of each screen.

## Licences of new dependencies

Development only, none of it ships: `@playwright/test`, `playwright`, `playwright-core` (Apache-2.0),
`@axe-core/playwright`, `axe-core` (MPL-2.0).
