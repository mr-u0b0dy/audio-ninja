# Plan: C7 LE Audio outputs through the OS

- **Card**: C7 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/C7-le-audio-outputs`
- **Builds on**: C3 (Bluetooth outputs), D1 (our own client of PipeWire and PulseAudio), C12 (batteries)

## What each system has (January 2027)

- **Linux**: BlueZ and PipeWire play over LE Audio since 2024, well since 2026. PipeWire says the profile of each output:
  `bap-sink` and `bap-duplex` are LE Audio, `asha-sink` is for hearing aids, the rest is classic. But cpal shows only
  `default`, `pipewire` and `pulse` there, no single Bluetooth speaker.
- **Windows 11** (22H2 or newer, with the maker's drivers): an ordinary endpoint. Its device tree says LE Audio.
- **macOS**: none. Core Audio's transport type "Bluetooth LE" is not LE Audio.

## Steps

1. On Linux, each Bluetooth output of the sound server becomes a sink of its own, `bluetooth:<address>`, through the
   client of D1. Without it there is nothing to label.
2. Play to one output by name, never moved to another one, and back by itself when the speaker is.
3. LE Audio told from classic: the profile on Linux, the device tree on Windows.
4. `le_audio` in the sink's `local`; 100 ms assumed instead of 200, and 50 ms or more believed.
5. The label in the app and in `audio-ninja sinks list`. Batteries for the new sinks.
6. Docs: a table per system of what is true.

## Tests

- Detection with lists of devices as PipeWire, PulseAudio and Windows give them.
- Playing against the stand-in of the sound server: order, timing, loss and return.
- By hand: real BlueZ, PipeWire and WirePlumber with two emulated controllers in a virtual machine.

## Not in C7

Broadcasts (C8). Android's own LE Audio. Turning LE Audio on in the system for the user.
