# Implementation Report: B2 IAMF demux/decode source

## Summary
IAMF files play. `POST /transport/load-file` (and `audio-ninja transport load-file`)
accepts standalone `.iamf` streams and MP4 files with an IAMF track, plain or
fragmented, with Opus, FLAC or LPCM audio. Length and position are exact and seek is
sample-accurate. The stream is decoded to its own largest speaker layout; fitting it
to the user's layout is B3. AAC-LC streams are refused (not built in B1).
**Tested in simulation only** (null output, AOM conformance vectors).

## What was built
- `crates/core/src/decode.rs`: `FileDecoder` now dispatches to a backend chosen from
  the file's contents. The symphonia code is unchanged, moved into `SymphoniaSource`.
- `crates/core/src/decode/iamf.rs`: `IamfSource`.
  - OBU header scan at open (payloads skipped): descriptors, then temporal units. A
    unit starts at a temporal delimiter, a non-audio OBU after audio frames, or an
    audio frame whose substream repeats. A second IA Sequence or a cut-off OBU ends the
    scan.
  - Length = sum over units of `num_samples_per_frame` − trim at start − trim at end.
    Matches libiamf's own output on every vector.
  - Decoding: units are read from disk one at a time into libiamf (`i32` output,
    converted to `f32`); `flush` at the end. Corrupt units are skipped.
  - Seek: a fresh decoder (descriptors + units from `target unit − 3 × roll distance`),
    frames before the target dropped. Seek to or past the end ends the stream.
  - Decode layout: largest channel-based element (mono … 7.1.4, 3.1.2; binaural as
    stereo); 7.1.4 for scene- or object-based elements and expanded layouts.
  - `MediaInfo.codec`: `iamf/opus`, `iamf/flac`, `iamf/lpcm`.
- `crates/core/src/decode/iamf/mp4.rs`: ISO BMFF reader for the `iamf` sample entry
  (`iacb` descriptors) and sample ranges from `stsz`/`stsc`/`stco`/`co64` and from
  `moof`/`traf`/`tfhd`/`trun`. Only `moov` and `moof` are read into memory.
- `crates/core/Cargo.toml`: feature `iamf` (default) → optional `audio-ninja-iamf`.
- Tests: `crates/core/tests/iamf_decode_tests.rs` (11), unit tests in the two new
  modules (8), `crates/daemon/tests/iamf_playback_tests.rs` (5).
- Docs: `processing/iamf_decoder.md` (new "Playing IAMF files" section, warning box and
  table updated), `processing/codecs.md`, `api/reference.md`, `openapi.yaml`,
  CHANGELOG, PRD status row.

## Card check ("Done when")
- An IAMF test file plays through the null sink in tests with correct duration and
  position: `iamf_file_plays_to_its_exact_end` loads the AOM Opus vector (24 000
  frames after trimming), plays it on the null output and ends Stopped at position
  24 000 with no underruns; `iamf_in_mp4_plays_to_its_end` does the same for an MP4.
- Seek supported: yes, sample-accurate (LPCM checked bit-exact at six targets; Opus
  over 60 dB SNR against a one-shot decode).
- `POST /transport/load-file` accepts it: yes, no route change needed.

## Decisions and findings
- **libiamf delays its output 5 ms and gives it back at `flush`**; its output is
  already aligned to the stream start, so totals match without our own compensation.
- **Opus needs more than the roll distance after a seek.** With the spec's 4 frames
  (80 ms) before the target, the output there is only ~20 dB from a full decode and
  settles over ~100 ms; with three times that (240 ms) it is over 60 dB from the start.
  So seek uses 3 × roll distance (`PREROLL_FACTOR`). LPCM and FLAC have roll 0.
- **The Opus vector is 14 dB SNR (31 dB PSNR) from AOM's reference render** with the
  bundled Opus build, but bit-identical to libiamf's one-shot decode, so the source
  adds no error. The test checks both (PSNR ≥ 30 dB as in `crates/iamf`).
- **libiamf limiter off** keeps LPCM bit-exact with the reference and avoids limiting
  twice; the engine's headroom stage still applies.
- **Shared files**: `decode.rs` is restructured only by moving the symphonia code
  into a private struct; the public API (`FileDecoder`, `MediaInfo`, `DecodeError`) is
  unchanged. No change to `api.rs`, the CLI, the engine or the persisted config.

## Licensing
- No new crates. `audio-ninja-iamf` is in the workspace (B1, BSD-3-Clause-Clear C code
  already listed in `NOTICE`).
- New test data: `crates/core/tests/data/iamf/test_000003_f.mp4` and
  `test_000032_s.mp4` from AOMediaCodec/libiamf v2.0.1 `tests/`, BSD-3-Clause-Clear,
  the same source and licence as the B1 vectors (`README.md` beside them).

## Not done / follow-ups
- Rendering to the user's layout, mix presentation choice, loudness metadata: B3.
- Real speakers and long real-world files: not tried (simulation only).
- Open scans the whole file's OBU headers once; on very large files on slow disks
  that adds load time (it runs where symphonia's probe already runs).
