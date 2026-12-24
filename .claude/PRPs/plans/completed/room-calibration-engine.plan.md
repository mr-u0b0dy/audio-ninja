# Plan: Room calibration in the engine (PRD phase 7, part 2)

## Summary
Measure every speaker through the real playback chain and a real microphone, and turn the
result into route corrections. One continuous recording covers all speakers: the engine plays a
log sweep on each speaker in turn, then on the first speaker again. Because the sweeps sit at
known frame offsets in one output stream, arrival differences don't depend on when recording
started. Measuring the first speaker twice exposes any drift between the input and output
clocks, and it is removed linearly. The `/calibration/*` API reports real progress and results,
and `apply` writes delay, trim and PEQ into the routes.

## User Story
As someone setting up speakers, I want to put a microphone at my seat and press one button, so
that every speaker is time-aligned, level-matched and its room peaks are cut.

## Metadata
- **Complexity**: Large
- **Source PRD**: `.claude/PRPs/prds/immersive-engine-and-speaker-sinks.prd.md`
- **PRD Phase**: 7 — Working calibration (part 2 of 3)
- **Estimated Files**: ~14

## Design

### Core (`audio_ninja`)
- `input::Recorder` trait (`sample_rate`, `finish(self: Box<Self>) -> Result<Vec<f32>>`, mono)
  and `input::open_recorder(device: Option<&str>, rate)`.
  - cpal implementation behind `audio-backends`. Device is picked by `input_N` id (as
    `GET /input/devices` lists them), by name, or the default. It runs at the requested rate,
    takes channel 0, accepts f32, i16 and u16, and caps the recording at 10 minutes.
  - Without the feature it returns an error.
- `calibration::SweepSequence`: `new(speakers, sweep, rate, tail_s)` gives step start frames
  (speakers, then the first again), the total length and the signal at a level.
- `calibration::analyze_sequence(recording, &seq, rate) -> SequenceAnalysis`:
  - Deconvolve the whole recording once. The first arrival L0 is the peak before step 1.
  - For each step, the window starts at `start + L0 − 50 ms`; run `analyze_ir` on it. The
    absolute arrival minus the step start gives the offset.
  - Drift = (offset_last − offset_first) / (start_last − start_first); remove it from every
    offset.
  - Warn about any speaker more than 40 dB below the loudest (likely unplugged or muted).
  - Return `SpeakerMeasurement`s plus `drift_ppm` and `warnings`.

### Router
- `ChannelRouter::set_bypass(bool)`: measure the bare speaker, ignoring the current trim,
  delay and EQ.

### Engine
- The `Tone` gains `program: Option<SignalProgram>` (a signal plus (channel, start) steps) and
  `pos`. `tone_block` copies the signal into each step's channel.
- `Command::PlaySignal(signal, steps by speaker id, Reply<()>)`, with bypass on while it runs.
  `Command::OutputRate(Reply<u32>)` opens outputs as the tone does and returns the rate.
- `EngineSnapshot.measurement: Option<MeasurementProgress { played_frames, total_frames }>`.
- `Command::SetTap(Option<OutputTap>)`: appends every block written to the sinks, per sink and
  channel. It is used by the loopback recorder: measuring the engine's own output with no
  microphone (tests, chain checks).

### Daemon
- `calibrate.rs`: `CalibrationService` (status mutex, cancel flag, recorder factory) on
  `AppState.calibration`.
  - Runs in a std thread: output rate → sequence → start recorder → 200 ms pre-roll → play →
    poll progress and cancel → stop → finish → analyse → `solve_room`.
  - States: idle, measuring, analyzing, done, failed, cancelled.
  - `running` and `progress` stay in the status for the existing CLI and GUI.
- `apply`:
  - Manual routing: set trim, delay and PEQ on the measured speakers' routes.
  - Auto routing: create routes speaker i → master sink channel i, then set the corrections.
  - Persists the routes.
- API:
  - `POST /calibration/start` takes an optional JSON body
    `{speakers?, input_device?, sweep_seconds 1–10 (3), level_db −40 to −3 (−12)}` and
    returns 202.
  - `GET /calibration/status`.
  - `POST /calibration/apply` returns 200 with the routing, or 409.
  - `POST /calibration/cancel`.
- Remove the placeholder `EngineState.calibration`.

## NOT Building (this part)
- GUI view, CLI commands and dspconfig export (part 3).
- Multiple microphone positions (averaging); boost EQ; subwoofer crossover or phase.

## Tasks
1. Router bypass + test.
2. Core `SweepSequence` / `analyze_sequence` + tests: synthetic recording with a leading
   latency, room delays, 100 ppm drift and noise.
3. Core `Recorder` + `open_recorder` (cpal and stub).
4. Engine signal program, output rate, measurement progress, tap.
5. Daemon `CalibrationService`, API handlers, main.rs routes; remove the placeholder.
6. Daemon tests with a loopback recorder through the tap and a room model:
   - full run → delays, trims and EQ; apply → routes
   - errors: no layout, unknown speaker, already running, recorder failure, cancel
   - update the old api_tests for the new contract
7. openapi + reference docs; CI parity; report.

## Validation
- `cargo fmt --all -- --check`; both clippy configurations; the full test command (see report
  for the exact commands).
- On a real machine: run calibration with the default microphone against the local sink (if
  one is present).

## Risks
| Risk | Mitigation |
|---|---|
| Input and output clocks differ | Repeated reference step; linear drift removal |
| Recording rate ≠ output rate | Recorder opened at the output rate, or it fails with a clear error |
| Test run time (real-time null sink) | 1 s sweeps, 3 speakers ≈ 8 s |
