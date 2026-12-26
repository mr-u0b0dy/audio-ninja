# Plan: J10 Accessibility pass, end-to-end and visual tests

**Card**: J10 in the [v0.2 roadmap](../../prds/v0.2-platform-roadmap.prd.md).

1. **Harness** (`crates/gui/ui/e2e/daemon.ts`): each test starts the real daemon with a null output and an
   empty setup, and opens the app the daemon serves. A browser error of any kind fails the test.
2. **Simulated microphone**: a hidden daemon flag `--simulated-mic` records the engine's own outputs, each
   channel a little later and quieter, so a calibration run is real apart from the air.
3. **Walkthroughs**: first setup, playing and volume, editing a layout, calibrating, pairing a second device.
4. **Accessibility**: axe on every screen, phone and desktop, light and dark. Fix what is "serious" or above.
5. **Pictures** of every screen at three widths, taken by CI. Its log carries new ones to whoever has no
   such browser.
6. **CI**: one Linux job beside the others, only for changes that can break the app.
