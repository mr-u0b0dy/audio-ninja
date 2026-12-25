# Plan: B2 IAMF demux/decode source

## Summary
Make IAMF files a playable source: `FileDecoder` (used by the engine and by
`POST /transport/load-file`) opens standalone `.iamf` streams and IAMF in MP4 through
the B1 libiamf wrapper, with exact length, position and seek.

## Metadata
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`
- **PRD Phase**: B2, IAMF demux/decode source (depends on B1, A2: both merged)
- **Branch**: `feat/B2-iamf-source`

## Key decisions
1. **One `FileDecoder`, two backends.** The engine holds `Source::File(FileDecoder)`;
   keeping that type and dispatching inside it means no engine or API change. The
   symphonia code moves unchanged into a private `SymphoniaSource`.
2. **IAMF lives in its own files** (`core/src/decode/iamf.rs`, `decode/iamf/mp4.rs`),
   so D2 (symphonia formats) can edit `decode.rs` with little overlap.
3. **Detection by contents**, not extension: an IA Sequence Header OBU with the `iamf`
   code, or an ISO BMFF file whose `moov` has an `iamf` sample entry. Other MP4 files
   fall through to symphonia (D2 may add AAC/ALAC there).
4. **Length and seek from an OBU scan at open.** libiamf has no index or seek. The
   scan reads OBU headers only, splits the stream into temporal units and counts
   frames per unit (`num_samples_per_frame` minus the unit's trimming). Seek starts a
   fresh decoder some units before the target and drops frames up to it.
5. **Decode layout**: the largest channel bed in the stream (7.1.4 for ambisonics or
   objects). B3 maps it to the room.
6. **libiamf limiter and normalisation off**: the engine has its own loudness and
   headroom stages; this also keeps LPCM bit-exact against the reference renders.
7. **MP4 reader written from the specs** (ISO/IEC 14496-12, IAMF section 6), plain and
   fragmented; no new dependency.
8. **Feature `iamf` on core, default on**, so a build without CMake can still turn it off.

## Tasks
1. Claim (PRD row) and open a draft PR. ✓
2. OBU scanner and temporal-unit index with unit tests (synthetic OBUs). ✓
3. MP4 `iamf` track reader with unit tests (synthetic boxes). ✓
4. `IamfSource` (configure, decode, flush, seek) and `FileDecoder` dispatch. ✓
5. Integration tests in core with AOM vectors: length, bit-exact LPCM, Opus vs one-shot
   decode and vs reference, seek, MP4 plain and fragmented, AAC refusal, cut-off file. ✓
6. Daemon tests through the null sink: load info, play to exact end, seek, MP4, AAC. ✓
7. Docs: codecs page, IAMF decoder page, API reference, OpenAPI, CHANGELOG, PRD row. ✓

## Validation
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --exclude audio-ninja-gui --all-targets --all-features -- -D warnings`
- `cargo test --workspace --exclude audio-ninja-gui --all-features --tests`
- `cargo check -p audio-ninja --no-default-features` (feature off)
