#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Makes and starts an emulated phone on GitHub's Linux runners, and waits until it is ready.
#
# Usage: packaging/android/start-emulator.sh API
set -euo pipefail

api=$1
image="system-images;android-$api;default;x86_64"
tools="$ANDROID_HOME/cmdline-tools/latest/bin"
export ANDROID_AVD_HOME="$HOME/.android/avd"
mkdir -p "$ANDROID_AVD_HOME"

# The runner's user may use the CPU's virtualisation; without it an emulator takes forever.
echo 'KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"' |
  sudo tee /etc/udev/rules.d/99-kvm.rules
sudo udevadm control --reload-rules
sudo udevadm trigger --name-match=kvm

# No answer to any question: a licence that GitHub hasn't accepted for its runners ends this.
"$tools/sdkmanager" --install emulator platform-tools "$image" < /dev/null | tr '\r' '\n' | grep -v '^\[' || true
[ -d "$ANDROID_HOME/${image//;//}" ] || { echo "No $image" >&2; exit 1; }
echo no | "$tools/avdmanager" create avd --force --name phone --package "$image" --device pixel_5
# Typing doesn't bring up the keyboard on the screen.
echo 'hw.keyboard=yes' >> "$ANDROID_AVD_HOME/phone.avd/config.ini"

# The camera on the back sees a room with a picture on the wall, which the tests change into a
# code to scan. Hang it right in front of the camera.
cat > "$ANDROID_HOME/emulator/resources/Toren1BD.posters" <<'POSTERS'
poster wall
size 0.8 0.8
position 0.24 -0.17 -1.5
rotation 0 0 0
default poster.png
POSTERS

nohup "$ANDROID_HOME/emulator/emulator" -avd phone -no-window -no-audio -no-boot-anim -no-snapshot \
  -camera-back virtualscene -gpu swiftshader_indirect -memory 3072 > emulator.log 2>&1 &
adb="$ANDROID_HOME/platform-tools/adb"
if ! timeout 300 "$adb" wait-for-device shell \
  'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done; while ! pm path android > /dev/null 2>&1; do sleep 1; done'; then
  cat emulator.log
  exit 1
fi
"$adb" shell settings put global window_animation_scale 0
"$adb" shell settings put global transition_animation_scale 0
"$adb" shell settings put global animator_duration_scale 0
# A slow start makes parts of Android "not respond", which has nothing to do with the app. Android
# looks at this setting only when something like the theme changes.
"$adb" shell settings put global hide_error_dialogs 1
"$adb" shell cmd uimode night yes
"$adb" shell cmd uimode night no
"$adb" shell input keyevent 82
# The tests look into the app's files. This restarts what answers here, and can take a few tries.
for _ in {1..20}; do
  "$adb" root || true
  sleep 2
  if [ "$(timeout 10 "$adb" shell id -u || true)" = 0 ]; then break; fi
done
"$adb" shell dumpsys webviewupdate | grep -i 'current webview' || true
