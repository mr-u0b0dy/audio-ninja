# Plan: L2 Preset library

## Summary
Every common speaker layout ships as data: 27 presets in `crates/core/presets/layouts.toml`,
in four groups, listed by `GET /api/v1/layouts/presets`. A test checks each angle against the
published tables.

## User Story
As someone setting up a room, I want to pick my speakers' layout from a list sorted by what I
have, so that I only correct what differs instead of entering every speaker.

## Metadata
- **Complexity**: Small to medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: L2, Preset library
- **Branch**: `feat/L2-preset-library`
- **Depends on**: L1 (merged)

## Design
- **Data**: TOML (the daemon reads TOML already), compiled in. A speaker is `"FL M+030"`: its
  id and BS.2051 label. The position is the label's nominal one, so label and angle cannot
  disagree; a table form covers the few speakers with another name or elevation. `[names]`
  holds the display name of each id. Presets have an id, a name, aliases, groups, a source.
- **Ids**: preset ids and speaker ids from before stay. The same place has the same speaker id
  in every preset, so wiring survives a change of preset.
- **Groups**: a preset can be in several (5.1 is both IAMF and BS.2051), so the API answers
  with groups and presets side by side rather than nested.
- **API**: `GET /layouts/presets` (a path L5 reserved), with the speakers as `GET /layout`
  gives them, which is what J4 and J6 draw from. `openapi.yaml` no longer lists the preset
  names in an enum: the list is the source.
- **CLI**: `layout presets [--json]`. **Browser GUI**: the preset list and its preview come
  from the API instead of a second table in `app.js`.

## Tests
- `preset_tests.rs`: each preset against a fixture with the BS.2051-3 tables; names and
  speaker ids from before; aliases; one id, one place; every preset valid.
- `presets.rs` units: both speaker forms, and mistakes in the file are named.
- API: every id and alias sets exactly the speakers listed; a saved layout called "Presets"
  does not hide the list. CLI: end to end.

## Done when (card)
- Every preset's angles are checked by a test against the cited spec table.
- Old preset names still resolve.

## Out of scope
Drawing presets in the new app (J4, J6), rendering onto them (L3), managing the second
subwoofer (L4).
