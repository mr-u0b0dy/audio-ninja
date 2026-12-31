#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Signs the Android app of a release (scripts/build-android.sh --release) with the release key:
# audio-ninja-android.apk in the folder OUT. release.yml calls it.
#
# Usage: scripts/sign-android.sh UNSIGNED.apk OUT
#        scripts/sign-android.sh --check   (only see whether the key is there and opens)
#
# The key comes from scripts/make-android-key.sh, through GitHub's secrets:
#   ANDROID_KEY            the key file, in base64
#   ANDROID_KEY_PASSWORD   its password
#   KEY_REQUIRED=true      fail without a key. Otherwise the app is signed with a throwaway key
#                          and called audio-ninja-android-trial.apk
#
# Needs a JDK and, to sign, the Android SDK's build tools (ANDROID_HOME, or both on the PATH).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

fail() {
  echo "${GITHUB_ACTIONS:+::error::}$1" >&2
  exit 1
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
key="$work/key.p12"
name=audio-ninja-android
export ANDROID_KEY_PASSWORD="${ANDROID_KEY_PASSWORD:-}"

if [ -n "${ANDROID_KEY:-}" ] && [ -n "$ANDROID_KEY_PASSWORD" ]; then
  (umask 077 && base64 -d <<< "$ANDROID_KEY" > "$key") 2> /dev/null ||
    fail "The secret ANDROID_KEY isn't a key file in base64. Run scripts/make-android-key.sh again."
elif [ "${KEY_REQUIRED:-}" = true ]; then
  fail "The key that signs the Android app isn't in GitHub's settings, so nothing was built or published. Run scripts/make-android-key.sh on your computer, then press 'Re-run failed jobs' here. docs-site/src/content/docs/developers/releasing.md has the steps."
else
  echo "${GITHUB_ACTIONS:+::warning::}No key for the Android app: this trial signs it with a throwaway one. A release would stop here."
  name=audio-ninja-android-trial
  ANDROID_KEY_PASSWORD=throwaway
  keytool -genkeypair -keystore "$key" -storetype PKCS12 -storepass:env ANDROID_KEY_PASSWORD \
    -alias audio-ninja -keyalg RSA -keysize 2048 -validity 2 -dname "CN=Audio Ninja trial" 2> /dev/null
fi

# The certificate's SHA-256, as `apksigner` prints it. It is public: every signed file has it.
want=$(keytool -exportcert -keystore "$key" -storepass:env ANDROID_KEY_PASSWORD -alias audio-ninja 2> /dev/null |
  sha256sum | cut -d ' ' -f 1) ||
  fail "The Android key doesn't open: the secrets ANDROID_KEY and ANDROID_KEY_PASSWORD don't belong together. Run scripts/make-android-key.sh again."
echo "The key opens. Its certificate has the SHA-256 $want"
if [ "${1:-}" = --check ]; then exit 0; fi

[ $# = 2 ] || fail "Usage: scripts/sign-android.sh UNSIGNED.apk OUT"
unsigned=$1
out="$2/$name.apk"
if [ -n "${ANDROID_HOME:-}" ]; then
  tools=$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 -name '*[0-9]' | sort -V | tail -n 1)
  PATH="$tools:$PATH"
fi

# With a signature already, somebody has built it in another way.
if apksigner verify --min-sdk-version 29 "$unsigned" > /dev/null 2>&1; then
  fail "$unsigned is signed already"
fi
mkdir -p "$2"
apksigner sign --ks "$key" --ks-pass env:ANDROID_KEY_PASSWORD --ks-key-alias audio-ninja \
  --min-sdk-version 29 --v4-signing-enabled false --out "$out" "$unsigned"

certificates=$(apksigner verify --min-sdk-version 29 --print-certs "$out")
echo "$certificates"
if [ "$(sed -n 's/.*certificate SHA-256 digest: //p' <<< "$certificates" | sort -u)" != "$want" ]; then
  fail "$out isn't signed with the key, or not only with it"
fi
# Android doesn't start libraries that aren't aligned to its memory pages.
zipalign -c -P 16 4 "$out" || fail "$out isn't aligned"
ls -l "$2"
