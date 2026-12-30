#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Installs, uses, updates and removes Audio Ninja on this Mac. For a test computer only:
# it deletes this person's Audio Ninja setup.
#
# Usage: packaging/macos/test.sh OLD.pkg NEW.pkg
# Needs a person who is logged in at the screen, and sudo.
set -euo pipefail

old="$1" new="$2"
app="/Applications/Audio Ninja.app"
label=io.github.mr-u0b0dy.audioninja.daemon
data="$HOME/Library/Application Support/audio-ninja"

step() { printf '\n== %s\n' "$*"; }
fail() {
  echo "FAILED: $*" >&2
  tail -n 40 "$data/daemon.log" /tmp/speaker.log >&2 || true
  grep -i "audio.ninja\|audioninja" /var/log/install.log | tail -n 20 >&2 || true
  lsof +c 0 -nP -iTCP:8080 >&2 || true
  exit 1
}
wait_for() {
  local what="$1"
  shift
  for _ in $(seq 60); do
    if "$@" > /dev/null 2>&1; then return; fi
    sleep 0.5
  done
  fail "$what"
}
api() { curl -fsS -m 5 "http://127.0.0.1:8080$1"; }
agent_pid() { launchctl print "gui/$(id -u)/$label" 2> /dev/null | awk '$1 == "pid" { print $3; exit }'; }
version() { pkgutil --pkg-info io.github.mr-u0b0dy.audioninja | awk '/^version/ { print $2 }'; }
put_in() { sudo installer -pkg "$1" -target / || fail "installing $1"; }

step "What Apple's checks say about the new installer"
pkgutil --check-signature "$new" || true
spctl --assess --type install -v "$new" || true

step "Install the old version"
rm -rf "$HOME/Library/Application Support/audio-ninja"
put_in "$old"
old_version="$(version)"
wait_for "the daemon doesn't answer after installing" api /api/v1/status
api / | grep -q '<title>Audio Ninja' || fail "the daemon has no app in it"
pid="$(agent_pid)"
[ "$(ps -o user= -p "$pid" | tr -d ' ')" = "$(id -un)" ] || fail "the daemon isn't the person's own"
ps -o comm= -p "$pid" | grep -q audio-ninja-daemon || fail "launchd watches something else"
[ -s "$app/Contents/Resources/THIRD-PARTY-LICENSES.txt" ] || fail "no licences"
codesign --verify --deep --strict "$app" || fail "the app's signature is broken"

step "The programs, for each processor in them"
for program in audio-ninja audio-ninja-daemon audio-ninja-speaker; do
  for arch in $(lipo -archs "/usr/local/bin/$program"); do
    arch "-$arch" "/usr/local/bin/$program" --help > /dev/null
  done
  others=$(otool -L "/usr/local/bin/$program" | awk '/^\t/ { print $1 }' | grep -vE '^(/usr/lib|/System)/' || true)
  [ -z "$others" ] || fail "$program needs $others"
done
/usr/local/bin/audio-ninja layout set stereo

step "Options, and the speaker program connects"
echo "DAEMON_OPTIONS='--speaker-port 4850 --timesync-port 4851 --updates-url http://127.0.0.1:9999/test-releases.json'" > "$data/daemon.env"
launchctl kickstart -k "gui/$(id -u)/$label"
wait_for "the daemon with options" api /api/v1/status
# With the address: macOS keeps both from the local network until somebody allows it.
/usr/local/bin/audio-ninja-speaker --server 127.0.0.1 --id test --name "In the kitchen" --output null > /tmp/speaker.log 2>&1 &
speaker=$!
# With nobody to say yes, a question about the microphone would block this.
speaker_there() { api /api/v1/sinks | grep -q 'In the kitchen'; }
wait_for "the speaker isn't in the daemon's list: $(tail -n 5 /tmp/speaker.log)" speaker_there
kill "$speaker"

step "What the app says about the next update"
python3 -m http.server 9999 --bind 127.0.0.1 -d "$(dirname "$0")/.." > /dev/null 2>&1 &
wait_for "the made-up releases" curl -fsS http://127.0.0.1:9999/test-releases.json
/usr/local/bin/audio-ninja updates check
api /api/v1/updates | grep -q 'Download audio-ninja-macos.pkg ' || fail "wrong steps: $(api /api/v1/updates)"
kill %%

step "It comes back after a crash"
pid="$(agent_pid)"
kill -9 "$pid"
back() { [ -n "$(agent_pid)" ] && [ "$(agent_pid)" != "$pid" ] && api /api/v1/status; }
wait_for "the daemon after a crash" back

step "The window opens and reaches the daemon"
open "$app"
# Safari's engine talks to the network from a program of its own.
connected() { lsof +c 0 -nP -iTCP:8080 -sTCP:ESTABLISHED | grep -q '^com.apple.WebKit'; }
wait_for "the window has no connection to the daemon" connected

step "Update to the new version, while the window is open"
cp "$data/daemon.toml" /tmp/before.toml
pid="$(agent_pid)"
put_in "$new"
[ "$(version)" != "$old_version" ] || fail "both versions are $old_version"
echo "$old_version -> $(version)"
wait_for "the daemon after the update" back
cmp /tmp/before.toml "$data/daemon.toml" || fail "the update changed the setup"
codesign --verify --deep --strict "$app" || fail "the app's signature is broken after the update"
pkill -x audio-ninja-gui || true

step "Who turned it off keeps it off"
launchctl disable "gui/$(id -u)/$label"
launchctl bootout "gui/$(id -u)/$label"
put_in "$old"
put_in "$new"
sleep 3
if api /api/v1/status 2> /dev/null; then fail "an update started a daemon that was turned off"; fi
launchctl enable "gui/$(id -u)/$label"
launchctl bootstrap "gui/$(id -u)" "/Library/LaunchAgents/$label.plist"
wait_for "the daemon after turning it on" api /api/v1/status

step "Remove"
sudo "$app/Contents/Resources/uninstall" | tee /tmp/removed
grep -q 'stays in your home folder' /tmp/removed || fail "removing doesn't say what stays"
if pgrep -f 'audio-ninja-daemon'; then fail "the daemon still runs"; fi
left=$(find /Applications /Library/LaunchAgents /usr/local/bin -maxdepth 1 -iname '*audio*ninja*')
[ -z "$left" ] || fail "left behind: $left"
if pkgutil --pkgs | grep -i audioninja; then fail "macOS still lists the package"; fi
cmp /tmp/before.toml "$data/daemon.toml" || fail "removing touched the setup"

step "All passed on macOS $(sw_vers -productVersion), $(uname -m)"
