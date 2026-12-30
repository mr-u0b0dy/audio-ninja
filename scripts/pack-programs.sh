#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Packs the three programs and their licences into one file for the release page, for
# systems without a package: a .zip for Windows and a .tar.gz for the others.
#
# Usage: scripts/pack-programs.sh NAME PROGRAMS LICENCES OUT
#   NAME       of the file and of the folder in it, such as audio-ninja-macos-aarch64
#   PROGRAMS   the folder they were built in, such as target/release
#   LICENCES   THIRD-PARTY-LICENSES.txt, from scripts/third-party-licenses.sh
#   OUT        the folder to write to
set -euo pipefail

name="$1" programs="$2" licences="$3" out="$4"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
exe=""
case "$name" in *windows*) exe=.exe ;; esac

work="$(mktemp -d)"
trap 'rm -r -- "$work"' EXIT
mkdir -p "$work/$name" "$out"
for program in audio-ninja-daemon audio-ninja audio-ninja-speaker; do
  cp "$programs/$program$exe" "$work/$name/"
done
cp "$root/LICENSE" "$root/NOTICE" "$licences" "$work/$name/"

out="$(cd "$out" && pwd)"
cd "$work"
if [ -n "$exe" ]; then
  rm -f "$out/$name.zip"
  7z a -bso0 "$out/$name.zip" "$name"
else
  tar -czf "$out/$name.tar.gz" "$name"
fi
