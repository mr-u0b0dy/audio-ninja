# audio-ninja-iamf-sys

Raw FFI bindings to [AOM libiamf](https://github.com/AOMediaCodec/libiamf), the
IAMF reference decoder, built from vendored source.

Most code should use the safe wrapper, [`audio-ninja-iamf`](../iamf).

## Building

`cargo build` compiles libiamf, its oar renderer, Opus and libFLAC with CMake
and links them statically. You need:

- CMake 3.16 or later
- a C compiler (GCC or Clang on Linux, Xcode command-line tools on macOS,
  Visual Studio 2022 Build Tools on Windows)

No network access and no libclang are needed: the sources are in `vendor/` and
the bindings (`src/bindings.rs`) are checked in.

## What it decodes

Opus, FLAC and LPCM audio elements, rendered by libiamf to any of its
loudspeaker layouts. AAC-LC is **not** built (fdk-aac's licence is not on the
project's allow-list), and libiamf's binaural renderer is left out. See
[VENDORED.md](VENDORED.md) for versions, licences and how to update.

## Licence

The build script, CMake file and bindings are Apache-2.0. The vendored C code
keeps its upstream licences (BSD-3-Clause-Clear for libiamf and oar, with the
AOM Patent License 1.0; BSD-3-Clause for Opus and libFLAC). Binary packages
must ship those licence and patent texts: `scripts/third-party-licenses.sh`
writes them into one file. See also the repository's `NOTICE` file.
