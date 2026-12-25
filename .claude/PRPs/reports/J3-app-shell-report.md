# Report: J3 app shell

- **Plan**: [J3-app-shell.plan.md](../plans/completed/J3-app-shell.plan.md)
- **Branch**: `feat/J3-app-shell`
- **Status**: built; tested with the mock daemon, and in the desktop window on Linux (Xvfb) with
  two real daemons (null output) on one computer. Not opened on macOS or Windows, not tried
  between two computers

## What was built (`crates/gui/ui/src/`)

- `shell/`: a hash router (`#/room/edit`), the rail (1024 px and up), the collapsed rail with labels
  on hover and focus (600 to 1023 px), the phone's tabs and More, skip link, page titles, a banner
  while the daemon is away, the mini player, and a polite "Now playing: ..." for screen readers.
- `player/`: what is playing in words (file, stream, live input), play and pause, progress, volume.
  One request at a time while the volume is dragged; the rest of the processing is kept.
- `daemons/`: the list of known daemons, kept on the device; the status dot; the picker; the pairing
  screen (address and code). It tries them before the app switches, and shows by itself when the
  daemon in use wants its code.
- `views/`: one file per screen. Settings has Daemons and Theme (Light, Dark, System). Now playing
  has the basic controls and its empty state. The other five say they aren't ready.
- `components/`: `View`, `EmptyState`, `ErrorBanner`, `Icon`, and the button classes.
- `store.check(connection)`: tries a daemon without switching to it.
- `test/viewport.ts`: `setWidth(375)` for component tests.
- `tauri.conf.json`: smallest window 375 by 560 (was 960 by 640), and the security policy below.

## Security policy

`connect-src` allowed `http://127.0.0.1:8080` and `ws://127.0.0.1:8080`. It now allows `http:`,
`https:`, `ws:` and `wss:` to any host. A daemon can be at any address on the network, so a list of
hosts can't work. `https:` and `wss:` are for a daemon behind a reverse proxy, which the address
field accepts. Scripts, styles, images, frames, fonts and forms still come only from the app
(unchanged); `src/test/csp.test.ts` pins the whole policy.

What this gives up: if someone got code to run inside the app, the policy would no longer stop it
from sending data out. `script-src 'self'` is what prevents that code from running.

## Done when

| Item | Result |
|---|---|
| Component tests at 375, 800 and 1280 px | Yes, `src/App.test.tsx` |
| Keyboard walk-through test | Yes: every stop in order, computer and phone; opening a view; skip link; focus when a pressed link disappears |

## Checked in the desktop window (Linux, Xvfb)

- 1200, 800 and 375 px wide, light and dark.
- A file playing: play state, progress, and a volume drag that reached the daemon.
- Pairing with a second daemon at a non-loopback address: "needs its code", then connected with it.
- That daemon stopped: banner, controls off, back to the first one; the choice survives a restart.

## For J4 to J8

- Build each screen in its own file in `views/`. The shell, router and table need no edits.
- Use `usePlayer()` and the parts in `player/` on Now playing (J4).
- Settings sections are files in `views/settings/` (J8 adds the rest).
- `ComingScreen` goes away with the last placeholder.

## For J9 and K1

- "This computer" (127.0.0.1) is always in the list of daemons. In the web UI the default should
  be the address the page came from, and on Android there is no daemon on the device.
- macOS may block plain HTTP to other computers in a bundled app unless its `Info.plist` allows
  local networking. No macOS bundle is built yet; check it when one is (F track).

## Decisions and deviations

- **Daemons have no name**: the mockups say "Living room daemon", but the API has no name to show.
  The app says "This computer" or the address.
- **No "Found on this network"**: the mockup lists daemons it found; nothing announces or finds
  them yet, so the screen shows the ones already known.
- **The code is the API token** (64 characters, from `audio-ninja token show`). The mockup's short
  code and "Pair a phone" don't exist yet (K2).
- **Volume in dB**: the slider runs from -60 to 0 dB and its lowest step is silent.
- **No previous and next** in the player: J4 has the transport.
- **No dependency for routing**: it is about 70 lines.
- The code is kept in `localStorage` with each daemon, as J2 does for the one in use.

## Licences of new dependencies

`@testing-library/user-event` 14.6 (MIT), tests only. Nothing new ships in the app.
