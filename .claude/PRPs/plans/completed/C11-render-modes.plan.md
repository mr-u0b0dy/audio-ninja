# Plan: C11 Per-output render modes for speaker clients

## Summary
A network speaker can ask for what it wants to hear: one layout channel, a stereo mix of the
whole layout, or a headphone (binaural) mix of it. The daemon renders a mix only while
somebody asks for it. Speakers from before this keep playing the channel they are wired to.

## User Story
As someone watching a film with others, I want my headphones to get the whole room in time
with the picture, without rewiring the room's speakers.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: C11
- **Branch**: `feat/C11-render-modes`
- **Builds on**: C4 (Opus, `codecs` in `hello`), A5 (stereo-zone fold), L3 (the bed)
- **Used by**: K4 (phone as a speaker), C10 (ESP32), C12 (battery), J6 (Room view)

## Design
- `crates/core/src/listener.rs` (new): `RenderMode` (`channel:<speaker-id>`, `stereo_zone`,
  `binaural`), `ListenerRequest` (mode and facing) and `ListenerMix`, which turns the bed into
  what one request hears.
- Native protocol, still version 1, additions only:
  - `hello` gains optional `mode` and `facing` (degrees to the right of the front, default 0).
  - `welcome` gains `mode`: the request the daemon understood. A speaker that asked and gets
    none is talking to an older daemon and says so.
  - Payload types 98 (stereo L16) and 99 (stereo Opus), sent only to speakers that ask for a
    mix. PCM packets carry 240 frames, so they fit an MTU.
- Requests are not saved and never change the saved wiring:
  - a mix wins over a route to that speaker, which is silent until the speaker stops asking;
  - a route wins over a `channel:` request, because it has the trim, delay and EQ.
- Headphones: `SphericalHeadVirtualizer` with the layout's own directions, heights included.
- Engine: `Outputs::listeners`, next to the sinks. They join and leave while playing without
  reopening the room's outputs. One mix per distinct request, shared by its listeners.
- A calibration signal is not sent to listeners.
- API: `mode` on a sink, `listeners` in `GET /sinks` and in the `sinks` event. CLI: `sinks list`.
- `audio-ninja-speaker --mode` and `--facing`.
- UI: pending J6 (Room view).

## Tests
- Protocol round trips for every mode and payload type; hellos and packets from before C11.
- Mixes: left and right, heights, facing, LFE, no layout, bounded peaks.
- Sink and speaker over real sockets: stereo PCM and Opus, mono and stereo outputs, loss.
- Daemon: headphones join and leave while a file plays without disturbing the room; a wired
  old speaker keeps playing; route and request precedence; `GET /sinks`.
- Benchmark: one binaural client on 7.1.4.

## Done when (card)
- Protocol round-trip tests for each mode.
- An old-protocol speaker still plays its channel.
- A benchmark shows the cost of one binaural client.
