#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Makes the Windows installer from programs that are built already.
#
# Usage: scripts/build-windows-installer.sh PROGRAMS LICENCES OUT [VERSION]
#   PROGRAMS   the folder they were built in, such as target/release
#   LICENCES   THIRD-PARTY-LICENSES.txt, from scripts/third-party-licenses.sh
#   OUT        the folder to write to
#   VERSION    another version than the programs have, to test updates
#
# Needs Windows with Git Bash and Inno Setup 6 (https://jrsoftware.org/isinfo.php).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="${4:-$(sed -nE 's/^version = "(.*)"$/\1/p' "$root/Cargo.toml" | head -n 1)}"

work="$(mktemp -d)"
trap 'rm -r -- "$work"' EXIT
for program in audio-ninja-daemon audio-ninja audio-ninja-speaker audio-ninja-gui; do
  cp "$1/$program.exe" "$work/"
done
mkdir -p "$3"
cp "$root/LICENSE" "$root/NOTICE" "$2" "$work/"

iscc="$(command -v iscc || echo "/c/Program Files (x86)/Inno Setup 6/ISCC.exe")"
# Git Bash would take options that start with / for paths.
MSYS2_ARG_CONV_EXCL='*' "$iscc" /Qp \
  "/DVersion=$version" "/DNumericVersion=${version%%-*}" "/DName=audio-ninja-windows-x86_64-setup" \
  "/DRoot=$(cygpath -w "$root")" "/DFiles=$(cygpath -w "$work")" "/DOut=$(cygpath -w "$(cd "$3" && pwd)")" \
  "$(cygpath -w "$root/packaging/windows/audio-ninja.iss")"
