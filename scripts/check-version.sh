#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Fails unless every file that has the version of Audio Ninja has the same one. The crates
# take theirs from the root Cargo.toml; the other files can't.
#
# Usage: scripts/check-version.sh [TAG]   (TAG, such as v0.2.0, has to match too)

set -euo pipefail
cd "$(dirname "$0")/.."

# The first version in a file, at a line that starts as given.
version_in() {
  sed -nE "s/^$2\"?([0-9][^\",[:space:]]*)\"?,?[[:space:]]*\$/\1/p" "$1" | head -n 1
}

want=$(version_in Cargo.toml 'version = ')
if [ -z "$want" ]; then
  echo "No version in Cargo.toml, under [workspace.package]" >&2
  exit 1
fi

wrong=0
compare() {
  if [ "$2" != "$want" ]; then
    echo "$1 has version '$2', but Cargo.toml has '$want'" >&2
    wrong=1
  fi
}

for crate in crates/*/Cargo.toml firmware/*/Cargo.toml; do
  grep -qx 'version.workspace = true' "$crate" || compare "$crate" "$(version_in "$crate" 'version = ')"
done
compare crates/gui/tauri.conf.json "$(version_in crates/gui/tauri.conf.json '  "version": ')"
compare crates/android/tauri.conf.json "$(version_in crates/android/tauri.conf.json '  "version": ')"
compare crates/daemon/openapi.yaml "$(version_in crates/daemon/openapi.yaml '  version: ')"
if [ $# -gt 0 ]; then
  compare "The tag $1" "${1#v}"
fi

[ "$wrong" = 0 ] || exit 1
echo "Version $want everywhere"
