# Plan: N1 Noise compensation

- **Card**: N1 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/N1-room-noise`

## Steps

1. `room_noise/` in the core: a frequency-domain adaptive filter over everything the speakers play, the noise in six
   bands as the lowest level of the last seconds, and a slow boost with a limit.
2. The engine hands every block it plays, with its time, to whoever follows, and adds the boost to the volume. Never
   above full volume.
3. A thread of the daemon with a microphone: brings both onto one clock, asks the engine for the boost, and says what it
   hears. The microphone is open only while something plays.
4. `GET` and `POST /room-noise`, `audio-ninja room-noise`, **Room noise** in the Sound view.
5. Tests in calculated rooms, and one through the daemon with a simulated microphone. Benchmark. Docs.

## Not in N1

The phone as the microphone (L7). Turning down in a quiet room. Anti-noise (N4).
