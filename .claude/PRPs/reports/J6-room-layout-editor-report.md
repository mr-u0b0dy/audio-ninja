# Report: J6 Room view + layout editor

- **Plan**: [J6-room-layout-editor.plan.md](../plans/completed/J6-room-layout-editor.plan.md)
- **Branch**: `feat/J6-room-layout-editor`
- **Status**: built; tested with the mock daemon and, in WebKitGTK on Linux, with the real daemon
  (null outputs, an HTTP stream zone, and `audio-ninja-speaker` as a room speaker and as headphones). Not opened in the packaged desktop app, on macOS, on
  Windows or on a touch screen; no real speakers

## What was built (`crates/gui/ui/src/`)

- `room/RoomPlan.tsx`: `selected`, `tag`, `onSelect` (speakers become buttons, with a wider area to
  press) and `onMove` (dragging with pointer events, so touch works too).
- `room/geometry.ts`: `placementAt` (a place on the plan to angle and distance), `planOf(speakers,
  held)` to keep the scale during a drag.
- `room/wiring.ts`: what each speaker plays on and what is wrong with it; all routes after a change.
- `room/layoutDraft.ts`: changes to a layout before it is saved.
- `views/room/`: `RoomOverview` (table or list, wiring form, test tone, zones, layout choice) and
  `LayoutEditor` (layouts and presets, plan, selected speaker) at `#/room/edit`.
- `views/room/Listeners.tsx`: headphone listeners (C11, merged meanwhile), and apart from them the
  network speakers that ask for a stereo mix or a channel. The wiring form doesn't offer an output
  that plays a mix, which the daemon would refuse.
- `test/room.ts`: `MockRoom`, which makes `MockDaemon` keep layouts, wiring and zones.

## Done when (J5 to J8)

| Item | Result |
|---|---|
| Component tests for each state in the mockups | Yes, `views/room/*.test.tsx`: loaded, empty, error, unavailable (not wired, not found, not connected, no channel), table and phone list, refused by the daemon |
| Copy matches the mockups | Yes, but for the differences below |

## Checked by eye (WebKitGTK, real daemon)

1280, 800 and 390 px wide, light and dark. Dragging, saving, wiring, test tones, zones and export did
what they said. The channels shown for an automatic 7.1 wiring are the ones the test tone came out of.

## For later phases

- **L4**: the bass section goes in `SpeakerPanel` under the checkbox; the mockup has its words.
- **C3**: a warning belongs in `WiringForm`, next to the note about what a change silences.
- **K4**: phones that listen show up in `Listeners.tsx` by themselves; it follows `listeners` in
  the `sinks` event (C11).
- **L6, L7**: "Measure distance with the mic" goes under the three numbers in `SpeakerPanel`.
- **L8**: auto-place can use `placementAt`'s units: degrees and metres from the main seat.
- **C12**: pass `batteries` to `RoomPlan`, and show the glyph in `SpeakerTable`'s "Plays on".
- **API**: nothing says which channel an automatic wiring gives a speaker, so `autoChannels` repeats
  `auto_channels` from `crates/core/src/spatial.rs`. If that changes, this has to follow; a field in
  `GET /routing` would be better.

## Decisions and deviations

- **Speakers are dragged in the editor only.** The mockup of Room says "Drag a speaker to move it".
  There, one slip would change the layout that plays with nothing to undo it; in the editor a drag
  waits for Save. Room links to the editor, so its button says "Edit layout" and not "Add speaker".
- **Zones are "a little behind the room"**, not "kept in time with the room" as in the mockup: each
  row says by how much, and DLNA is 1.8 s behind.
- **On a phone the plan comes last** in Room. The mockup leaves it out; the spec wants it in the view.
- **"Fix" opens the wiring form**, as pressing the output does.
- **Wiring one speaker of an automatic wiring writes down the rest**, because the daemon takes all
  routes at once. Speakers without a channel are then no longer shared out to the others; the form
  says so first.
- **Saving a wiring drops routes to outputs that aren't found now**: the daemon refuses the whole set
  otherwise. The form names those speakers before.
- **An id is fixed once a layout is saved**, because the wiring goes by it. A speaker added since the
  last save takes the usual id of its standard position.
- **Drags stop at half the ring's distance** (and 1.2 times it): closer marks would cover the seat.
  Typed distances go from 0.1 to 100 m.
- **A preset is a new layout**, as in L5, and doesn't replace the speakers of the one that is open.
- **A test tone stops when you leave Room**, if it was started there.

## Known limits

- **Export in a packaged macOS app** would need a download handler in the Tauri window (WebKit cancels
  downloads without one). No macOS bundle is built yet.
- The previous GUI's Speakers view stays until J9.

## Licences of new dependencies

None added.
