# Report: C7 LE Audio outputs through the OS

- **Plan**: [C7-le-audio-outputs.plan.md](../plans/completed/C7-le-audio-outputs.plan.md)
- **Branch**: `feat/C7-le-audio-outputs`
- **Status**: built, and tested with an emulated LE Audio device on Linux and with lists of devices for Windows. Nobody has
  tried real headphones or speakers yet: that is G2, once per system

## What was built

- **Sinks for the Bluetooth outputs of PipeWire and PulseAudio** (`sink/sound_server.rs`, `system_audio/pulse/bluetooth.rs`):
  `bluetooth:<address>`, or `bluetooth:set_<set>` for a pair of earbuds that is a device each. They are played to through
  the client of D1, at any rate, and the server's own latency reports set the delay.
- **LE Audio told from classic** (`sink/bluetooth.rs`): on Linux by the output's profile, or the card's where a pair has
  none of its own; on Windows by the enumerator `BTHLE…` or an Audio Stream Control service (`184E`) in the container.
- **`le_audio`** in `local` of `GET /sinks`, the label in the app and in `audio-ninja sinks list`, and delays of its own:
  100 ms assumed, 50 ms or more believed.
- **Batteries** for the new sinks, by address. A pair counts as its emptier side.

## Done when

| Item | Result |
|---|---|
| Detection and labelling covered by tests with mocked device lists | `system_audio/pulse/bluetooth/tests.rs` (Linux), `sink/bluetooth.rs` (Windows, macOS), `setup.rs` (CLI), `Room.test.tsx` (app) |
| Per-OS support table in `speakers/le-audio.md` filled from G2 runs | The table is there, from the systems' own documentation and sources. Its column for real devices says "Not yet" until G2 |

## Tried by hand

| Where | Result |
|---|---|
| Virtual machine: Linux 7.0, BlueZ 5.85, PipeWire 1.6.2, WirePlumber 0.5.13 (Ubuntu 26.04), two emulated controllers | The daemon lists the peer as LE Audio and plays to it over LC3, left and right on the right sides. The peer recorded only silence, and the link ran slower than real time: the machine was too slow for it. So what arrives, and when, is **not** shown |
| PipeWire 1.6.2 itself with virtual outputs that carry Bluetooth's properties | Latency of 59 ms believed for LE Audio; channels right; an output that vanished got nothing played elsewhere, and played on time again after its return |

## Found on the way

- PipeWire doesn't answer for a second or more while a radio link comes up. Opening waits in a thread of its own, and the
  list of outputs stays as it was.
- PipeWire neither ends a stream whose output vanished nor links it again. Two seconds without a request count as gone.
- PipeWire refuses an empty cookie, which the client of D1 sent when there was no cookie file. It now sends a blank one of
  the right length.

## Decisions

- **All Bluetooth outputs on Linux, not only LE Audio ones**: a label needs an output to stand on, and the user gains the
  same list as on Windows and macOS.
- **The sound never moves to another output.** Headphones that disconnect must not make the laptop's speakers play.
- **Hearing aids over ASHA aren't LE Audio**, and count as classic Bluetooth.
- **macOS says "Bluetooth LE" for some devices.** They count as Bluetooth, not as LE Audio, which macOS doesn't have.

## Not tested

Real devices on any system; the delay; Windows' device tree for real LE Audio devices, which was built from Microsoft's
documentation; a real pair of earbuds.

## Licences

No new dependency.
