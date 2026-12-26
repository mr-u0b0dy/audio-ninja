#!/usr/bin/env bash
# Refresh the vendored C sources under crates/iamf-sys/vendor/.
#
# Usage: crates/iamf-sys/scripts/vendor.sh
#
# Clones libiamf (with its oar submodule), Opus and FLAC at the pinned commits
# below into a temporary directory and copies in only the files the build
# uses. Everything copied is BSD-licensed (see VENDORED.md):
#   - libiamf/oar: the binaural renderer (oar/src/renderer/obr, C++ with large
#     data tables) is left out; we build with the binauralizer off.
#   - libiamf: the AAC decoder glue is kept, but fdk-aac itself is never
#     fetched or built (its licence is not on our allow-list), so AAC-LC
#     streams are reported as unsupported.
#   - FLAC: only libFLAC (Xiph BSD licence). The command-line tools and
#     src/share helpers under GPL/LGPL are not copied.
#
# Bump a version by changing the tag + commit pair, re-running this script,
# re-running `cargo test -p audio-ninja-iamf`, and updating VENDORED.md.
set -euo pipefail

LIBIAMF_TAG="v2.0.1"
LIBIAMF_COMMIT="63cafdd9b2d7bdba08cfeec2f008718198d7362e"
OAR_COMMIT="a7a5cc890ee088e71ff6dc13628e6e7fe74a1481"
OPUS_TAG="v1.4"
OPUS_COMMIT="82ac57d9f1aaf575800cf17373348e45b7ce6c0d"
FLAC_TAG="1.4.3"
FLAC_COMMIT="28e4f0528c76b296c561e922ba67d43751990599"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dest="$here/vendor"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

clone() { # url tag commit dir
  git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$2" "$1" "$work/$4"
  local got
  got="$(git -C "$work/$4" rev-parse HEAD)"
  if [ "$got" != "$3" ]; then
    echo "error: $4 tag $2 is $got, expected $3" >&2
    exit 1
  fi
}

clone https://github.com/AOMediaCodec/libiamf "$LIBIAMF_TAG" "$LIBIAMF_COMMIT" libiamf
# Fetch only the oar submodule (the rest of libiamf's test data is gigabytes).
git -C "$work/libiamf" submodule update --quiet --init --depth 1 code/dep_external/src/oar
got="$(git -C "$work/libiamf/code/dep_external/src/oar" rev-parse HEAD)"
if [ "$got" != "$OAR_COMMIT" ]; then
  echo "error: oar is $got, expected $OAR_COMMIT" >&2
  exit 1
fi
clone https://github.com/xiph/opus "$OPUS_TAG" "$OPUS_COMMIT" opus
clone https://github.com/xiph/flac "$FLAC_TAG" "$FLAC_COMMIT" flac

rm -rf "$dest"
mkdir -p "$dest"

# --- libiamf ---------------------------------------------------------------
src="$work/libiamf/code"
out="$dest/libiamf"
mkdir -p "$out/dep_external/src" "$out/dep_external/include"
cp "$work/libiamf/LICENSE" "$work/libiamf/PATENTS" "$src/AUTHORS.TXT" "$out/"
cp -R "$src/include" "$src/src" "$out/"
cp -R "$src/dep_external/include/wav" "$out/dep_external/include/"
cp -R "$src/dep_external/src/wav" "$out/dep_external/src/"
# libiamf normally finds Opus/FLAC headers in dep_codecs/include after
# building them there; we point it at vendor/opus and vendor/flac instead and
# keep only upstream's licence notes for those codecs.
mkdir -p "$out/dep_codecs_licenses"
cp "$src/dep_codecs/lib/opus.license" "$src/dep_codecs/lib/flac.license" "$out/dep_codecs_licenses/"
# vlogging (conformance logging) is compiled but only active with
# SUPPORT_VERIFIER, which we leave off.

# --- oar (renderer used by libiamf) ---------------------------------------
osrc="$src/dep_external/src/oar"
oout="$out/dep_external/src/oar"
mkdir -p "$oout"
cp "$osrc/LICENSE" "$osrc/PATENTS" "$oout/"
cp -R "$osrc/include" "$osrc/src" "$oout/"
rm -rf "$oout/src/renderer/obr/obr_capi"
find "$oout" -name 'BUILD.bazel' -delete

# --- Opus ------------------------------------------------------------------
psrc="$work/opus"
pout="$dest/opus"
mkdir -p "$pout"
cp "$psrc"/{AUTHORS,COPYING,LICENSE_PLEASE_READ.txt,README,CMakeLists.txt} "$pout/"
cp "$psrc"/*.mk "$psrc/opus.pc.in" "$psrc/opus-uninstalled.pc.in" "$pout/"
cp -R "$psrc"/{cmake,include,src,celt,silk} "$pout/"
# Opus' CMake reads the version from git or from this file; the vendored copy
# has no .git, so write the file a release tarball would have.
printf 'PACKAGE_VERSION="%s"\n' "${OPUS_TAG#v}" > "$pout/package_version"
# Drop the unit tests and DSP test programs we never build.
rm -rf "$pout/celt/tests" "$pout/silk/tests"
# Opus' CMake reads source lists from the top-level Makefile.am and the
# library version from configure.ac, so those two files stay.
cp "$psrc/Makefile.am" "$psrc/configure.ac" "$pout/"
find "$pout" -mindepth 2 \( -name 'Makefile*' -o -name '*.vcxproj*' -o -name 'meson.build' \) -delete

# --- FLAC (libFLAC only) ---------------------------------------------------
fsrc="$work/flac"
fout="$dest/flac"
mkdir -p "$fout/include/share" "$fout/src/share/win_utf8_io"
cp "$fsrc"/{AUTHORS,COPYING.Xiph} "$fout/"
cp -R "$fsrc/include/FLAC" "$fout/include/"
for h in alloc.h compat.h endswap.h macros.h private.h safe_str.h win_utf8_io.h; do
  cp "$fsrc/include/share/$h" "$fout/include/share/"
done
cp -R "$fsrc/src/libFLAC" "$fout/src/"
cp "$fsrc/src/share/win_utf8_io/win_utf8_io.c" "$fout/src/share/win_utf8_io/"
find "$fout" \( -name 'Makefile*' -o -name 'CMakeLists.txt' -o -name '*.m4' -o -name '*.pc.in' \) -delete

# --- Our changes (see VENDORED.md) ------------------------------------------
for p in "$here"/patches/*.patch; do
  patch -d "$dest" -p1 --no-backup-if-mismatch < "$p"
done

echo "Vendored into $dest"
du -sh "$dest"/*
