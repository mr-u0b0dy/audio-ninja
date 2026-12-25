# Plan: L5 Saved layouts + import/export

## Summary
The daemon keeps any number of named speaker layouts. One can be made active while music
plays, without a click; each remembers its own wiring. A layout can be exported to a
versioned JSON file and imported on another machine. A preset can be copied into a saved
layout as a starting point.

## User Story
As someone who listens in more than one arrangement (sofa and desk, summer and winter room),
I want to name my speaker layouts, switch between them while music plays, and share them as
files, so that I set each one up once.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: L5, Saved layouts + import/export
- **Branch**: `feat/L5-saved-layouts`
- **Depends on**: L1 (merged)

## Design
- **Library** (`crates/daemon/src/layouts.rs`): `SavedLayout { id, layout, routes }` in a
  `LayoutLibrary` on `AppState`, with the id of the active one. Ids are slugs of the first
  name and never change; `presets`, `import`, `export` and `active` are reserved (L2 adds
  `GET /layouts/presets`). At most 100 layouts.
- **One layout is live**: `GET /layout` stays the layout in use. A saved layout is active when
  it is the one in use; `PUT` on the active one applies at once, so the two never differ.
  `POST /layout` sets an unsaved layout, so nothing is active afterwards.
- **Wiring on a switch**: routes of speakers whose ids match are kept. A speaker that has no
  route now gets the one it had when its layout was last in use, unless that output channel is
  taken. Speakers left without a route are listed as `needs_wiring`. Routes are never exported:
  they name this computer's devices.
- **Glitch-free**: a new engine command changes layout and routes together. While playing, the
  engine fades out over 20 ms after the router (so delay lines are covered), swaps, and fades in
  over 20 ms before the router (so delayed speakers rise too). If the outputs change, it plays
  out what is queued before reopening them. A refused switch leaves the old layout playing.
- **Export file**: `{"format": "audio-ninja-layout", "version": 1, "layout": {name, based_on,
  speakers}}`; a newer version is refused with a message. Schema in the docs.
- **API**: `GET|POST /layouts`, `GET|PUT|DELETE /layouts/{id}`, `POST /layouts/{id}/activate`,
  `GET /layouts/{id}/export`, `POST /layouts/import`. The `speakers` request gains an optional
  `latency` so that GET then PUT loses nothing.
- **Setup file**: `active_layout` and `[[saved_layouts]]`, both optional, like the streams,
  queue and DLNA sections before them. Files without them load as none, so no version bump and
  no clash with other phases' migrations.
- **GUI step**: the React UI has only a starting page until J3, and J6 owns the layout editor.
  The step goes into the GUI that works today (`crates/gui/public/`, retired by J9): a "Saved
  layouts" panel with start from a preset, save the current one, switch, export, import and
  delete. J6 rebuilds it on the same API.
- **CLI**: `layout list|save|new|use|rename|delete|export|import`.

## Tests
- Engine: switching while a tone plays never steps more than the signal itself does, on kept,
  delayed and new speakers and in a stereo zone; no underrun; position carries on; the same
  when the sinks change; a refused switch leaves everything as it was.
- `layouts.rs` units: slugs, wiring merge, file format, newer file refused.
- API: CRUD, export then import is identical, wiring kept, listed and restored, restart.
- `persist.rs`: a setup saved before L5 loads; the new sections round-trip.

## Done when (card)
- Export then import round-trips identically.
- Switching layouts during playback is glitch-free (crossfade or short mute).

## Out of scope
Drag editing (J6), the preset library (L2), position rendering (L3).
