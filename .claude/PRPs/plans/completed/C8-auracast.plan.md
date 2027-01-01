# Plan: C8 Auracast broadcaster (experimental)

- **Card**: C8 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/C8-auracast`
- **Builds on**: C7 (playing to one output of the sound server), D1 (our client of it), C12 (BlueZ over D-Bus)

## What is there already (January 2027)

PipeWire 1.6 with WirePlumber 0.5 makes the broadcast: it encodes LC3 and hands BlueZ the audio. It has to be told what
to broadcast in a file that WirePlumber reads when it starts. It makes one output per side, and leaves out the public
part of the announcement with the name. Collabora described the same by hand (May 2026), with real receivers.

Windows and macOS have no such function for programs.

## Steps

1. The cargo feature `auracast`, off by default, in core and daemon. No LC3 of our own: PipeWire brings `liblc3`.
2. A file for WirePlumber: two streams, left and right, 48 or 24 kHz, with the code if there is one. WirePlumber is
   started again only when the user has just changed something.
3. BlueZ: the first adapter that can broadcast, and an advertisement with the name.
4. PipeWire's `module-combine-sink` joins both sides to one output, `bluetooth:auracast`, played to as in C7.
5. Silence to it all the time, so that it stays on the air.
6. Settings, `/api/v1/auracast`, `audio-ninja auracast`. The code is in a file of its own and never shown.

## Tests

- Settings and the file as text; stand-ins for BlueZ (on a D-Bus connection) and the sound server.
- CI tests with the feature on all three systems, and runs the app against a daemon without it.
- By hand: real BlueZ, PipeWire and WirePlumber with an emulated controller, and its log of what goes on the air.

## Not in C8

Receiving broadcasts. Helping devices to find them ("broadcast assistant"). Windows and macOS.
