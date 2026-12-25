# Plan: J4 Now playing + room plan

- **Card**: J4 in `prds/v0.2-platform-roadmap.prd.md` (track J)
- **Branch**: `feat/J4-now-playing`
- **Builds on**: J2 (store, meters), J3 (shell, player parts), L1 (layout model), L2 (presets)

## Goal

The home view: what is playing, the controls, and the room lit up by it. The room plan is a
component that J5 to J8, L8, L9 and the docs site can use.

## Steps

1. **Claim**: J4 row `in-progress` with the branch, first commit.
2. **Geometry** (`src/room/geometry.ts`, no React): layer of each speaker, place on the drawing,
   labels that cover nothing, the drawing's box, metres to drawing and back, "7.1.4".
3. **Levels** (`src/room/levels.ts`): meters to "playing" and "quiet", with a second of patience.
4. **Room plan** (`src/room/RoomPlan.tsx`): draws only its props. `LiveRoomPlan` feeds it from
   the daemon.
5. **Player** (`src/player/`): previous, next, seek, the format line, up next.
6. **View** (`src/views/NowPlaying.tsx`): two columns on a computer, one below 1024 px, the room
   first on a phone, as in the mockups.
7. **Tests first**: geometry over every preset (nothing overlaps), a snapshot per preset, reduced
   motion, keyboard, the transport against the mock daemon.
8. **Look at it** in WebKitGTK at three widths and both themes, and against a real daemon.
9. **Docs**: GUI quick reference, `crates/gui/README.md`, CHANGELOG, PRD row, report.

## Not in scope

Battery data (C12), moving the seat (L9), dragging speakers (J6), how far behind each zone is (J6),
the queue itself (J5), artwork (I2).
