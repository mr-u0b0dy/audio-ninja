# Plan: K4 the phone as a speaker

- **Card**: K4 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/K4-phone-speaker`

## Steps

1. A speaker tells the daemon how slow its output is, and the daemon sends that much earlier. Until now everything was
   sent 150 ms ahead, which Bluetooth headphones can't keep.
2. The core's speaker can be silenced, opens an output that has gone again, and says how it does.
3. The daemon says in `GET /info` where its speaker port is, so that the app needs no option of its own.
4. The Android app loads that speaker: Rust that knows nothing of Android and is tested on every system, a thin layer
   that Kotlin calls, and a foreground service with a notification.
5. Room gets **This phone** in the Android app only: what it plays, how it goes, and a button to stop.
6. The volume keys and the buttons of headphones: K3 made the phone a remote control, and now it makes sound itself.
7. Tests on emulated phones: it plays in time, goes on in the dark, and stops when it should.

## Not in K4

A phone that stays a speaker for good (K5), how full its battery is (C12), iPhones, music that is on the phone.
