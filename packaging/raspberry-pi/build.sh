#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Makes an image for the memory card of a Raspberry Pi: Raspberry Pi OS Lite (64-bit), with
# Audio Ninja and packaging/raspberry-pi/ in it.
#
# Usage: sudo packaging/raspberry-pi/build.sh VARIANT DEBS OUT
#   VARIANT   speaker or daemon
#   DEBS      a folder with the arm64 .deb of audio-ninja-speaker or audio-ninja
#   OUT       a folder for the image, the list of what is in it and the list of the sources
#
# Needs a 64-bit ARM computer with Debian or Ubuntu, 8 GB of space, curl and xz: the
# system on the image installs the packages itself.
set -euo pipefail

variant="$1" debs="$(realpath "$2")"
mkdir -p "$3"
out="$(realpath "$3")"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
case "$variant" in
  speaker)
    name=audio-ninja-speaker-for-raspberry-pi
    deb=$(ls "$debs"/audio-ninja-speaker_*_arm64.deb)
    packages=(overlayroot)
    ;;
  daemon)
    name=audio-ninja-for-raspberry-pi
    deb=$(ls "$debs"/audio-ninja_*_arm64.deb)
    packages=(pipewire pipewire-alsa wireplumber libspa-0.2-bluetooth rtkit)
    ;;
  *) echo "speaker or daemon, not $variant" >&2; exit 2 ;;
esac

# For a newer one, take the address and the checksum from
# https://www.raspberrypi.com/software/operating-systems/
base=2026-12-24-raspios-trixie-arm64-lite
base_url="https://downloads.raspberrypi.com/raspios_lite_arm64/images/raspios_lite_arm64-${base%-raspios*}/$base.img.xz"
base_sha256=32c714792587ada27dc9fb56fce9fe6f5232705d2321635ee6866078427e8e34

image="$out/$name.img"
if [ ! -e "$out/$base.img.xz" ]; then
  curl -fsSL --retry 3 -o "$out/$base.img.xz" "$base_url"
fi
echo "$base_sha256  $out/$base.img.xz" | sha256sum --check --quiet
xz -dkc "$out/$base.img.xz" > "$image"

card=$(losetup --find --show --partscan "$image")
udevadm settle
root=$(mktemp -d)
cleanup() {
  umount --recursive "$root" 2> /dev/null || true
  losetup --detach "$card" 2> /dev/null || true
  rmdir "$root" 2> /dev/null || true
}
trap cleanup EXIT
mount "${card}p2" "$root"
mount "${card}p1" "$root/boot/firmware"
for path in proc sys dev dev/pts; do mount --bind "/$path" "$root/$path"; done
mount -t tmpfs tmpfs "$root/run"
mount -t tmpfs tmpfs "$root/tmp"

on_image() { chroot "$root" env DEBIAN_FRONTEND=noninteractive LC_ALL=C.UTF-8 PATH=/usr/sbin:/usr/bin:/sbin:/bin "$@"; }
# Nothing may start while it is only being built.
printf '#!/bin/sh\nexit 101\n' > "$root/usr/sbin/policy-rc.d"
chmod 755 "$root/usr/sbin/policy-rc.d"
rm -f "$root/etc/resolv.conf"
cp /etc/resolv.conf "$root/etc/resolv.conf"

echo "== Packages"
on_image apt-get -q update
# Raspberry Pi OS sets itself up with cloud-init or asks at the screen; here audio-ninja.toml
# does that. Connect is another way in, and not open source. The rest only takes space.
mapfile -t gone < <(on_image dpkg-query -W -f '${Package}\n' cloud-init cloud-guest-utils userconf-pi \
  rpi-connect-lite build-essential gcc g++ gdb dpkg-dev firmware-atheros firmware-libertas firmware-mediatek \
  2> /dev/null || true)
on_image apt-get -yq purge --auto-remove "${gone[@]}"
on_image apt-get -yq full-upgrade
cp "$deb" "$root/tmp/audio-ninja.deb"
on_image apt-get -yq install --no-install-recommends /tmp/audio-ninja.deb unattended-upgrades qrencode "${packages[@]}"

echo "== Files and accounts"
cp -r --no-preserve=ownership "$here/root/." "$here/$variant/." "$root/"
chmod 440 "$root/etc/sudoers.d/020_audio-ninja"
on_image visudo -cq
install -d "$root/var/lib/audio-ninja-pi" "$root/etc/audio-ninja-pi"
cp "$root/usr/share/audio-ninja-pi/audio-ninja.toml" "$root/boot/firmware/audio-ninja.toml"
# Without a password, and SSH takes a key only.
on_image usermod --shell /bin/bash pi
if [ "$variant" = daemon ]; then
  # The daemon belongs to a person's session, so it gets a person of its own, who can't log in
  # and can't become root.
  on_image useradd --create-home --shell /usr/sbin/nologin --groups audio audio-ninja
  install -d "$root/var/lib/systemd/linger"
  touch "$root/var/lib/systemd/linger/audio-ninja"
  install -d -m 700 "$root/home/audio-ninja/.config" "$root/home/audio-ninja/.config/audio-ninja"
  echo "DAEMON_OPTIONS='--bind 0.0.0.0 --speaker-port 4850 --timesync-port 4851'" \
    > "$root/home/audio-ninja/.config/audio-ninja/daemon.env"
  on_image chown -R audio-ninja: /home/audio-ninja/.config
  # These start for everybody who logs in. With SSH that is pi too, whose daemon would want the
  # same port, and whose PipeWire the same sound card.
  units="$root/home/pi/.config/systemd/user"
  mkdir -p "$units"
  for unit in audio-ninja-daemon.service pipewire.socket pipewire.service wireplumber.service filter-chain.service; do
    ln -s /dev/null "$units/$unit"
  done
  on_image chown -R pi: /home/pi/.config
fi

echo "== Services"
on_image systemctl enable audio-ninja-pi-apply.service audio-ninja-pi.service
# The screen shows how to set it up, not a login that nobody has. SSH follows audio-ninja.toml.
on_image systemctl mask getty@tty1.service
on_image systemctl disable ssh.service sshswitch.service
if [ "$variant" = speaker ]; then on_image systemctl disable bluetooth.service; fi
# Raspberry Pi OS blocks Wi-Fi in two places until the country is known. NetworkManager's is enough.
rm -f "$root/etc/modprobe.d/rfkill_default.conf"

echo "== Start"
sed -i 's/$/ quiet logo.nologo/' "$root/boot/firmware/cmdline.txt"
printf '\n# Without the coloured picture\ndisable_splash=1\n' >> "$root/boot/firmware/config.txt"
rm -f "$root/boot/firmware/"{user-data,meta-data,network-config}
on_image python3 -IBc "
import os, sys
sys.path.insert(0, '/usr/lib/audio-ninja-pi')
import settings
missing = [d for d, o in settings.DACS.items() if not os.path.exists(f'/boot/firmware/overlays/{o.split(\",\")[0]}.dtbo')]
sys.exit(f'Raspberry Pi OS has no overlay for {missing}' if missing else 0)"

echo "== What is in it"
on_image dpkg-query -W -f '${Package}\t${Version}\t${source:Package}\t${source:Version}\n' > "$out/$name-packages.txt"
# For sources.sh.
cp "$root/usr/share/keyrings/raspberrypi-archive-keyring.pgp" "$out/"
cat > "$root/boot/firmware/audio-ninja-licences.txt" << TEXT
Audio Ninja for Raspberry Pi
https://mr-u0b0dy.github.io/audio-ninja/speakers/raspberry-pi/

This is Raspberry Pi OS Lite ($base) with Audio Ninja added and some packages
removed. It isn't made or endorsed by Raspberry Pi Ltd. Raspberry Pi is a trademark of
Raspberry Pi Ltd.

Audio Ninja is under the Apache License 2.0. Every other package has its own licence, in
/usr/share/doc/PACKAGE/copyright on the card. LICENCE.broadcom, next to this file, is that of
the Raspberry Pi's firmware, which may only be used on a Raspberry Pi.

The source code of the packages is where you got this image, in the file whose name ends in
-sources.tar.
TEXT

echo "== Clean up"
on_image apt-get -q clean
rm -rf "$root/var/lib/apt/lists/"* "$root/usr/sbin/policy-rc.d" "$root/var/log/"*.log "$root/var/log/apt" \
  "$root/etc/resolv.conf" "$root/var/cache/debconf/"*-old "$root/etc/ssh/ssh_host_"* "$root/var/lib/systemd/random-seed"
: > "$root/etc/machine-id"
# Zeros, which take no space in the .xz.
fstrim "$root" || true
fstrim "$root/boot/firmware" || true
df -h "$root" "$root/boot/firmware"
sync
trap - EXIT
cleanup
rmdir "$root" 2> /dev/null || true
ls -l "$out"
