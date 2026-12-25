# Plan: J6 Room view + layout editor

- **Card**: J6 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J6-room-layout-editor`
- **Builds on**: J2 (store), J3 (shell), J4 (room plan), L1, L2, L5 (layouts), C4 (codecs), L3

## Goal

See and change what every speaker plays on, and place the speakers of a layout, in the new app.

## Steps

1. **Claim**: J6 row `in-progress` with the branch, first commit.
2. **Room plan** (`src/room/`): selecting and dragging, additive to J4's component. The scale stays
   put during a drag. Metres and degrees come from `geometry.ts`.
3. **Wiring** (`src/room/wiring.ts`, no React): each speaker's output in everyday words, its state,
   and all routes after a change to one speaker.
4. **Layout draft** (`src/room/layoutDraft.ts`, no React): add, move, label, remove, compare.
5. **Room view** (`src/views/room/`): plan, table (a list on a phone), wiring form, test tone, zones,
   layout choice.
6. **Editor** at `#/room/edit`: layouts and presets, the plan, the selected speaker; save, use,
   import, export, delete. Unsaved changes are kept and never dropped without asking.
7. **Tests first** for 2 to 4; component tests for each state: loaded, empty, error, unavailable.
8. **Look at it** in WebKitGTK at three widths and both themes, against a real daemon.
9. **Docs**: GUI quick reference, saved layouts, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Not in scope

Bass management (L4), the Bluetooth warning (C3), headphone listeners (C11), auto-place (L8),
batteries (C12), measured distances (L6): nothing is shown for them until their backend is there.
