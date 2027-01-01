# Plan: L9 tap where you sit

- **Card**: L9 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/L9-tap-your-seat`

## Steps

1. Work out what is different at a seat: how much later and how much quieter each speaker has to be than at the main
   seat, and where the surrounds and heights stand around the listener now. A calibration stays untouched.
2. Play it on the room's speakers only, in two steps around bass management. A change fades between two delays.
3. Seats in the daemon: the one in use, and saved ones that belong to a layout. API, event, setup file, command line.
4. In the app, on Now playing: **Change seat**, a tap or the arrow keys, and a button for each saved seat.
5. Tests: geometry against numbers worked out apart, steps in the sound while seats change, and the real daemon with the
   app in a browser.

## Not in L9

Following somebody with UWB, its smoothing and its hysteresis: now L10, because it needs the speakers of L8 and real
phones. An EQ for each seat, which would need a measurement at each.
