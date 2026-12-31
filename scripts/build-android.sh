#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Builds the Android app as a test build: an .apk to install and an .aab, both signed with the
# public test key (crates/android/gen/android/app/build.gradle.kts), in target/android/.
# With --release it is an .apk without a signature, which no phone installs until
# scripts/sign-android.sh has signed it.
#
# Usage: scripts/build-android.sh [--release] [TARGET...]   (default: aarch64 armv7 x86_64)
#
# Needs the Android SDK and NDK (ANDROID_HOME, NDK_HOME), a JDK 17 or newer, the Rust targets
# (aarch64-linux-android, armv7-linux-androideabi, x86_64-linux-android), the Tauri CLI
# (`cargo install tauri-cli --version "^2" --locked`), cargo-about, and the app's npm
# packages (`make ui-deps`).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

release=
if [ "${1:-}" = --release ]; then
  release=yes
  shift
fi
[ $# -gt 0 ] || set -- aarch64 armv7 x86_64
project=crates/android/gen/android

scripts/third-party-licenses.sh "$project/app/src/main/assets/THIRD-PARTY-LICENSES.txt"

# Android tells newer from older by a number, which Tauri makes from 0.2.0 alone. Ours counts the
# test versions too: 0.2.0-rc.2 is 200002, and 0.2.0 is 200099.
version=$(sed -nE 's/^version = "(.*)"$/\1/p' Cargo.toml | head -n 1)
if ! [[ $version =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)(-rc\.([0-9]{1,2}))?$ ]]; then
  echo "No number for version '$version': only versions like 0.2.0 and 0.2.0-rc.1 have one" >&2
  exit 1
fi
code=$(((BASH_REMATCH[1] * 1000000 + BASH_REMATCH[2] * 1000 + BASH_REMATCH[3]) * 100 + 10#${BASH_REMATCH[5]:-99}))
config="{\"bundle\":{\"android\":{\"versionCode\":$code}}}"

if [ -n "$release" ]; then
  export ORG_GRADLE_PROJECT_unsigned=true
  build=(--apk)
else
  # Test builds can be looked into over USB; the tests on an emulator do that.
  build=(--apk --aab --features devtools)
fi
(cd crates/android && cargo tauri android build --ci --config "$config" "${build[@]}" --target "$@")

echo "Java libraries in the app:"
libraries=$(cd "$project" && ./gradlew --quiet :app:dependencies --configuration universalReleaseRuntimeClasspath |
  awk '/--- [a-z][^ ]*:/ { # group:name:asked for -> what it got (*)
    sub(/.*--- /, ""); sub(/ \([*cn]\)$/, "")
    n = split($0, versions, " -> "); split(versions[1], id, ":")
    print id[1] ":" id[2] ":" (n > 1 ? versions[2] : id[3])
  }' | sort -u)
echo "$libraries"
[ -n "$libraries" ]
if grep -vFf <(grep -v '^#' crates/android/java-libraries.txt) <<< "$libraries"; then
  echo "The libraries above aren't in crates/android/java-libraries.txt" >&2
  exit 1
fi

outputs="$project/app/build/outputs"
mkdir -p target/android
if [ -n "$release" ]; then
  cp "$outputs/apk/universal/release/app-universal-release-unsigned.apk" target/android/audio-ninja-android-unsigned.apk
else
  cp "$outputs/apk/universal/release/app-universal-release.apk" target/android/audio-ninja-android-test.apk
  cp "$outputs/bundle/universalRelease/app-universal-release.aab" target/android/audio-ninja-android-test.aab
fi
ls -l target/android
