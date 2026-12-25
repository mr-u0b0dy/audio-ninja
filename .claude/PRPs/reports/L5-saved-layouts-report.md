# Report: L5 Saved layouts + import/export

- **Plan**: [L5-saved-layouts.plan.md](../plans/completed/L5-saved-layouts.plan.md)
- **Branch**: `feat/L5-saved-layouts`
- **Status**: built and tested in simulation only

## What was built

- `crates/daemon/src/layouts.rs` (new): `SavedLayout`, `LayoutLibrary` (ids, active layout,
  at most 100), `LayoutService` on `AppState`, the wiring merge, `LayoutFile` version 1, and
  the `/api/v1/layouts` handlers.
- `crates/daemon/src/audio_engine/`: `AudioEngineHandle::switch_layout` changes layout and
  routes in one command. While playing: 20 ms fade out after the router, swap, 20 ms fade in
  before it. When the sinks change, the queued audio plays out first. An error restores the
  old layout and routes.
- `api.rs`: `POST /layout` leaves no saved layout active; layout requests take a speaker
  `latency`. `events.rs`: `active_layout` in the `speakers` event. `origin_guard.rs`: CORS
  allows `PUT`. `persist.rs`: `active_layout` and `[[saved_layouts]]`.
- CLI: `layout list|save|new|use|rename|delete|export|import`.
- `crates/gui/public/`: a Saved layouts panel in the Speakers view.
- `crates/gui/ui/src/api/` (J2, merged meanwhile): types regenerated, `put` on the client, and the
  layout is read again when `active_layout` changes. No screen uses saved layouts there yet.
- Docs: new guide "Saved speaker layouts" with the file's schema, API reference, API usage,
  events, configuration, CLI and GUI guides, OpenAPI, CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence |
|---|---|
| Export then import round-trips identically | `saved_layouts_tests::test_export_then_import_is_identical` (byte-identical file, second daemon, restart), `layouts::tests::test_files_round_trip_and_refuse_what_they_cannot_read`, CLI `e2e_saved_layouts` |
| Switching during playback is glitch-free | `test_layout_switch_while_playing_does_not_click` (a constant signal: no output channel steps by more than 0.001, with route delays shorter and longer than the fade; no underrun), `test_layout_switch_to_other_sinks_carries_on_where_it_was` (both sinks silent at the seam, no frame lost or repeated) |

## Decisions and deviations

- **GUI step in the old GUI**: the React UI has only a starting page until J3, and J6 owns
  the editor. "Start from the preset above" and the rest are in `crates/gui/public/`, which
  runs in a browser until J9. It has no drag editing; a copy is changed through the API or its
  file until J6. The desktop app does not show the panel.
- **Each layout remembers its wiring** (beyond the card): without it, going to a smaller
  layout and back would lose the wiring of the speakers in between, calibration included.
  Matching ids keep the current wiring, as the card says; remembered routes only fill gaps
  and never take a channel in use.
- **No setup file version bump**: the new sections are optional, like those of A5, D2 and C1,
  so this cannot clash with another phase's migration. `persist.rs` tests that a version 3
  file from before L5 loads. An older daemon drops the new sections when it next saves.
- **Activating never fails for a missing output**: its speakers are listed in `needs_wiring`
  and their routes stay in the setup file.
- **Short mute, not a crossfade**: a crossfade needs both routers and both sets of sinks at
  once. The mute is about 40 to 60 ms on the same sinks, longer (the start-up lead, or a
  network sink's) when sinks reopen.
- **`POST /layout` is unchanged** and still swaps without a fade; the GUI's "Apply layout"
  uses it.
- **For L2**: `presets` is reserved, so `GET /layouts/presets` cannot hide a saved layout.
  `based_on` in an imported file may name a preset this version does not know.
- **For L3**: positions do not reach the engine yet. `switch_layout` gets the whole
  `SpeakerLayout`, and skips the fade when ids, zone gains and routes are unchanged; once
  positions affect rendering, that check must include them.

## Validation

- `cargo fmt`, `cargo clippy --all-targets --all-features -D warnings`, `cargo doc -D
  warnings` and the daemon and CLI tests pass locally on Linux; CI covers macOS and Windows.
- The GUI panel was driven in headless Chromium against a daemon with a null output: copy a
  preset, use, save the one in use, export, delete, import, refuse a wrong file.
- No real outputs or network speakers involved.

## Licensing

No new dependencies.
