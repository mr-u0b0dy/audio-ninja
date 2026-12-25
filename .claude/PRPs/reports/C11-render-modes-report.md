# Report: C11 Per-output render modes for speaker clients

- **Plan**: [C11-render-modes.plan.md](../plans/completed/C11-render-modes.plan.md)
- **Branch**: `feat/C11-render-modes`
- **Status**: built and tested in simulation / loopback only. No headphones, phone or Wi-Fi
  network was tried, and nobody has listened to the headphone mix.

## What was built

- **Mixes** (`crates/core/src/listener.rs`): `RenderMode`, `ListenerRequest` and `ListenerMix`,
  which turns the bed (one channel per layout speaker) into one channel, a stereo mix or a
  headphone mix. `SphericalHeadVirtualizer::for_speakers` places the virtual speakers where the
  layout has them, heights included, in place of the fixed 1 to 8 channel orders.
- **Protocol** (still version 1): `mode` and `facing` in `hello`, `mode` in `welcome`, payload
  types 98 (stereo PCM, 5 ms packets) and 99 (stereo Opus, 192 kbit/s).
- **Daemon side** (`sink/rtp.rs`): `RtpServer::listeners`, `request`, `open_listener`.
- **Speaker side** (`speaker.rs`, `audio-ninja-speaker`): `--mode`, `--facing`; stereo on
  outputs of any width.
- **Engine** (`audio_engine/listeners.rs`): listeners are fed next to the sinks. They join and
  leave while playing and the room's sinks stay open. Equal requests share one mix.
- **API and CLI**: `listeners` in `GET /sinks` and in the `sinks` event, `sinks list`.

## Cost of one listener

`cargo bench -p audio-ninja --bench main_benchmarks -- listener`, release build, one core of a
cloud x86-64 machine, a block of 1024 frames (21.3 ms at 48 kHz) of 7.1.4:

| Mix | Time per block | Share of a core |
|---|---|---|
| `binaural` | 176 µs | 0.8 % |
| `stereo_zone` | 2.0 µs | 0.01 % |

Sending is extra: Opus coding was 0.34 % of a core per channel in C4's measurement. With no
listener the engine looks for one ten times a second and does nothing else.

## Decisions and deviations

- **The request is the switch.** A client that asks is served, without a step in the daemon.
  That is what the card and K4 describe. It means that anyone who can reach the speaker port can
  hear a mix of what plays; the port is off by default and the guide says so. Pairing or a token
  for speakers would be a phase of its own.
- **Not saved, and no route is made.** A mix goes before a saved route, which waits; a route goes
  before a `channel:` request, because it has trim, delay and EQ. The API refuses a new route to
  a speaker that asks for a mix, so headphones never show up as a room speaker.
- **"Its own listener-orientation default"** is `facing`: 0 (the layout's front) for every mode
  unless the client says otherwise, separate for each listener. Nothing moves it while playing
  yet; a head tracker or L9 can send a new value in the next `hello`, which restarts that
  listener's stream.
- **Mixes are limited, not scaled down**: each speaker has the level it has in a stereo pair, and
  a limiter that treats both sides alike catches the sum. The existing headphone render scales
  by channel count instead, which would make 7.1.4 much quieter than stereo.
- **No second headphone render**: when the room itself plays the binaural render, both mixes pass
  that on.
- **A live input restarts once** when a listener makes the sending lead longer than what the
  input started with. Files and streams play on.
- **The room in auto mode** renders the whole layout while somebody listens and folds that for
  the sink, as it already does for stereo zones (L3).
- **Shared code touched**: engine (`Outputs::listeners`, `mixes_layout`), `probe_wired` for
  routes, `Payload` variants. No config change.

## Fixed on the way

The speaker's playout took the number of frames a sink accepted for a number of samples, so on
an output with more than one channel it fell out of step after the first run. The end-to-end
test showed 105 ms after a pause without the fix. The tests had only used one-channel outputs.

## Left to others

- **UI: pending J6** (Room and layout editor). `listeners` has what it needs: id, name, mode,
  facing and why a listener hears nothing.
- **K4** asks through `SpeakerConfig::request`. Changing it means starting the `Speaker` again.
- **I1** (measured HRTFs) can replace the head model inside `ListenerMix`.

## Dependencies and licences

None added.

## Needs a human

- Listen to the headphone mix, and to its level against the room.
- Wi-Fi: dropouts and sync of stereo PCM (about 1.6 Mbit/s) and stereo Opus.
