#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Writes the licences of everything third-party inside our programs into one text file,
# which goes into every package: Rust crates, the vendored C code, and the app's npm
# packages and font.
#
# Usage: scripts/third-party-licenses.sh [FILE]   (default: target/THIRD-PARTY-LICENSES.txt)
#
# Needs cargo-about (`cargo install --locked --features cli cargo-about`), Node, and the
# app's npm packages (`make ui-deps`). Fails if a crate has a licence that about.toml
# doesn't accept.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

out="${1:-target/THIRD-PARTY-LICENSES.txt}"
mkdir -p "$(dirname "$out")"
part="$(mktemp)"
trap 'rm -f "$part"' EXIT

heading() {
  printf '\n%s\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1" "$(printf '=%.0s' {1..80})"
}

# To a file first: a failure inside the block below would be easy to miss.
cargo about generate --workspace --all-features --fail about.hbs --output-file "$part"

vendor=crates/iamf-sys/vendor
fonts=crates/gui/ui/src/assets/fonts
{
  echo "Third-party software in Audio Ninja"
  echo
  echo "Audio Ninja itself is licensed under the Apache License 2.0 (LICENSE). Its programs"
  echo "contain the software below, under the licences given with it. See also NOTICE."
  echo "The source code of every Rust crate, those under the Mozilla Public License 2.0"
  echo "included, is at https://crates.io/crates/NAME/VERSION. We use them unchanged."

  heading "C libraries in the IAMF decoder"
  for f in \
    "$vendor/libiamf/LICENSE" \
    "$vendor/libiamf/PATENTS" \
    "$vendor/libiamf/src/iamf_dec/resample.license" \
    "$vendor/libiamf/dep_external/src/wav/dep_wavwriter.license" \
    "$vendor/libiamf/dep_external/src/oar/LICENSE" \
    "$vendor/libiamf/dep_external/src/oar/PATENTS" \
    "$vendor/opus/COPYING" \
    "$vendor/opus/LICENSE_PLEASE_READ.txt" \
    "$vendor/flac/COPYING.Xiph"; do
    printf -- '---- %s\n\n' "${f#"$vendor"/}"
    cat "$f"
    printf '\n\n'
  done

  heading "libebur128 (the K-weighting filter in the loudness meter)"
  cat crates/core/licenses/libebur128.txt

  heading "DeepFilterNet 3 (the strong noise reduction)"
  cat crates/core/licenses/deepfilternet.txt

  heading "HRTF measurements of a KEMAR dummy head (the ears that headphones play for)"
  cat crates/core/licenses/mit-kemar.txt

  heading "The app: npm packages"
  node crates/gui/ui/scripts/check-licenses.mjs --print

  heading "The app: Schibsted Grotesk font"
  cat "$fonts/OFL.txt"

  heading "The Android app: libraries of the Android Open Source Project, Google, JetBrains and FasterXML"
  echo "Everything from these, in the Android app only, under the Apache License 2.0:"
  echo
  grep -v '^#' crates/android/java-libraries.txt
  echo
  cat LICENSE

  heading "Rust crates"
  cat "$part"
} > "$out"
echo "Wrote $out"
