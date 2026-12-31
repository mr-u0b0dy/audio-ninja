#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Prints the text of a version's release page: what CHANGELOG.md says about it before its
# first list ("### ..."), or everything if it starts with a list. Fails if there is nothing.
#
# Usage: scripts/release-notes.sh [VERSION]   (such as 0.2.0; without one, "Unreleased")
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

version="${1:-Unreleased}"
notes=$(awk -v heading="## [$version]" '
  /^## \[/ || /^\[[^]]+\]: / { found = index($0, heading) == 1; next }
  found' CHANGELOG.md)
if ! grep -q '[^[:space:]]' <<< "$notes"; then
  echo "CHANGELOG.md has nothing under ## [$version]" >&2
  exit 1
fi

# The part before the lists is written for people who want to use it.
intro=$(sed '/^### /,$d' <<< "$notes")
if grep -q '[^[:space:]]' <<< "$intro"; then
  notes="$intro"
fi

# GitHub takes 125,000 characters.
if [ "${#notes}" -gt 120000 ]; then
  notes="${notes:0:120000}
…

The rest is in CHANGELOG.md."
fi
# A release page starts a new line wherever the text does, so put each paragraph on one.
awk '
  function flush() { if (line != "") print line; line = "" }
  /^[[:space:]]*$/ { flush(); print ""; next }
  /^(#|\|)/ { flush(); print; next }
  /^[[:space:]]*(-|[0-9]+\.) / { flush(); line = $0; next }
  { sub(/^[[:space:]]+/, ""); line = line == "" ? $0 : line " " $0 }
  END { flush() }' <<< "$notes"
