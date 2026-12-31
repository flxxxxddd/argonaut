#!/usr/bin/env bash
# What the changelog says of a version: scripts/notes.sh [VERSION]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=${1:-$(scripts/version.sh)}
notes=$(awk -v v="## [$version]" 'index($0, "## [") == 1 {on = index($0, v) == 1; next} /^\[.*\]: / {on = 0} on' CHANGELOG.md)
[[ -n ${notes//[[:space:]]/} ]] || { echo "CHANGELOG.md says nothing of $version" >&2; exit 1; }
printf '%s\n' "$notes" | sed -e '/./,$!d'
