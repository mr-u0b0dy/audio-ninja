#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the Linux packages for this computer's processor into target/packages/: the
# service and the command line, the speaker program and the desktop window, each as .deb
# and .rpm. They work on systems with the same or a newer glibc than this one.
#
# Usage: scripts/build-packages.sh [--no-build] [--version VERSION] [--out FOLDER]
#   --no-build   use the programs that are in target/release/ already
#   --version    give the packages another version than the programs, to test updates
#   --out        write them there instead
#
# Needs what `make release` needs, dpkg-dev, cargo-about, cargo-deb and
# cargo-generate-rpm (`cargo install --locked cargo-deb cargo-generate-rpm`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

build=1 version="" out=target/packages
while [ $# -gt 0 ]; do
  case "$1" in
    --no-build) build=0 ;;
    --version) version="${2:?--version needs a version}"; shift ;;
    --out) out="${2:?--out needs a folder}"; shift ;;
    *) echo "Unknown option $1" >&2; exit 2 ;;
  esac
  shift
done

if [ "$build" = 1 ]; then
  make ui
  cargo build --release -p audio-ninja-daemon -p audio-ninja-cli -p audio-ninja-speaker \
    -p audio-ninja-gui --features audio-ninja-gui/custom-protocol
  scripts/third-party-licenses.sh target/THIRD-PARTY-LICENSES.txt
fi

# 0.2.0-rc.1 comes before 0.2.0. Packages write that 0.2.0~rc.1, and only cargo-deb
# does it by itself.
rpm_version="${version:-$(sed -nE 's/^version = "(.*)"$/\1/p' Cargo.toml | head -n 1)}"
rpm_version="${rpm_version//-/\~}"

mkdir -p "$out"
for crate in daemon speaker gui; do
  cargo deb --no-build --no-strip -p "audio-ninja-$crate" -o "$out/" \
    ${version:+--deb-version "$version"}
  cargo generate-rpm -p "crates/$crate" -o "$out/" \
    --set-metadata "version = \"$rpm_version\""
done
ls -l "$out"
