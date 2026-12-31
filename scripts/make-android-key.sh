#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# For the maintainer, once: makes the key that signs the Android app of every release, and puts
# it into GitHub's settings, where only a release and a trial run on main can use it.
#
# Usage: scripts/make-android-key.sh [FOLDER]   (default: ~/audio-ninja-android-key)
#
# If the folder has the key already, such as from a backup, it only puts it into GitHub's
# settings. Needs `keytool`, which comes with Java, and GitHub's `gh`, signed in as an
# administrator of the repository. It never shows the password.
set -euo pipefail

repo="${GH_REPO:-mr-u0b0dy/audio-ninja}"
environment=android-signing
folder="${1:-$HOME/audio-ninja-android-key}"
key="$folder/audio-ninja-android.p12"

fail() {
  echo "$1" >&2
  exit 1
}

command -v keytool > /dev/null ||
  fail "This needs keytool, which comes with Java. Install your system's OpenJDK package, then start again."
command -v gh > /dev/null || fail "This needs GitHub's program gh: https://cli.github.com"
[ "$(gh api "repos/$repo" --jq .permissions.admin)" = true ] ||
  fail "gh isn't signed in as an administrator of $repo. Run: gh auth login"

# A second key would end updates for everyone who has the app.
if [ ! -e "$key" ] &&
  secrets=$(gh api "repos/$repo/environments/$environment/secrets" --jq '.secrets[].name' 2> /dev/null) &&
  grep -qx ANDROID_KEY <<< "$secrets"; then
  fail "GitHub has a key already, and $key isn't there. With a new key nobody could update the app.
Put your backup of audio-ninja-android.p12 into $folder and start again."
fi

if [ -e "$key" ]; then
  echo "Using the key in $key"
  read -rsp "Its password: " ANDROID_KEY_PASSWORD && echo
  export ANDROID_KEY_PASSWORD
else
  echo "Choose a password for the key and write it into your password manager now."
  echo "Without it, the key is useless. At least 12 letters, digits and signs, no spaces."
  while true; do
    read -rsp "Password: " ANDROID_KEY_PASSWORD && echo
    if ! LC_ALL=C grep -qE '^[!-~]{12,}$' <<< "$ANDROID_KEY_PASSWORD"; then
      echo "That one is too short or has a sign that isn't on every keyboard. Try another."
      continue
    fi
    read -rsp "Again: " again && echo
    [ "$ANDROID_KEY_PASSWORD" = "$again" ] && break
    echo "These two differ. Try again."
  done
  export ANDROID_KEY_PASSWORD
  mkdir -p "$folder"
  chmod 700 "$folder"
  # The name is in every copy of the app, so it is the project's. 10,000 days are 27 years.
  (umask 077 && keytool -genkeypair -keystore "$key" -storetype PKCS12 -storepass:env ANDROID_KEY_PASSWORD \
    -alias audio-ninja -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Audio Ninja" 2> /dev/null) ||
    fail "keytool couldn't make the key"
fi

fingerprint=$(keytool -exportcert -keystore "$key" -storepass:env ANDROID_KEY_PASSWORD -alias audio-ninja \
  2> /dev/null | sha256sum | cut -d ' ' -f 1) || fail "The key doesn't open with this password. Nothing was changed on GitHub."

echo
echo "The key is in $key"
echo "Copy this file now to a second place, such as a USB stick. If you lose it or its"
echo "password, nobody can update the app: everyone has to remove it and install it again."
read -rp "Press Enter when you have a copy. " _

# Only main and version tags get the key: no pull request and no other branch.
if [ "$(gh api "repos/$repo/environments/$environment" --jq .deployment_branch_policy.custom_branch_policies 2> /dev/null)" != true ]; then
  gh api -X PUT "repos/$repo/environments/$environment" --silent --input - <<< \
    '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}'
fi
policies="repos/$repo/environments/$environment/deployment-branch-policies"
have=$(gh api "$policies" --jq '.branch_policies[] | "\(.type) \(.name)"')
for policy in "branch main" "tag v*"; do
  grep -qxF "$policy" <<< "$have" ||
    gh api -X POST "$policies" --silent -f type="${policy%% *}" -f name="${policy#* }"
done
base64 < "$key" | tr -d '\n' | gh secret set ANDROID_KEY --env "$environment" --repo "$repo"
printf %s "$ANDROID_KEY_PASSWORD" | gh secret set ANDROID_KEY_PASSWORD --env "$environment" --repo "$repo"

echo
echo "Done. GitHub signs the Android app of each release with this key."
echo "Its certificate has the SHA-256 $fingerprint"
echo "To try it without publishing anything: gh workflow run release.yml --ref main --repo $repo"
