# Implementation Report: A2 legacy scaffolding cleanup

## Summary
The unused scaffolding in `crates/core` is gone: ten modules, half of `latency.rs`, and
their tests. B2 can define the IAMF source on top of `crates/iamf` with nothing old in the
way. The engine, the outputs and the saved setup format are unchanged.

## Removed
| Item | Why it was dead | What to use |
|------|-----------------|-------------|
| `ble` | `scan()` returned nothing; no Bluetooth code behind it | C8 builds fresh |
| `ffmpeg`, `pipeline` | `StubDemuxer`/`StubDecoder` returned silence | B2 owns the API |
| `iamf` | Decoder returned silence; object mapping copied its input | `crates/iamf`; `render`, `vbap`, `hoa` |
| `transport`, `jitter` | bincode-f32 "RTP" with no presentation time | `speaker_proto`, `speaker`, `sink::aes67` |
| `sync` | One-shot offset clocks named PTP and NTP, no protocol | `clock`, `timesync`, `ptp` |
| `network`, `fec` | Sender and receiver nobody opened; empty mDNS | `sink::rtp` |
| `control` | An in-memory queue | `speaker_proto` |
| `latency`: compensator, speaker buffers | Built on the legacy clock | `LatencyBudget`, `align` (kept) |
| `bincode`, `uuid` in `crates/core` | Only the modules above used them | |
| Docs page `processing/codec_integration.md` | A guide to filling in the stubs | `processing/codecs.md`, rewritten |

The three fuzz targets covered removed code. They are replaced by targets for the speaker
protocol, time-sync and PTP parsers.

## Behaviour
- `POST /api/v1/speakers/discover` still answers 202 and still does nothing, as before. It
  is now marked deprecated and documented that way.
- `audio-ninja speaker discover` explains that speakers join by themselves. It no longer
  calls the daemon.
- The TUI's Speakers screen no longer offers a `d` key, which did nothing.
- No config change. The public Rust API of the `audio-ninja` crate loses the modules above.

## Outside the card's Touches list
`fec`, `jitter`, `pipeline`, `control`, `latency`, the fuzz targets, the discovery field in
`daemon/src/engine.rs`, and the CLI/TUI wording. `pipeline`, `jitter` and `latency` cannot
build without the listed modules, and H4's card expects A2 to remove FEC; `control` was
removed under the phase goal. Agent Rule 6 leaves such a PR for the maintainer to merge.

## Validation
- `make dev` (fmt, clippy, 541 tests, GUI included) passes on Linux.
- `cargo clippy` and `cargo test --workspace --all-features` without the GUI: pass.
- `cargo doc` with `-D warnings`, the docs site build, and `cargo check` of the fuzz crate:
  pass. The fuzz targets were compiled, not run.
- By hand: a daemon with a null output loads and plays a WAV file; `sinks list`, `speaker
  discover` and the deprecated route answer as described. Simulation only, no hardware.
- The CLI end-to-end tests failed now and then with "Connection refused": their wait for the
  daemon took any accepted connection as ready. Seen in the unchanged helper (1 of 27 runs);
  it now waits for an HTTP answer. Test-only change.
- `rg -i 'placeholder|stub' crates/*/src` finds nothing.
- New test, seen failing first: `test_speaker_discover_says_how_speakers_join`.

## Licences
No new dependency; two removed.

## Left for other phases
- `GET /speakers` and `/speakers/{id}` read a registry nothing fills, so they are always
  empty. Real outputs are in `GET /sinks`. Worth a decision before J1 builds on them.
- `GET /info` lists "IAMF" as a feature although playback isn't wired up (true after B2).
- "System Audio Loopback" is in the input list but can't be opened (D1).
- `firmware_update.md` describes a system that was never built; it now says so (H5/H6).
