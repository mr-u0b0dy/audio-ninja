#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Makes the macOS installer from programs that are built already. With the programs for
# Apple silicon and for Intel, it is one installer for both.
#
# Usage: scripts/build-macos-installer.sh [--version VERSION] LICENCES OUT PROGRAMS...
#   --version  another version than the programs have, to test updates
#   LICENCES   THIRD-PARTY-LICENSES.txt, from scripts/third-party-licenses.sh
#   OUT        the folder to write to
#   PROGRAMS   the folders they were built in, one for each processor
#
# Needs macOS with Apple's command line tools. It has no signature of a developer, only
# the one without a name that Apple silicon wants.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(sed -nE 's/^version = "(.*)"$/\1/p' "$root/Cargo.toml" | head -n 1)"
if [ "$1" = --version ]; then version="$2"; shift 2; fi
licences="$1" out="$2"
shift 2

work="$(mktemp -d)"
trap 'rm -r -- "$work"' EXIT
contents="$work/files/Applications/Audio Ninja.app/Contents"
mkdir -p "$out" "$contents/MacOS" "$contents/Resources" "$work/files/Library/LaunchAgents" "$work/pkg"

for program in audio-ninja-daemon audio-ninja audio-ninja-speaker audio-ninja-gui; do
  lipo -create "${@/%//$program}" -output "$contents/MacOS/$program"
done
# Apple's versions are only numbers.
sed "s/@VERSION@/${version%%-*}/" "$root/packaging/macos/Info.plist" > "$contents/Info.plist"
cp "$root/crates/gui/icons/icon.icns" "$root/LICENSE" "$root/NOTICE" "$licences" \
  "$root/packaging/macos/agent" "$root/packaging/macos/uninstall" "$contents/Resources/"
chmod 755 "$contents/Resources/agent" "$contents/Resources/uninstall"
cp "$root/packaging/macos/io.github.mr-u0b0dy.audioninja.daemon.plist" "$work/files/Library/LaunchAgents/"
chmod 644 "$work/files/Library/LaunchAgents/"*
plutil -lint "$contents/Info.plist" "$work/files/Library/LaunchAgents/"*

# What is inside first, then the app around it.
for program in audio-ninja-daemon audio-ninja audio-ninja-speaker; do
  codesign --force --sign - --identifier "io.github.mr-u0b0dy.audioninja.$program" "$contents/MacOS/$program"
done
codesign --force --sign - "$(dirname "$contents")"
codesign --verify --deep --strict "$(dirname "$contents")"

# Into /Applications, wherever else on this Mac a copy of the app may be.
pkgbuild --analyze --root "$work/files" "$work/components.plist" > /dev/null
plutil -replace 0.BundleIsRelocatable -bool false "$work/components.plist"
plutil -replace 0.BundleIsVersionChecked -bool false "$work/components.plist"
pkgbuild --root "$work/files" --component-plist "$work/components.plist" \
  --scripts "$root/packaging/macos/scripts" --identifier io.github.mr-u0b0dy.audioninja \
  --version "$version" --ownership recommended "$work/pkg/audio-ninja.pkg"

hosts="$(lipo -archs "$contents/MacOS/audio-ninja" | tr ' ' ',')"
sed "s/@VERSION@/$version/; s/@HOSTS@/$hosts/" "$root/packaging/macos/Distribution.xml" > "$work/Distribution.xml"
productbuild --distribution "$work/Distribution.xml" --package-path "$work/pkg" "$out/audio-ninja-macos.pkg"
ls -l "$out"
