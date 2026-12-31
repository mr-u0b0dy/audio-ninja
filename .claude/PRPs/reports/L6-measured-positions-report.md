# Report: L6 measured speaker positions

- **Plan**: [L6-measured-positions.plan.md](../plans/completed/L6-measured-positions.plan.md)
- **Branch**: `feat/L6-measured-positions`
- **Status**: built and tested in calculated rooms only. G3 is to verify it with a real microphone

## What was built

- **`crates/core/src/placement.rs`**: `distances` and `directions`. No audio in it, only arrival times.
- **`direct_s`** beside `arrival_s` in a speaker's analysis: the first peak that is at least 0.4 of the largest one, up to
  15 ms before it. The corrections still use the largest peak.
- **An output keeps its timing while it is measured.** The engine skips or repeats single frames to follow the computer's
  clock, once an output is 0.3 ms off. That is 10 cm. It doesn't while a measurement plays on one output alone.
- **`/api/v1/placement`** and the event topic `placement` (`crates/daemon/src/placement.rs`).
- **Where your speakers stand** in Calibrate, and `audio-ninja positions`.

## Decisions

- **One distance comes from a tape.** A recording begins at an unknown moment, and nobody knows how long the output and the
  microphone take, so arrivals only give differences. The bend of the sound over half a metre would give the distance too,
  but a microphone that is put down 3 cm off spoils that. The card has the distance "from the measured delay": this is
  how much of it the delay holds.
- **Two more places, right and in front.** With one, front and back can't be told apart for any speaker, and there is one
  unknown more than there are measurements.
- **Only speakers of one wired output are compared.** Two outputs start up to 0.3 ms apart, and network speakers keep time
  no better. That is 12° at half a metre. The others get a reason instead of a guess.
- **Heights are the layout's.** Two level places can't measure them. An error of 10° in them is part of the "±".
- **The mirror image**: two speakers fit in front and behind. The layout decides if it is at least 30° nearer to one, and the
  app says so. If the result fits the layout's mirror image better than the layout, it is refused: then the microphone was
  on the wrong side, or two speakers are swapped.
- **A speaker that doesn't fit** is left out only while five others agree. With fewer, some answer fits too often, so there is
  none.
- **Nothing is marked as measured in the saved layout.** "Estimated" stands beside a direction before it is saved. A mark in
  the file would be a change of its format, and nothing would read it. L8 can add it if it needs it.
- **Undo is kept by the daemon**, until the layout changes in another way or the daemon stops.

## How close it came

Three rooms with walls that echo (up to two bounces), 24 runs each: a living room with five speakers, a small room with two,
and six speakers with two overhead and one whose echoes are louder than itself. In each run the microphone was up to 2 cm off
at the two other places, the tape 1 cm off, the clocks up to 60 ppm apart, and the room 5 °C warmer than assumed.

| | Asked for | Worst of 72 runs |
|---|---|---|
| Distance | 5 cm | 2.0 cm |
| Direction | 10° | 4.7° |

CI runs one of the 24 for each room (`crates/core/tests/placement_tests.rs`). With the microphone up to 2 cm off **and** each
arrival up to 1 cm off by chance, five speakers stay within 10° in 300 of 300 tries, and speakers overhead in 190 of 200.

Also tested: the whole way over HTTP with the simulated microphone (`crates/daemon/tests/placement_tests.rs`), and in Chromium
(`crates/gui/ui/e2e/placement.spec.ts`).

Not tested: a real room, a real microphone, people with a tape.

## Known limits

- An active speaker that takes time to work on the sound seems farther away: 1 ms is 34 cm. Nothing in the recording tells.
  The page in the docs says so.
- The calculated speakers are points that sound the same in every direction. A real one is as large as the error.
- Somebody who doesn't face the front when putting the microphone down turns the whole room by that angle.

No new dependencies.
