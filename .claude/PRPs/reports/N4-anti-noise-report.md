# Report: N4 Room anti-noise at the seat (experimental)

- **Plan**: [N4-anti-noise.plan.md](../plans/completed/N4-anti-noise.plan.md)
- **Branch**: `feat/N4-anti-noise`
- **Status**: built and tested in calculated rooms only. G3 tries it in a real one
- **Feature**: `anc`, off by default, so the downloads don't have it. CI builds and tests it with `--all-features`

## What was built

- **`crates/core/src/sink/overlay.rs`**: sound that the device's callback adds, past the engine.
- **`crates/core/src/anti_noise/`**: `hum` (steady tones from 30 to 200 Hz), `canceller` (measuring and cancelling, without
  devices), `clock` (times good to some 0.1 ms on devices whose clocks differ), `Session` (all of it on real outputs).
- **The engine**: `wired_speakers()` opens the outputs and hands out the wired ones with their overlays.
- **`crates/daemon/src/anti_noise.rs`**: the service, `GET`/`POST /api/v1/anti-noise`, `[anti_noise]` in the setup file
  (only the microphone, and absent without one, so the file's version stays).
- **Hum at your seat (experimental)** in the Sound view, only if the build has it; `audio-ninja anti-noise`.

## "Done when" check

`crates/core/tests/anti_noise_tests.rs`: two speakers with echoes of half a second, an output 60 ppm fast and a microphone
40 ppm slow, sound that arrives up to 8 ms late by turns, and hiss.

| What happens | What it does |
|---|---|
| A tone of 60, 73.4, 100 or 120 Hz | Starts after 14 to 17 s. 33 to 48 dB less after 10 s more, 36 to 42 dB after 30 s |
| Three tones whose frequency wanders by 0.03, 0.06 and 0.09 Hz in 25 s | 24, 18 and 13 dB less after 40 s |
| The speakers' wires are swapped while it plays | Stops after 0.26 s. Until then at most 6.2 dB louder than the hum alone |
| The speakers get three times as loud | Stops after 0.29 s, at most 6.2 dB louder |
| The microphone is unplugged | Stops within 0.3 s |
| The hum ends | Turns itself down, and stops |
| No hum, but hiss and a voice-like sound | Never plays anything |
| The speakers are too weak, or can't be heard | Says so, without ever playing above its cap |

Once it stops, the output is silent 60 ms later (`overlay.rs`, for closing, for music that starts and for a stall).

`crates/daemon/tests/anti_noise_tests.rs` runs it in real time through the engine with a simulated microphone: a hum of
99.7 Hz gets at least 15 dB quieter, and music that starts silences it (68 ms here; the test allows 300 ms).

It takes 0.1 % of one core of a 4-core x86-64 cloud computer for two speakers at 48 kHz. A Raspberry Pi wasn't measured.

## Decisions and deviations

- **The speakers are measured with the hum's own tones**, not taken from calibration. Calibration keeps levels and delays,
  not the phase at one frequency through the very streams that are open now.
- **Only while nothing plays.** The microphone can't tell a hum from the bass of the music, and the card doesn't ask for
  it. So Room noise, which listens only while something plays, and this never want the microphone together; it waits until
  Room noise has closed it. It waits for calibration and the speaker search too.
- **Off at every start.** Only the microphone is saved, because nobody should be surprised by it.
- **The caps are fixed**: 3 dB above the hum at the microphone, −18 dBFS on a channel.
- **Output latency**: the outputs keep their usual buffers. For a steady tone the delay doesn't matter, it only limits how
  fast the weights may follow. About 0.2 s is queued, which the 60 ms fade doesn't wait for.
- **No new dependencies.**

## Known limits

- Never tried with a real hum, microphone, speaker or room.
- A hum that the microphone's cable picks up from the mains isn't in the room, and would be "cancelled" by making one. The
  guide says how to notice.
- Talking beside the microphone stops it for some seconds.
- It looks for hums when it starts, not for new ones while it cancels.
- App End to End runs a daemon without the feature, so the section has unit tests but no picture.
