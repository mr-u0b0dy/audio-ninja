#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# The part of run.sh that runs in the container, as root.
set -euo pipefail

step() { printf '\n== %s\n' "$*"; }
fail() {
  echo "FAILED: $*" >&2
  as_listener journalctl --user -u audio-ninja-daemon --no-pager -n 40 >&2 || true
  journalctl --no-pager -n 40 >&2 || true
  exit 1
}
as_listener() {
  runuser -u listener -- env HOME=/home/listener XDG_RUNTIME_DIR=/run/user/1234 \
    DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1234/bus "$@"
}
# Tries a command for up to 20 seconds.
wait_for() {
  local what="$1"
  shift
  for _ in $(seq 40); do
    if "$@" > /dev/null 2>&1; then return; fi
    sleep 0.5
  done
  fail "$what"
}
api() { curl -fsS "http://127.0.0.1:8080$1"; }
daemon_pid() { as_listener systemctl --user show -P MainPID audio-ninja-daemon; }
speaker_pid() { systemctl show -P MainPID audio-ninja-speaker; }

if command -v dnf > /dev/null; then
  licences=/usr/share/licenses
  install() { dnf install -yq "$@"; }
  remove() { dnf remove -yq "$@"; }
  purge() { remove "$@"; }
  packages() { ls /packages/"$1"/"$2"-[0-9]*.rpm; }
  version() { rpm -q --qf '%{VERSION}' "$1"; }
elif command -v pacman > /dev/null; then
  licences=/usr/share/licenses
  install() { pacman -U --noconfirm "$@"; }
  remove() { pacman -R --noconfirm "$@"; }
  purge() { pacman -Rn --noconfirm "$@"; }
  packages() { ls /packages/"$1"/"$2"-[0-9]*.pkg.tar.zst; }
  version() { pacman -Q "$1" | cut -d ' ' -f 2; }
else
  licences=/usr/share/doc
  install() { DEBIAN_FRONTEND=noninteractive apt-get install -yq --allow-downgrades "$@"; }
  remove() { DEBIAN_FRONTEND=noninteractive apt-get remove -yq "$@"; }
  purge() { DEBIAN_FRONTEND=noninteractive apt-get purge -yq "$@"; }
  packages() { ls /packages/"$1"/"$2"_[0-9]*.deb; }
  version() { dpkg-query -W -f '${Version}' "$1"; }
fi
all=(audio-ninja audio-ninja-speaker audio-ninja-desktop)
install_all() {
  local files=()
  for p in "${all[@]}"; do files+=("$(packages "$1" "$p")"); done
  install "${files[@]}" > /tmp/install.log 2>&1 || { tail -n 30 /tmp/install.log; fail "installing the $1 version"; }
}

# Arch leaves it to people to turn services on.
first_install() {
  install_all "$1"
  if command -v pacman > /dev/null; then
    grep -q 'enable --now audio-ninja-daemon' /tmp/install.log || fail "installing doesn't say how to start it"
    if api /api/v1/status 2> /dev/null; then fail "installing started the service"; fi
    systemctl --quiet --global enable audio-ninja-daemon
    as_listener systemctl --user start audio-ninja-daemon
    systemctl --quiet enable --now audio-ninja-speaker
  fi
}

step "One person is logged in, with a virtual sound card"
# Real-time priorities and the kernel's sound devices aren't there in a container.
loginctl enable-linger listener
wait_for "the user's systemd" as_listener systemctl --user is-system-running --wait
as_listener systemctl --user start pipewire.socket pipewire-pulse.socket wireplumber.service
wait_for "PipeWire" as_listener pactl info
as_listener mkdir -p /home/listener/.config/pipewire/pipewire-pulse.conf.d
as_listener tee /home/listener/.config/pipewire/pipewire-pulse.conf.d/virtual.conf > /dev/null << 'CONF'
pulse.cmd = [
  { cmd = "load-module" args = "module-null-sink sink_name=virtual rate=48000 channels=2" }
]
CONF
as_listener systemctl --user restart pipewire pipewire-pulse wireplumber
wait_for "the virtual sound card" sh -c "$(declare -f as_listener); as_listener pactl list short sinks | grep -q virtual"
wait_for "the virtual sound card as the default" as_listener pactl set-default-sink virtual

step "Install the old version"
first_install old
old_version=$(version audio-ninja)
wait_for "the service doesn't answer after installing" api /api/v1/status
api / | grep -q '<title>Audio Ninja' || fail "the service has no app in it"
[ "$(as_listener systemctl --user is-enabled audio-ninja-daemon)" = enabled ] || fail "not enabled"
[ "$(ps -o user= -p "$(daemon_pid)")" = listener ] || fail "the service isn't the person's own"
wait_for "the speaker service didn't start after installing" systemctl is-active audio-ninja-speaker
for p in "${all[@]}"; do
  [ -s "$licences/$p/THIRD-PARTY-LICENSES.txt" ] || fail "$p comes without the licences"
done

step "Change the setup and play through the virtual sound card"
as_listener audio-ninja layout set stereo
python3 - << 'PY'
import math, struct, wave
with wave.open("/home/listener/tone.wav", "wb") as w:
    w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
    w.writeframes(b"".join(struct.pack("<hh", *[int(16000 * math.sin(2 * math.pi * 1000 * i / 48000))] * 2)
                           for i in range(48000 * 8)))
PY
chown listener: /home/listener/tone.wav

# A second of what the sound card gets has to be the tone.
hear() {
  as_listener audio-ninja transport load-file /home/listener/tone.wav
  as_listener audio-ninja transport play
  sleep 2
  as_listener timeout 3 parecord --latency-msec=100 -d virtual.monitor --format=s16le --rate=48000 --channels=2 --raw \
    /home/listener/heard.raw || true
  python3 - << 'PY' || fail "the tone didn't reach the virtual sound card"
import array, math
s = array.array("h", open("/home/listener/heard.raw", "rb").read())[::2]
s = s[-24000:]
assert len(s) == 24000, f"only {len(s)} samples"
def power(f):
    a = sum(x * math.cos(2 * math.pi * f * i / 48000) for i, x in enumerate(s))
    b = sum(x * math.sin(2 * math.pi * f * i / 48000) for i, x in enumerate(s))
    return 2 * math.hypot(a, b) / len(s)
tone, other = power(1000), power(1700)
print(f"1 kHz at {tone:.0f}, 1.7 kHz at {other:.1f}")
assert tone > 100 and other < tone / 20
PY
}
hear

step "Options for the service, and the speaker program finds it"
as_listener sh -c "echo \"DAEMON_OPTIONS='--speaker-port 4850 --timesync-port 4851 --updates-url http://127.0.0.1:9999/releases.json'\" > ~/.config/audio-ninja/daemon.env"
as_listener systemctl --user restart audio-ninja-daemon
wait_for "the service with options" api /api/v1/status
sed -i "s/^SPEAKER_OPTIONS=.*/SPEAKER_OPTIONS='--id test --name \"In the kitchen\" --output null'/" \
  /etc/default/audio-ninja-speaker
systemctl restart audio-ninja-speaker
speaker_there() { api /api/v1/sinks | grep -q 'In the kitchen'; }
wait_for "the speaker service isn't in the daemon's list" speaker_there
[ "$(ps -o user= -p "$(speaker_pid)")" != root ] || fail "the speaker service runs as root"

step "Update to the new version"
cp /home/listener/.config/audio-ninja/daemon.toml /tmp/before.toml
before=$(daemon_pid) speaker_before=$(speaker_pid)
install_all new
new_version=$(version audio-ninja)
[ "$old_version" != "$new_version" ] || fail "both versions are $new_version"
echo "$old_version -> $new_version"
wait_for "the service doesn't answer after the update" api /api/v1/status
[ "$(daemon_pid)" != "$before" ] || fail "the old program still runs"
[ "$(speaker_pid)" != "$speaker_before" ] || fail "the old speaker program still runs"
cmp /tmp/before.toml /home/listener/.config/audio-ninja/daemon.toml || fail "the update changed the setup"
wait_for "the speaker after the update" speaker_there
grep -q 'In the kitchen' /etc/default/audio-ninja-speaker || fail "the speaker's options are gone"

step "AES67, with the right to its clock ports"
options=/home/listener/.config/audio-ninja/daemon.env
cp "$options" /tmp/daemon.env
echo "DAEMON_OPTIONS='--aes67-dest 239.69.1.10:5004'" > "$options"
# Docker lets everybody open these ports, which no usual system does.
sysctl -qw net.ipv4.ip_unprivileged_port_start=1024
as_listener systemctl --user restart audio-ninja-daemon
sleep 3
if api /api/v1/status 2> /dev/null; then fail "the clock ports open without a right, so this tests nothing"; fi
setcap cap_net_bind_service=+ep /usr/bin/audio-ninja-daemon
as_listener systemctl --user reset-failed audio-ninja-daemon
as_listener systemctl --user restart audio-ninja-daemon
wait_for "the service doesn't start with AES67" api /api/v1/status
as_listener audio-ninja aes67 | tee /tmp/aes67
grep -q '239.69.1.10:5004' /tmp/aes67 || fail "no AES67 stream"
# The right changes how the system treats the program: the sound card has to work all the same.
hear
setcap -r /usr/bin/audio-ninja-daemon
cp /tmp/daemon.env "$options"
as_listener systemctl --user restart audio-ninja-daemon
wait_for "the service without AES67" api /api/v1/status

step "What the app says about the next update"
mkdir -p /tmp/releases
# As the release page has them, which knows no ~.
python3 - > /tmp/releases/releases.json << 'PY'
import json, os
files = [{"name": f.replace("~", "-")} for f in sorted(os.listdir("/packages/new"), reverse=True)]
print(json.dumps([{"tag_name": "v9.0.0", "assets": files}]))
PY
python3 -m http.server 9999 --bind 127.0.0.1 -d /tmp/releases > /dev/null 2>&1 &
wait_for "the made-up releases" curl -fsS http://127.0.0.1:9999/releases.json
as_listener audio-ninja updates check
file=$(packages new audio-ninja)
file=$(basename "$file" | tr '~' -)
if command -v dnf > /dev/null; then tool="dnf install"; elif command -v pacman > /dev/null; then
  tool="pacman -U"; else tool="apt install"; fi
[ "$(api /api/v1/updates | python3 -c 'import json, sys; print(json.load(sys.stdin)["command"])')" = "sudo $tool ./$file" ] ||
  fail "the command for the update isn't sudo $tool ./$file"
api /api/v1/updates | grep -q 'the new audio-ninja-desktop' || fail "the update steps leave out the window"

step "It starts at the next login, and plays"
systemctl stop user@1234
sleep 1
systemctl start user@1234
wait_for "the service didn't start at login" api /api/v1/status
wait_for "the sound" as_listener pactl info
wait_for "the virtual sound card as the default" as_listener pactl set-default-sink virtual
hear

step "Who turned it off keeps it off"
as_listener systemctl --user mask --now audio-ninja-daemon
install_all old
install_all new
sleep 2
if api /api/v1/status 2> /dev/null; then fail "an update started a masked service"; fi
as_listener systemctl --user unmask audio-ninja-daemon
systemctl disable --now audio-ninja-speaker
systemctl --global disable audio-ninja-daemon
install_all old
install_all new
sleep 2
if api /api/v1/status 2> /dev/null; then fail "an update started a disabled service"; fi
if systemctl is-active audio-ninja-speaker; then fail "an update started the disabled speaker"; fi
systemctl --global enable audio-ninja-daemon
as_listener systemctl --user start audio-ninja-daemon
systemctl enable --now audio-ninja-speaker

step "The desktop window"
id=io.github.mr-u0b0dy.audioninja
desktop-file-validate "/usr/share/applications/$id.desktop"
for size in 32 128 256 512; do
  file "/usr/share/icons/hicolor/${size}x$size/apps/$id.png" | grep -q "$size x $size" || fail "icon $size"
done
data=/home/listener/.local/share
as_listener mkdir -p "$data/com.audio-ninja.app"
as_listener touch "$data/com.audio-ninja.app/from-the-old-id"
as_listener xvfb-run -a sh -c '
  # As a desktop does: its helpers for file dialogs need the screen too.
  dbus-update-activation-environment --systemd DISPLAY XAUTHORITY
  audio-ninja-gui & app=$!
  for _ in $(seq 40); do
    window=$(xdotool search --onlyvisible --name "^Audio Ninja$" | head -n 1) && [ -n "$window" ] && break
    sleep 0.5
  done
  xprop -id "$window" WM_CLASS; kill $app' > /tmp/window || fail "the window didn't open"
cat /tmp/window
grep -qi '"audio-ninja-gui"' /tmp/window || fail "the window's class isn't what the .desktop file says"
[ -e "$data/$id/from-the-old-id" ] || fail "the data of the old app ID was left behind"

step "Remove"
remove "${all[@]}" 2>&1 | tee /tmp/removed
grep -q 'stays in their home folders' /tmp/removed || fail "removing doesn't say what stays"
sleep 1
if pgrep -f /usr/bin/audio-ninja; then fail "something still runs"; fi
for left in /usr/bin/audio-ninja* /usr/lib/systemd/*/audio-ninja* /usr/lib/audio-ninja \
  "$licences"/audio-ninja* /usr/share/applications/*audioninja*; do
  [ ! -e "$left" ] || fail "$left is still there"
done
cmp /tmp/before.toml /home/listener/.config/audio-ninja/daemon.toml || fail "removing touched the setup"

step "Install again, then purge"
first_install new
wait_for "the service after installing again" api /api/v1/status
purge "${all[@]}"
left=$(find /etc /var/lib -name '*audio-ninja*' -not -path '/var/lib/systemd/coredump/*' \
  -not -name '*.rpmsave' -not -name '*.pacsave' -not -path '/var/lib/private*')
[ -z "$left" ] || fail "left behind: $left"
[ -s /home/listener/.config/audio-ninja/daemon.toml ] || fail "purging deleted a person's setup"

step "All passed on $(. /etc/os-release && echo "$PRETTY_NAME")"
