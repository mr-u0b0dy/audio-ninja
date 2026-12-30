#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
#
# Prints what CHANGELOG.md says about a version: the text of its release page. Fails if
# there is nothing.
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

# GitHub takes 125,000 characters.
if [ "${#notes}" -gt 120000 ]; then
  notes="${notes:0:120000}
…

The rest is in CHANGELOG.md."
fi
printf '%s\n' "$notes"
