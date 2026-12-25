# Report: J4 Now playing + room plan

- **Plan**: [J4-now-playing.plan.md](../plans/completed/J4-now-playing.plan.md)
- **Branch**: `feat/J4-now-playing`
- **Status**: built; tested with the mock daemon and, in WebKitGTK on Linux, with the real daemon
  (null output). Not opened in the packaged desktop app, on macOS or on Windows; no real speakers

## What was built (`crates/gui/ui/src/`)

- `room/RoomPlan.tsx`: the shared room plan, an SVG that draws only its props: speakers by layer,
  ear and height rings, subs, dashed zones, level glow, battery badge at 20 % or less, the
  listener's place. One stop for the keyboard; arrow keys, Home and End move between speakers.
- `room/LiveRoomPlan.tsx`: the same, following the daemon's layout, zones and meters.
- `room/geometry.ts`: places, labels that cover nothing, metres to drawing and back, "7.1.4".
- `room/levels.ts`: "playing" above -60 dBFS RMS, "quiet" after a second below it. Meters are on
  only while something or a test tone plays.
- `player/`: `Seek`, `SkipButton`, `UpNext`, the format line; `usePlayer` gained `skip` and `seek`.
- `views/NowPlaying.tsx`: the view. What a phone or app sends (D3) shows its title, artist and
  sender, here, in the mini player and to screen readers.
- `test/presets.ts`: every preset, read from `crates/core/presets/layouts.toml`.

## Done when

| Item | Result |
|---|---|
| The plan renders every L2 preset correctly | Yes, all 27: a snapshot each, and a check that no mark or label covers a speaker. A new preset is picked up by itself; its snapshot is written by `npx vitest run src/room -u` |
| Reduced-motion test | Yes: one glow at any level |
| Transport drives the mock daemon | Yes: play, pause, previous, next, seek, volume, errors |

## Checked by eye (WebKitGTK)

1280, 800 and 390 px wide, light and dark, every preset. With the real daemon: a stereo and an
8-channel file from the queue; seek, pause and next did what they say; levels lit the right speakers.

## For J5 to J8, L8, L9, C12 and H4

- `<LiveRoomPlan />` is the whole plan; `<RoomPlan />` works without a daemon (docs site, presets).
- **L9**: `listener` moves "You" and `onPickSpot` gives the place pressed, in metres from the main
  seat. The "I'm sitting here" button and a way to do it from the keyboard come with L9; the view
  shows nothing of it yet.
- **C12**: pass `batteries` (percent by speaker id). Nothing reports one yet, so no badge shows.
- **J6**: `planOf` and `spotAt` have what dragging needs. Selecting a speaker isn't there.
- **L3**: when content channel labels reach `PlaybackStatus`, `player/format.ts` can say "7.1.4"
  for the content. A channel count can't: 8 may be 7.1 or 5.1.2.

## Decisions and deviations

- **Only ear-level distances are to scale.** Height speakers stand 30 to 45 degrees up, which from
  above is almost on the ear-level ones, so they get the mockup's inner ring. Low speakers (22.2)
  and subs go outside the ear-level ring. Low speakers have no mark in the spec: a smaller circle,
  "Low" in the legend. One straight above is drawn just ahead of you.
- **At rest is `--ink`, quiet is an outline**: the spec's token table and the mockup's legend. "At
  rest" means nothing plays.
- **Height speakers and subs glow** in their own colour; the mockup glows only the ear-level ones.
- **Not shown, because the API doesn't say it**: "all speakers in sync, 1.2 ms" (only the master
  output's error is live), "+2.1 s" on a zone (no live event has it), "upmixed" (the engine may
  leave speakers silent).
- **No labels or legend on the plan under 600 px**, as in the Android mockup. Its daemon button is
  under More, where the spec puts it.
- **Title at 40 px**, the largest size of the spec's scale; the mockup has 60.
- **What a phone sends has no position slider**: the daemon can seek only files from here.
- **Previous** plays the item before, or the first one again; it doesn't restart a track.

## Licences of new dependencies

`smol-toml` 1.9 (BSD-3-Clause), tests only. Nothing new ships in the app.
