# Report: N1 Noise compensation

- **Plan**: [N1-room-noise.plan.md](../plans/completed/N1-room-noise.plan.md)
- **Branch**: `feat/N1-room-noise`
- **Status**: built and tested in calculated rooms only. G3 tries it in a real one

## What was built

- **`crates/core/src/room_noise/`**: `RoomListener` (the model of the room and the noise), `RoomFollower` (joins what was
  played and what was heard in time), `Boost`, `Lifter`.
- **The engine**: `follow()` hands out what is played; `set_lift()` makes it louder on top of the volume.
- **`crates/daemon/src/room_noise.rs`**: the service, `GET`/`POST /api/v1/room-noise`, `[room_noise]` in the setup file
  (absent while unchanged, so the file's version stays).
- **Room noise** in the Sound view with the live readout; `audio-ninja room-noise`.

## "Done when" check

`crates/core/tests/room_noise_tests.rs`: two speakers with echoes of 0.4 s, a microphone with its own hiss, a volume of
−20 dB, and at most 6 dB louder.

| What happens | How much louder it plays |
|---|---|
| A song with quiet verses, or a voice, and no noise | 0 dB all the time |
| A fan for 12 s, 10 dB louder than the music where speech is | From 0 to 6 dB: starts after 4 to 5 s, there after 11 s. Below 2 dB again 21 s after it stops |
| A fan 16 dB below the music | 0 dB |
| A steady sound, then a steady fan 6 dB below it | 0 dB, then 5.8 dB without moving |
| Somebody talks in the room, or knocks | 0 dB |
| The volume goes up and down by 12 dB | 0 dB |
| The microphone is moved | 0 dB; it learns again for up to 20 s |
| The microphone's clock runs 80 ppm fast, and its sound arrives up to 6 ms late by turns | Below 1 dB without noise, above 3 dB with it |

`crates/daemon/tests/room_noise_tests.rs` plays through the real engine in real time with a simulated microphone: the
output gets twice as high (6 dB) once noise is turned on.

One block of 21.3 ms on one core of a 4-core x86-64 cloud computer (`cargo bench -p audio-ninja -- room_noise`):

| Channels | Time | Share |
|---|---|---|
| 2 | 0.09 ms | 0.4 % |
| 6 | 0.22 ms | 1.0 % |
| 16 | 0.62 ms | 2.9 % |

The sound itself gets no extra delay. A Raspberry Pi wasn't measured.

## Decisions and deviations

- **Our own echo removal, not WebRTC's.** Here only the level of what is left counts, not how it sounds, and what up to
  16 speakers play is known separately, with its time. AEC3 takes one or two reference channels and would add a C++
  build on every system. `rustfft` was there already, so nothing new is needed.
- **Two models of the room.** One learns all the time, which noise and voices disturb. The other is used, and replaced
  only once the first is better. When it gets much better at once, the room has changed, and nothing is judged until
  that is over.
- **The noise is the lowest level of 4 s**, so that talking doesn't count. The price is a start 4 s late.
- **Measured from the quietest since it was turned on**, because a microphone doesn't tell how loud a room is.
- **The boost comes after the limiter**, with the volume, and the two never pass full level together.
- **In Night mode at most 3 dB.** The mode has no switch of its own: it is recognised by its compression.
- **Voices** are lifted by a filter around 2 kHz on all channels, not on the centre: most music has none.
- **Refused for Cast, DLNA and HTTP streams**, whose delay nobody knows, and in Headphones mode.
- **No microphone is opened while nothing plays**, though that would be the best time to hear the noise.

## Known limits

- Never tried with a real microphone or room. Speakers that distort leave more of the music behind.
- A microphone that adjusts its own level (automatic gain) spoils it. The docs say so.
- A noise that was there when it was turned on doesn't count.
