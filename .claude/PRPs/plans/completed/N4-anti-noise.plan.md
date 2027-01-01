# Plan: N4 Room anti-noise at the seat (experimental)

- **Card**: N4 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/N4-anti-noise`

## Steps

1. `sink/overlay.rs`: a way past the engine into the callback of a wired output. It fades out by itself when it is closed,
   when the engine plays, or when whoever feeds it stalls, and it caps every sample.
2. `anti_noise/`: find steady tones, measure each speaker at the microphone at just those frequencies, and cancel each
   tone with one adaptive complex weight. Stops for everything that could make it loud.
3. The daemon: a thread with the microphone that works only while nothing plays and nothing is measured. Off at every
   start, and for good after three failures. `GET` and `POST /anti-noise`, `audio-ninja anti-noise`, a section in the
   Sound view that is there only if the build has it.
4. Tests in calculated rooms without real time, and one through the daemon in real time. Docs.

## Not in N4

Cancelling while music plays. Broadband noise. A real room (G3).
