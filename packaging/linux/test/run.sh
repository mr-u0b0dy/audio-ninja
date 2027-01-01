#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Installs, uses, updates and removes the Linux packages on a fresh system: a container
# with systemd, one person logged in and a virtual sound card.
#
# Usage: packaging/linux/test/run.sh IMAGE OLD NEW
#   IMAGE   debian:12, ubuntu:24.04, fedora:44, another version of these, or archlinux:latest
#   OLD     a folder with packages of an older version, to update from
#   NEW     a folder with the packages to test
#
# Needs Docker and a computer with cgroup v2, as every current Linux has.
set -euo pipefail

image="$1" old="$(realpath "$2")" new="$(realpath "$3")"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

case "$image" in
  fedora:*)
    setup='dnf install -yq systemd libcap procps-ng util-linux curl python3 file desktop-file-utils
      pipewire pipewire-alsa pipewire-pulseaudio wireplumber pulseaudio-utils
      xorg-x11-server-Xvfb xorg-x11-xauth xdotool xprop dbus-daemon'
    ;;
  archlinux:*)
    # Without what sets the Docker image apart: it leaves out documentation.
    setup="sed -i '/^NoExtract/d' /etc/pacman.conf; pacman -Syu --noconfirm --needed systemd
      systemd-sysvcompat libcap procps-ng util-linux curl python file diffutils desktop-file-utils
      pipewire pipewire-alsa pipewire-pulse wireplumber libpulse
      xorg-server-xvfb xorg-xauth xdotool xorg-xprop dbus"
    ;;
  *)
    # Without what sets the Docker images apart from a real system: they leave out
    # documentation, which our licences are, and never start a service.
    setup='rm -f /etc/dpkg/dpkg.cfg.d/excludes /usr/sbin/policy-rc.d; apt-get update -q &&
      DEBIAN_FRONTEND=noninteractive apt-get install -yq --no-install-recommends
      systemd systemd-sysv dbus dbus-user-session libpam-systemd libcap2-bin procps curl python3 file
      desktop-file-utils pipewire pipewire-alsa pipewire-pulse wireplumber pulseaudio-utils
      xvfb xauth xdotool x11-utils'
    ;;
esac

tag="audio-ninja-test-$(tr ':/' '--' <<< "$image")"
docker build -q ${DOCKER_BUILD_ARGS:-} -t "$tag" - > /dev/null << DOCKERFILE
FROM ${BASE_IMAGE:-$image}
RUN $(tr '\n' ' ' <<< "$setup")
RUN useradd -m -u 1234 listener && systemctl mask systemd-resolved.service getty.target
CMD ["/sbin/init"]
DOCKERFILE

box=$(docker run -d --privileged --tmpfs /run --tmpfs /tmp ${DOCKER_RUN_ARGS:-} \
  -v "$old:/packages/old:ro" -v "$new:/packages/new:ro" -v "$here/inside.sh:/inside.sh:ro" "$tag")
trap 'docker rm -f "$box" > /dev/null' EXIT

for _ in $(seq 30); do
  state=$(docker exec "$box" systemctl is-system-running 2> /dev/null || true)
  case "$state" in running | degraded) break ;; esac
  sleep 1
done
case "$state" in
  running | degraded) ;;
  *)
    echo "systemd didn't start in the container (${state:-no answer})" >&2
    docker logs "$box" 2>&1 | tail -n 20 >&2
    exit 1
    ;;
esac
docker exec "$box" bash /inside.sh
