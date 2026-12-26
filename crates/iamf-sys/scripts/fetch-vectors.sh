#!/usr/bin/env bash
# Download the AOM IAMF conformance vectors that go with the vendored libiamf.
#
# Usage: crates/iamf-sys/scripts/fetch-vectors.sh DIR
#
# DIR must not exist yet. It takes about 5 GB: 333 streams with their
# descriptions, MP4 versions and reference renders. They are BSD-3-Clause-Clear,
# like the rest of libiamf. Then:
#
#   IAMF_VECTORS=DIR CARGO_PROFILE_TEST_OPT_LEVEL=2 cargo test -p audio-ninja \
#     --test iamf_conformance_tests -- --nocapture
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 DIR" >&2
  exit 2
fi
if [ -e "$1" ]; then
  echo "error: $1 already exists" >&2
  exit 1
fi

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
commit="$(sed -n 's/^LIBIAMF_COMMIT="\(.*\)"$/\1/p' "$here/vendor.sh")"

mkdir -p "$1"
dest="$(cd "$1" && pwd)"
# Next to DIR, so that the files can be moved instead of copied.
work="$(mktemp -d "$dest.XXXXXX")"
trap 'rm -rf "$work"' EXIT

git -C "$work" init --quiet
git -C "$work" remote add origin https://github.com/AOMediaCodec/libiamf
git -C "$work" config remote.origin.promisor true
git -C "$work" config remote.origin.partialclonefilter blob:none
git -C "$work" sparse-checkout set --no-cone '/tests/*.iamf' '/tests/*.mp4' \
  '/tests/*.textproto' '/tests/*_rendered_*.wav'
git -C "$work" fetch --quiet --depth 1 --filter=blob:none origin "$commit"
git -C "$work" -c advice.detachedHead=false checkout --quiet FETCH_HEAD
mv "$work"/tests/* "$dest/"
echo "$(find "$dest" -name '*.iamf' | wc -l) streams in $dest"
