# Plan: L6 measured speaker positions

- **Card**: L6 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/L6-measured-positions`

## Steps

1. The analysis of a sweep also says when the first sound arrives, which an echo may be louder than.
2. The engine leaves the timing of an output alone while speakers on it are measured against each other.
3. `placement.rs` in the core: distances from arrivals and one known distance; directions from arrivals at the seat and at
   two more places, with how sure they are, and an error for each way it can go wrong.
4. Tests in calculated rooms with walls, noise, clock drift and a microphone that isn't quite where it should be.
5. The daemon continues a finished calibration: `/placement` measures from more places, suggests, applies, and undoes.
6. The simulated microphone hears speakers that stand somewhere, from wherever it is.
7. The app: a part of Calibrate, after the corrections. The command line: `audio-ninja positions`.
8. Docs, and an end-to-end test in the browser.

## Not in L6

The phone as the microphone (L7). Heights, radio ranging, and doing without the tape (L8). Following the listener (L9).
Speakers on several outputs at once.
