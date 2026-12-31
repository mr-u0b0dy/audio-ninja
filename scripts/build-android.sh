#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the Android app as a test build: an .apk to install and an .aab, both signed with the
# public test key (crates/android/gen/android/app/build.gradle.kts), in target/android/.
#
# Usage: scripts/build-android.sh [TARGET...]   (default: aarch64 armv7 x86_64)
#
# Needs the Android SDK and NDK (ANDROID_HOME, NDK_HOME), a JDK 17 or newer, the Rust targets
# (aarch64-linux-android, armv7-linux-androideabi, x86_64-linux-android), the Tauri CLI
# (`cargo install tauri-cli --version "^2" --locked`), cargo-about, and the app's npm
# packages (`make ui-deps`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

[ $# -gt 0 ] || set -- aarch64 armv7 x86_64
project=crates/android/gen/android

scripts/third-party-licenses.sh "$project/app/src/main/assets/THIRD-PARTY-LICENSES.txt"
# Test builds can be looked into over USB; the tests on an emulator do that.
(cd crates/android && cargo tauri android build --ci --apk --aab --features devtools --target "$@")

echo "Java libraries in the app:"
libraries=$(cd "$project" && ./gradlew --quiet :app:dependencies --configuration universalReleaseRuntimeClasspath |
  grep -oE '[a-z][A-Za-z0-9_.-]+:[A-Za-z0-9_.-]+:[A-Za-z0-9]' | sed 's/.$//' | sort -u)
echo "$libraries"
[ -n "$libraries" ]
if grep -vFf <(grep -v '^#' crates/android/java-libraries.txt) <<< "$libraries"; then
  echo "The libraries above aren't in crates/android/java-libraries.txt" >&2
  exit 1
fi

outputs="$project/app/build/outputs"
mkdir -p target/android
cp "$outputs/apk/universal/release/app-universal-release.apk" target/android/audio-ninja-android-test.apk
cp "$outputs/bundle/universalRelease/app-universal-release.aab" target/android/audio-ninja-android-test.aab
ls -l target/android
