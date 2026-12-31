# Vendored C sources

`vendor/` holds third-party C code, copied from the upstream repositories below
by `scripts/vendor.sh`, unmodified except for [our patches](#our-patches). Only the files the build uses are
copied (no test data, programs or build files we don't use). Our own build file
is `native/CMakeLists.txt`.

| Directory | Upstream | Version | Commit | Licence |
|-----------|----------|---------|--------|---------|
| `vendor/libiamf` | [AOMediaCodec/libiamf](https://github.com/AOMediaCodec/libiamf) `code/` | v2.0.1 | `63cafdd9b2d7bdba08cfeec2f008718198d7362e` | BSD-3-Clause-Clear (`LICENSE`) + AOM Patent License 1.0 (`PATENTS`) |
| `vendor/libiamf/dep_external/src/oar` | [AOMediaCodec/oar](https://github.com/AOMediaCodec/oar) (libiamf's renderer submodule) | as pinned by libiamf v2.0.1 | `a7a5cc890ee088e71ff6dc13628e6e7fe74a1481` | BSD-3-Clause-Clear (`LICENSE`) + AOM Patent License 1.0 (`PATENTS`) |
| `vendor/opus` | [xiph/opus](https://github.com/xiph/opus) | v1.4 | `82ac57d9f1aaf575800cf17373348e45b7ce6c0d` | BSD-3-Clause (`COPYING`); royalty-free patent licences listed in `LICENSE_PLEASE_READ.txt` |
| `vendor/flac` | [xiph/flac](https://github.com/xiph/flac), libFLAC only | 1.4.3 | `28e4f0528c76b296c561e922ba67d43751990599` | BSD-3-Clause (`COPYING.Xiph`) |

Files inside libiamf with their own notices:

- `src/iamf_dec/resample.c`: Speex resampler, BSD-3-Clause (`resample.license`).
- `dep_external/src/wav/dep_wavwriter.c`: from opencore-amr, Apache-2.0
  (`dep_wavwriter.license`).
- `src/libFLAC/md5.c` (in FLAC): public domain (Colin Plumb).

All of these are on the project's licence allow-list (Apache-2.0, BSD-2/3-Clause,
BSD-3-Clause-Clear, MIT, ISC, Zlib). Nothing GPL or LGPL is vendored: the FLAC
command-line tools, `src/share/{getopt,grabbag,utf8,replaygain_*}` and their
headers are not copied.

## Our patches

`scripts/vendor.sh` applies both. Neither is reported upstream yet.

`patches/libiamf-check-sizes.patch` makes libiamf refuse a file whose sizes and
counts don't fit what is in it. As published, it believes most of them, so a
damaged or malicious file makes it write past the end of its buffers.
`crates/iamf/tests/damaged.rs` has tests that fail without it. After a change
here, run them with AddressSanitizer too, which sees every such write:

```bash
CFLAGS="-fsanitize=address -g" RUSTFLAGS="-Clink-arg=-Wl,--no-as-needed -Clink-arg=-lasan" \
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER="env ASAN_OPTIONS=detect_leaks=0 LD_PRELOAD=$(gcc -print-file-name=libasan.so)" \
  cargo test -p audio-ninja-iamf --target x86_64-unknown-linux-gnu --target-dir target/asan
```

`patches/oar-decoders-share-state.patch` makes
decoders independent of each other. As published, oar keeps pointers into the
newest downmixer in tables that all of them use. So with two decoders open, one
mixes with the other's factors, and once that one is closed it reads freed
memory. The app opens a second decoder whenever it reads an IAMF file's
details during playback. The patch gives each downmixer its own tables, and each
thread its own copy of a global that sorting uses when an object renderer is
set up. `crates/iamf/tests/render.rs` has a test that fails without it.

## What is left out, and why

- **AAC-LC (fdk-aac).** Upstream libiamf downloads and links the Fraunhofer
  FDK AAC library. Its licence (the "Software License for The Fraunhofer FDK
  AAC Codec Library for Android") is not on the allow-list, so it is never
  fetched or built, and libiamf is compiled without `CONFIG_AAC_CODEC`. The
  safe wrapper rejects AAC-LC streams with `Error::UnsupportedCodec`.
  libiamf's AAC glue files are still in `vendor/` (they compile to nothing
  without that define).
- **Binaural renderer (oar `obr`).** C++ with about 66 MB of filter data.
  libiamf is built with the binauralizer off; headphone rendering is handled
  by the engine (phase B3 decides how).
- **Upstream build files.** libiamf's top-level CMake needs CMake 3.28,
  downloads codecs at build time and passes `-O3` to MSVC. We use our own
  `native/CMakeLists.txt` (CMake 3.16+). Opus keeps its own CMake build
  (which reads `Makefile.am` and `configure.ac` for its source lists and
  version, so those two files are kept); a `package_version` file is added so
  it doesn't ask git for a version.

## Updating

1. Change the tag and commit pairs at the top of `scripts/vendor.sh`.
2. Run `crates/iamf-sys/scripts/vendor.sh` (needs `git` and network access to
   GitHub). If a patch no longer applies, see whether upstream fixed it.
3. If the public header changed, run `crates/iamf-sys/scripts/regen-bindings.sh`
   (needs `bindgen-cli` 0.72 and libclang).
4. If libiamf added or renamed source files, update `native/CMakeLists.txt`
   (libiamf's own sources are globbed; oar and FLAC sources are listed).
5. `cargo test -p audio-ninja-iamf-sys -p audio-ninja-iamf`, then the
   conformance vectors of the new version (`scripts/fetch-vectors.sh`, and
   the figures in `docs-site/src/content/docs/processing/iamf.md`), then update this file,
   `NOTICE` and the changelog.
