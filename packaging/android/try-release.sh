#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Installs the Android app of a release on the phone or emulator that `adb` sees, opens it,
# installs it over itself and opens it again. The other tests need a build that can be looked
# into, which this one must not be.
#
# Usage: packaging/android/try-release.sh FILE.apk
set -euo pipefail

apk=$1
app=io.github.mr_u0b0dy.audioninja
version=$(sed -nE 's/^version = "(.*)"$/\1/p' "$(dirname "${BASH_SOURCE[0]}")/../../Cargo.toml" | head -n 1)

fail() {
  echo "${GITHUB_ACTIONS:+::error::}$1" >&2
  adb logcat -d | grep -iE "audioninja|tauri|chromium|AndroidRuntime|RustStd" | tail -n 100 >&2 || true
  exit 1
}

# What is on the screen, once the app's first page is there.
opens() {
  adb shell am force-stop "$app"
  adb shell am start -W -n "$app/.MainActivity"
  for _ in {1..30}; do
    screen=$(adb exec-out uiautomator dump /dev/tty 2> /dev/null || true)
    if grep -q 'Connect to your speakers' <<< "$screen"; then return; fi
    sleep 2
  done
  echo "$screen" >&2
  fail "The app doesn't show its first page"
}

adb install "$apk"
opens
package=$(adb shell dumpsys package "$app")
grep -E 'versionCode|versionName| flags=' <<< "$package"
grep -q "versionName=$version\$" <<< "$(tr -d '\r' <<< "$package")" || fail "The app doesn't have version $version"
if grep -qE '\bDEBUGGABLE\b' <<< "$package"; then fail "The app can be looked into"; fi

adb install -r "$apk"
opens
echo "Installed, opened, updated and opened again"
