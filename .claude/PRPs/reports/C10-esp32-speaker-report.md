# Report: C10 ESP32 speaker firmware

- **Plan**: [C10-esp32-speaker.plan.md](../plans/completed/C10-esp32-speaker.plan.md)
- **Branch**: `feat/C10-esp32-speaker`
- **Status**: built for ESP32-S3 and ESP32, and used on emulated boards. No real board yet.

## What was built

- **`crates/proto`**: the speaker protocol, the clock and the time-sync packets, shared by the core and the boards.
- **`crates/board-speaker`**: the speaker without its board. Setup page with captive portal, settings, mDNS, session, clock
  following, decoding and playing in time.
- **`firmware/esp32-speaker`**: Rust on ESP-IDF 5.5.7 with `esp-idf-svc`. `build.sh` makes one file per chip, written from
  address 0, about 1.5 MB. The settings are behind it, so a newer file keeps them.
- **Opus is the C library** that `crates/iamf-sys` has, in fixed point. LLVM's Xtensa backend can't compile `opus-pure`
  ("Cannot select" in its decoder), with any version tried. The decoder is behind a trait, and the tests on a computer
  use `opus-pure`.
- **CI**: `.github/workflows/esp32.yml`, for pull requests that change it and for releases.

## What was tested

| What | Where | Result |
|---|---|---|
| Playing in time, 60 ppm clock error, over UDP from the real sink | Computer, `tests/daemon_tests.rs` | Clicks within 1 ms of when they were due |
| Setup page, redirect, a refused pin, saving, restart | Emulated, both chips | Works |
| One speaker, PCM and Opus | Emulated ESP32-S3 | 0.2 ms from due by its own account, nothing lost |
| Stereo mix, PCM and Opus | Emulated ESP32 | Within 0.2 ms, 45 KB of memory free at the least |
| Processor for stereo Opus | Emulated ESP32, counting instructions | About a fifth of one core at 250 million instructions per second. Not a measurement of a chip |

## What is not known

- **Wi-Fi**: the emulator has none. On the ESP32 its memory has to fit into what is left, which looks tight. The ESP32-S3
  has more room, so the guide recommends it.
- **I2S, pins, sound**: compiled, never run.
- **Timing on a real chip**: `LATENCY_MS` and the sizes of the buffers are estimates.

## Found on the way

- Espressif's Rust 1.99.0.0 can't build the standard library for these chips, so the version is fixed at 1.98.1.0.
- The emulated board showed a stack that was too small after a minute, packets lost at the start of a stream, and a setup
  page that was announced before it answered. All fixed.
