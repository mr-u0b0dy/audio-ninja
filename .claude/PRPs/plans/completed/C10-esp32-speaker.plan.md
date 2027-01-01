# Plan: C10 ESP32 speaker firmware

An ESP32-S3 or a first ESP32 with an I2S amplifier or DAC becomes an Audio Ninja speaker: one file to write to it, and a
page to set it up with a phone.

## Steps

1. **Share the protocol**: `speaker_proto`, `clock`, the time-sync packets and the battery charge move from `crates/core`
   to `crates/proto`, which has no async runtime and builds for the chips. The core re-exports them.
2. **Everything that doesn't need a board** goes into `crates/board-speaker`, with tests on a computer: what to play when,
   decoding, following the daemon's clock, the session, mDNS, the settings and the setup page.
3. **The firmware** (`firmware/esp32-speaker`, a workspace of its own): Wi-Fi, I2S, NVS, the button, threads.
4. **Playing in time**: a board can ask when each I2S buffer is heard. So each buffer is filled for that moment from a ring
   that is addressed by the daemon's time, instead of pushing packets into a queue.
5. **Try the whole firmware** on Espressif's QEMU with a real daemon, with a network card instead of Wi-Fi and an output to
   nowhere instead of I2S.
6. **CI** builds both chips and runs that, only when something in it changes. Releases get the files.
7. **The guide**: boards, parts, wiring, writing the file, setting it up, what was not tested.

## Not in it

- **Updates over the network.** They need a signature that the board checks, and so a key that the maintainer keeps.
  Without one, anybody on the network could change what the board runs.
- Battery charge, the headphone mix, fast memory (PSRAM), a flashing page of our own.
- Measurements on real boards: G1 and G2.
