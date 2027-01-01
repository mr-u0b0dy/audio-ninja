# Plan: C12 speaker battery levels

- **Card**: C12 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/C12-battery-levels`
- **Builds on**: C3 (which outputs are Bluetooth), C11 (the speaker protocol), K4 (the phone), A4 (events), J4, J6, J8 (UI)

## Steps

1. `core::battery`: a charge, when it was read, and all that are known by sink id.
2. A reader per system, which finds the speaker by its address or container and never by its name alone: BlueZ over D-Bus,
   the property that Windows shows in its settings, `system_profiler` on a Mac.
3. On Linux with a sound server, the output that our own streams play on says which Bluetooth device it is.
4. `battery` in the speaker's hello, without a new protocol version: both sides ignore what they don't know. The phone
   sends its own.
5. `battery` per sink in `GET /sinks`, and by sink id in `GET /sinks/active` and the `sinks` event, which is sent only when
   a charge changes.
6. The app: glyph and percent in Room and Health, a badge on the plan, a warning at 5 %.

## Tests

- A BlueZ stand-in on a real D-Bus connection; the sound server's stand-in; the lists of Windows and macOS as data, and
  both systems asked for real on CI's machines.
- The message's round trip, odd ones and old speakers; a speaker through the daemon to the event.
- Each state of the app in component tests, and a run in Chromium against the daemon. The emulated phones.

## Not in C12

LE Audio as an output (C7) and the ESP32 firmware (C10). `audio-ninja-speaker` on a laptop or a Pi with a battery.
