# Plan: L1 Layout model v2

Card: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase L1. Branch `feat/L1-layout-model-v2`.

## Goal

Any speaker arrangement, with wiring that survives edits.

## Steps

1. **Core model** (`crates/core/src/lib.rs`, new `crates/core/src/layout.rs`)
   - `SpeakerDescriptor`: `id` (slug), `name`, `label` (optional ITU-R BS.2051), `kind`
     (`full_range` | `subwoofer`), `azimuth`/`elevation`/`distance`, `max_spl_db`, `latency`.
     Azimuth keeps the app's convention (positive to the right), which the existing API,
     VBAP and GUI already use; labels keep BS.2051's sign (M+030 = left = azimuth −30).
   - `position()`/`set_position()` for Cartesian users; `role()` derived for v0.1 clients.
   - Deserialize through a repr that also accepts the v0.1 shape (`role` + Cartesian
     `position`): the migration lives where the type is read, so it covers config and JSON.
   - `SpeakerLayout.based_on`; `validate()` (1..=64, unique valid ids, valid unique labels,
     LFE labels only on subwoofers, positions in range).
2. **Presets** (`mapping.rs`): table-driven, same names and same v0.1 ids (routes depend on
   them), labels and nominal angles, `based_on` set. Full preset library is L2.
3. **Stereo zones** (`router.rs`): `stereo_zone_gains_for(&SpeakerDescriptor)` by label or
   position; same gains as the id rule for every preset (test). Engine takes the gains with
   the ids (`AudioHandle::apply_layout`), so custom ids fold correctly.
4. **Daemon API** (`api.rs`): `POST /layout` accepts the new shape, the old `preset` and the
   old `speaker_id` shape; `400` with a message on invalid input; answers with the layout.
   `GET /layout` returns v2 fields plus derived `role` and `position`. Calibration uses
   `kind` for subwoofers.
5. **Config** (`persist.rs`): version 3; v1/v2 layouts convert on load (ids kept, so routes
   are untouched); `based_on` filled in for layouts named after a preset.
6. **Tests first**: core label/validation/migration/zone tests; daemon integration tests for
   a 13-speaker custom layout through API + config + restart, routes surviving a position
   edit, a real v0.1 config file (generated with the v0.1 code) loading with its routes,
   old requests, and refusals.
7. **Docs**: API reference, API usage, configuration guide, HTTP stream guide note,
   OpenAPI, CHANGELOG, PRD status.

## Shared ground

- D2 also adds to the setup file (play queue) and may bump `CONFIG_VERSION`; whichever PR
  lands second renumbers on rebase.
- A5's stereo mix: checked by the preset-equivalence test.
