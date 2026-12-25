# IAMF in MP4 test vectors

From AOMediaCodec/libiamf v2.0.1 `tests/` (BSD-3-Clause-Clear, as the rest of
libiamf; see `crates/iamf-sys/VENDORED.md`). They carry the same streams as the
standalone vectors in `crates/iamf/tests/data/`:

| File | Stream | Container |
|------|--------|-----------|
| `test_000003_f.mp4` | `test_000003.iamf`: 16 kHz stereo LPCM | fragmented MP4 (`moof`/`trun`) |
| `test_000032_s.mp4` | `test_000032.iamf`: 48 kHz stereo Opus, trimmed at both ends | plain MP4 (`stbl`) |
