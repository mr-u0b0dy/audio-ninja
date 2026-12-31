#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Downloads the source code of every package in the images into one file. The licences of many,
# the GPL first of all, ask that whoever gives away the program also gives that, in the same
# place. apt checks each file against the signatures of Debian and Raspberry Pi.
#
# Usage: packaging/raspberry-pi/sources.sh LISTS OUT
#   LISTS   a folder with the *-packages.txt and the keyring of build.sh
#   OUT     a folder for the file
#
# Needs root on Debian 13 (a container is enough) and 3 GB of space.
set -euo pipefail

lists="$(realpath "$1")"
mkdir -p "$2"
out="$(realpath "$2")"
name=audio-ninja-raspberry-pi-sources
# Ours is in this repository. The others are firmware without source code: what is in the image
# is all that there is.
skip='^(audio-ninja.*|firmware-nonfree|raspi-firmware|rpi-eeprom|bluez-firmware)\s'

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/$name" "$work/lists"
chmod 755 "$work"
cat > "$work/sources.list" << LIST
deb-src [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] http://deb.debian.org/debian trixie main contrib non-free non-free-firmware
deb-src [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] http://deb.debian.org/debian trixie-updates main contrib non-free non-free-firmware
deb-src [signed-by=/usr/share/keyrings/debian-archive-keyring.gpg] http://deb.debian.org/debian-security trixie-security main contrib non-free non-free-firmware
deb-src [signed-by=$lists/raspberrypi-archive-keyring.pgp] http://archive.raspberrypi.com/debian trixie main
LIST
apt=(apt-get -q -o "Dir::Etc::SourceList=$work/sources.list" -o Dir::Etc::SourceParts=/dev/null
  -o "Dir::State::Lists=$work/lists" -o APT::Sandbox::User=root -o Acquire::Retries=3)
"${apt[@]}" update

cut -f 3,4 "$lists"/*-packages.txt | sort -u | grep -vE "$skip" > "$work/wanted"
cd "$work/$name"
missing=0
while IFS=$'\t' read -r package version; do
  if ! "${apt[@]}" source --download-only "$package=$version" > "$work/log" 2>&1; then
    echo "No source code of $package $version:" >&2
    tail -n 3 "$work/log" >&2
    missing=$((missing + 1))
  fi
done < "$work/wanted"
[ "$missing" = 0 ] || { echo "$missing are missing" >&2; exit 1; }

cp "$lists"/*-packages.txt .
cat > README.txt << TEXT
The source code of the packages in the Audio Ninja images for Raspberry Pi, as Debian and
Raspberry Pi publish it. The lists say which package comes from which. "dpkg-source -x NAME.dsc"
unpacks one. The source code of Audio Ninja itself is at
https://github.com/mr-u0b0dy/audio-ninja, at the tag of this release.
TEXT
cd ..
tar --sort=name --owner=0 --group=0 -cf "$out/$name.tar" "$name"
ls -l "$out"
# GitHub takes files of up to 2 GB.
[ "$(stat -c %s "$out/$name.tar")" -lt 2000000000 ] || { echo "Too large for a release" >&2; exit 1; }
