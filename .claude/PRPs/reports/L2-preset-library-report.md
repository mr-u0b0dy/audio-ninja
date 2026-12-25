# Report: L2 Preset library

- **Plan**: [L2-preset-library.plan.md](../plans/completed/L2-preset-library.plan.md)
- **Branch**: `feat/L2-preset-library`
- **Status**: built and tested in simulation only

## What was built

- `crates/core/presets/layouts.toml` (new): 27 presets in 4 groups, 9 of them from before.
- `crates/core/src/presets.rs` (new): `library()`, `preset_names()`, `layout_from_name()`.
  `mapping::layout_from_name` calls it; `mapping::PRESET_NAMES` is gone.
- Daemon: `GET /api/v1/layouts/presets`. OpenAPI and the UI's types follow.
- CLI: `layout presets [--json]`.
- `crates/gui/public/`: the preset list, by group, and its preview come from the daemon; the
  drawing has places for overhead and bottom speakers.
- Docs: new guide "Preset speaker layouts", API reference, API usage, CLI, GUI and
  configuration guides, CHANGELOG, PRD row.

## "Done when" check

| Item | Evidence |
|---|---|
| Every preset's angles are checked by a test against the cited spec table | `preset_tests::test_every_preset_matches_the_published_tables`; it fails for a preset without an entry |
| Old preset names still resolve | `preset_tests::test_names_and_speaker_ids_from_before_the_library` |

## Where the angles were read

ITU's site, the IAMF site and Auro's site could not be reached from the build environment, so
**ITU-R BS.2051-3 itself was not opened**. Instead:

- **BS.2051-3, systems A to J**: the table in the EBU ADM Renderer (`ebu/ebu_adm_renderer`,
  commit `5bb17b4`), which its README calls the reference implementation of ITU-R BS.2127.
  Compared by script with a second, independent table, the one in AOM's libiamf (vendored in
  `crates/iamf-sys`). The two agree on every speaker of all ten systems but the screen-edge
  pair of system G, which has no fixed angle in the standard (EBU 15°, libiamf 25°; 15° used).
- **IAMF**: the specification's own source (`AOMediaCodec/iamf`, commit `c393488`), tables
  `loudspeaker_layout` and `expanded_loudspeaker_layout`. They define each layout by reference
  to BS.2051-3. The bottom rear pair of 7.1.5.4 has no angle there; it is libiamf's ±135°, −30°.
- **Layouts with heights (Auro-3D style)**: which speakers each has is from the PXL Immersive
  Audio Lab's page on speaker layout history and Denon's and Marantz's receiver manuals (each
  height speaker directly above its ear-level one). No angle in Auro's own setup guide was
  read. The angles are BS.2051's for the same places, which is how the 9.1 comes out equal
  to system D.
- **Wides**: ±60° from system H; Denon's manual gives 50° to 70°.

## Decisions and deviations

- **Heights moved in three old presets**: L1 had them 45° up; BS.2051 has 30° nominal, and
  ±30° instead of ±45° in system C (5.1.2). Ids are the same. A layout already in a setup keeps
  its angles until the preset is set again.
- **`9.1.4` is the home layout with wides**; BS.2051's system G, whose extra pair is at the
  screen edges, is `9.1.4-screen`.
- **Labels**: the standard's `UH+180`, `M+SC` and `M-SC` are written `U+180` (at 45°),
  `M+015` and `M-015`. New label kinds would have changed the enum that L3 matches on.
- **`quad` is in no standard**, and the preset says so.
- **IAMF's partial layouts** (such as LFE only, or the top pair only) are parts of a mix, not
  rooms, so they are left out.
- **No trademark in ids**: `9.1-height` and so on. "Auro-3D style" is in the display name, and
  the file and the guide say that nothing is certified or endorsed.
- **The library's `PRESET_NAMES` constant became `preset_names()`**, since the names are data now.

## For later phases

- **J4, J6**: draw from `GET /layouts/presets`; a preset can be in several groups. Speakers can
  be overhead (`TC`) and below (`BFL`…), and 22.2 has 24.
- **L4**: `7.2.4`, `9.2.6`, `7.2.3` and `22.2` have a second subwoofer, `LFE2`.
- **L6**: the standard's allowed ranges are in the EBU table, if a measured position should be
  judged against them.

## Validation

- `cargo fmt`, `cargo clippy --all-targets --all-features -D warnings`, `cargo doc -D warnings`
  and the core, daemon and CLI tests pass locally on Linux; `make ui-check` passes. CI covers
  macOS and Windows.
- The browser page was run in jsdom against a daemon with a null output: groups, preview, apply,
  save a copy, an alias. Its drawing was not looked at in a real browser.
- No real speakers involved.

## Licensing

`toml` (MIT or Apache-2.0) is new in the core crate; the daemon used it already. The fixture holds
positions from the standard, not files from the EBU or AOM projects.
