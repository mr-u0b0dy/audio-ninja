# Plan: C4 Opus for native RTP and Snapcast, FLAC for Snapcast

## Summary
A network speaker or Snapcast client can be sent Opus (or, for Snapcast, FLAC) instead of
16-bit PCM. The codec is chosen per sink, saved, and can change while playing. A coded
speaker stays in step with uncompressed and local ones.

## User Story
As someone with several speakers on Wi-Fi, I want them to take a fraction of the bandwidth,
so that they stop dropping out, without them drifting apart from my wired speakers.

## Metadata
- **Complexity**: Medium
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: C4
- **Branch**: `feat/C4-opus-rtp-snapcast`
- **Used by**: C10 (ESP32 firmware), C11 (render modes for speaker clients)

## Sources
- RFC 6716 (Opus), RFC 9639 (FLAC, already in `crates/core/src/flac.rs`).
- Snapcast's `doc/binary_protocol.md` for the FLAC and Opus codec headers. No Snapcast code.

## Design
- `crates/core/src/sink/codec.rs`: `SinkCodec` (`pcm`, `flac`, `opus`), `CodecStatus`, and the
  coders. `OpusStream` cuts engine blocks (1024 frames) into 20 ms frames, resamples to 48 kHz
  with the existing `Resampler` when needed, and stamps each packet with the time its first
  *decoded* frame is due: the encoder's look-ahead (312 frames) earlier than its input. A gap
  in the timeline ends the run; `end_of_stream` pads and sends the tail.
- Encoder: `opus-pure` (already the decoder since D2), 96 kbit/s per channel, constrained VBR.
- Native protocol, still version 1: payload type 97 is one Opus packet; `hello` gains an
  optional `codecs` list. A speaker that lists no `opus` gets PCM whatever was chosen, so old
  speakers keep working. A codec change is a new epoch.
- `audio-ninja-speaker`: `Playout` decodes in order as it writes, conceals lost packets with
  the decoder, resets it at every run.
- Snapcast: the slot's format (rate, codec) is changed under one lock with the codec header it
  sends, so a header always describes the audio after it. The sink changes over on its next
  write.
- `SpeakerSink::end_of_stream` (default: nothing), called by the engine when a source ends.
- `SinkInfo.codec` (only on these sinks), `sink::set_codec`.
- Daemon: `POST /api/v1/sinks/codec`; `[[codecs]]` in the setup file. Additive with an
  old-format test, so no new config version. The codec is stored as text: a name this version
  does not know costs that setting, not the file.
- CLI: `audio-ninja sinks codec <sink> <codec>`; `sinks list` shows it.

## Tests
- Unit: timing and quality of Opus at 44.1, 48 and 96 kHz against the input, gaps, short FLAC
  pieces, packet layout and refusals.
- `crates/core/tests/sink_codec_tests.rs`: both sinks over real sockets, decoded and compared
  with the input; old speakers; codec change; flush; loss; broken packets; bandwidth; the
  stock `snapclient` playing every codec (skipped where it is not installed; CI's Linux job
  installs it).
- `crates/daemon/tests/speaker_routing_tests.rs`: change to Opus while playing, still on time.
- `crates/daemon/tests/sink_codec_api_tests.rs`: API, errors, restart.

## Done when (card)
- Round-trip tests with stock snapclient where available in CI, or protocol fixtures.
- Bandwidth numbers recorded in the report.
