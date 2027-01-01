# Report: C8 Auracast broadcaster (experimental)

- **Plan**: [C8-auracast.plan.md](../plans/completed/C8-auracast.plan.md)
- **Branch**: `feat/C8-auracast`
- **Status**: built, and tried with an emulated Bluetooth controller. No real adapter has broadcast and nobody has heard it:
  that is G2, with the controller's model

## What was built

- **`crates/core/src/auracast/`**: what is broadcast and its limits (on every system), and on Linux with the feature
  `auracast` a thread that sets it up and keeps it up: `linux.rs` (the file for WirePlumber, the order of things),
  `bluez.rs` (the adapter and the advertisement).
- **`system_audio/pulse/broadcast.rs`**: finds the two sides that PipeWire makes, and joins them.
- **The daemon**: `GET` and `POST /api/v1/auracast`, `[auracast]` in the setup file, the code in `auracast-code` beside it
  for the user alone. `audio-ninja auracast`. A section in Settings that only shows where the daemon can broadcast.
- **Bluetooth outputs on Linux that aren't there** can be wired and be zones. So a speaker that is off when the daemon
  starts doesn't take the other saved zones with it, and the broadcast, which needs a few seconds, finds its zone.

## Done when

| Item | Result |
|---|---|
| Builds with and without the feature | CI tests all systems with it. Its App End to End job builds and runs the daemon without |
| Unit tests on configuration and the PipeWire node setup with a mock | `auracast/`, `broadcast.rs`, `auracast_tests.rs` (daemon), `Settings.test.tsx` |
| G2 records a run with real receivers and the controller model | Open |

## Tried by hand

In the virtual machine of C7 (Linux 7.0, BlueZ 5.85, PipeWire 1.6.2, WirePlumber 0.5.13), with the emulated controller of
BlueZ. Turned on through the API with a name and a code, the log of the controller shows:

- one advertisement with the Broadcast ID, the public announcement and the name; the periodic one with two LC3 streams at
  48 kHz and 40 ms of presentation delay
- an encrypted group of two streams, and audio sent on both
- left only on the left one, right only on the right one

PipeWire reports 90 to 100 ms. The computer's default output stays what it was. Each of these goes on the air with a whole
announcement again: another name and no code, off and on at once, a restart of the daemon, a daemon that was killed. Turned
off, the file and the outputs are gone, and so is the broadcast.

## Found on the way

- The kernel adds the Broadcast ID to BlueZ's advertisement when the group starts. Registering the advertisement again
  while the old group is on the air removes the ID, and nobody finds the broadcast. So the old one has to end first.
- **Linux 7.0 doesn't end a broadcast of two streams.** `iso_sock_disconn` (`net/bluetooth/iso.c`) keeps the stream that is
  closed first, for whoever wants it back, and the group stays on the radio. Another one with other settings is refused
  ("Address already in use"). Where a good kernel ends it, BlueZ releases our advertisement: we wait five seconds for that,
  and else switch the adapter off and on. That disconnects all Bluetooth devices for a moment. Not reported to Linux.
- PipeWire 1.6.2 reads the key `adapter` of its broadcast settings wrongly. It is left out, so every adapter that can gets
  its pair of outputs; only the first is used.
- A new Bluetooth output becomes the computer's default one in WirePlumber. The file lowers the priority of these.

## Decisions

- **No `liblc3` and no broadcast code of our own.** PipeWire has both (`liblc3` is Apache-2.0), and it would want the adapter
  for itself.
- **The feature stays out of the releases** until it was tried on real devices, as the card says.
- **WirePlumber is only started again on the user's own action**, since that stops the computer's sound for a moment.
- **On the air while it is turned on**, not only while music plays: receivers lose a broadcast that ends.

## Not tested

Any real adapter or receiver, and so range, quality and the delay that one hears. A computer with systemd: in the virtual
machine a script stood in for `systemctl`. Hearing aids.

## Licences

No new dependency. The feature uses one more part of `zbus` (MIT).
