# Plan: C3 Bluetooth and stereo-zone labelling for local outputs

## Summary
An output of this computer that is Bluetooth is a stereo zone by default and gets the fold of the
whole layout. The user can make it one speaker of the layout instead; the engine then delays every
other output to match it. Any two-channel output can be marked as a stereo zone.

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase C3
- **Branch**: `feat/C3-bluetooth-outputs`
- **Builds on**: C1 (zones), A5/L3 (the fold), C11 (listeners), L4, J6 (Room view)
- **Used by**: C7, C12, J8 (Health)

## Design
- `core::sink::local`: `OutputSettings` (Bluetooth or not, use, latency) per sink id, kept while the
  device is away; `LocalOutput` in `SinkInfo::local`; a wrapper that fits one or two channels to the
  device. Works for `null` sinks too, so tests need no hardware.
- `core::sink::bluetooth`: macOS transport type, Windows enumerator name, names elsewhere.
- Engine: a `StartPlan` for each run. The budget is the latency of the slowest one-speaker output. The
  others hold back by the difference before their first frame, and the queue target grows by it, so
  the slow one never starves. A zone that is slower than the room is `behind_ms` late on purpose.
  Drift following works as before, measured against that plan.
- A pause drops what is queued and queues it again (as with network sinks), because the queues differ.
- Bluetooth outputs are never the master while a wired one is open.
- `POST /sinks/use`, `[[outputs]]` (optional, version 3 stays), `audio-ninja sinks use`, and the choice
  with its warning in the Room view's wiring form.

## Tests
- Names, defaults, channel fitting, settings and limits (core).
- Engine with a simulated 200 ms output: budgets match, both in time after start, pause and seek; the
  end is played out; live input; zone gets the full 5.1 fold and is late by its latency; start plan.
- API, restart, setups from before; CLI labels; Room view.
