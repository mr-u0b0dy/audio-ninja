#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Makes the packages for Arch Linux from the .deb packages for Intel and AMD: the same
# programs, services and files, with Arch's names for what they need.
#
# Usage: scripts/build-arch-packages.sh DEBS OUT
#   DEBS   the folder with the .deb packages, from scripts/build-packages.sh
#   OUT    the folder to write to
#
# Needs Arch Linux with base-devel, and a user other than root. Or Docker: without
# makepkg, it runs itself in a container.
set -euo pipefail

mkdir -p "$2"
debs="$(realpath "$1")" out="$(realpath "$2")"
root="$(realpath "$(dirname "${BASH_SOURCE[0]}")/..")"

if ! command -v makepkg > /dev/null; then
  exec docker run --rm -v "$root:/source:ro" -v "$debs:/debs:ro" -v "$out:/out" \
    -e OWNER="$(id -u):$(id -g)" archlinux:base-devel bash -euc '
      useradd -m builder && install -d -o builder /packages
      runuser -u builder -- /source/scripts/build-arch-packages.sh /debs /packages
      cp /packages/* /out/ && chown "$OWNER" /out/*.pkg.tar.zst'
fi

work="$(mktemp -d)"
trap 'rm -r -- "$work"' EXIT
cp "$root"/packaging/linux/arch/* "$work/"
for package in audio-ninja audio-ninja-desktop audio-ninja-speaker; do
  cp "$debs/${package}"_[0-9]*_amd64.deb "$work/$package.deb"
done

# 0.2.0-rc.1, or 0.2.0~rc.1 as in a .deb, is 0.2.0rc.1 here: that comes before 0.2.0.
name="$(basename "$debs"/audio-ninja_[0-9]*_amd64.deb)"
version="${name#audio-ninja_}"
version="${version%_amd64.deb}"
version="${version%-*}"
version="${version//[-\~]/}"
sed -i "s/@VERSION@/$version/" "$work/PKGBUILD"

cd "$work"
# The programs are built already, so what they need doesn't have to be here.
PACKAGER="Audio Ninja Contributors" PKGDEST="$out" PKGEXT=.pkg.tar.zst makepkg --nodeps
ls -l "$out"
