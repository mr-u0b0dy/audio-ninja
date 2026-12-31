# Plan: K3 media controls

- **Card**: K3 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/K3-media-controls`

## Steps

1. Kotlin gets its own connection to the daemon: the page's stops with the page. The live events say what plays, and the
   code comes from the vault of K2.
2. A media session with remote volume shows that, and sends back play, pause, next, previous, a place in the track and
   the volume.
3. A foreground service holds the notification with the controls. It begins while the app is in front and something
   plays, and ends ten minutes after the sound has.
4. Nothing runs for nobody: no position with the screen off, no connection when nothing plays either, and none for a page
   that isn't in front.
5. Tests on an emulator, from outside the app: the lock screen, the volume keys, a daemon that goes
   and comes back, and what Android says of the session.

## Not in K3

A widget, controls that come without the app having been open, casting, the buttons of headphones, the phone as a speaker (K4).
