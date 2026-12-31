#!/usr/bin/env bash
# The version of the sources, or whether a tag is that one: scripts/version.sh [TAG]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
if [[ -n ${1:-} && $1 != "v$version" ]]; then
    echo "the tag is $1, and the sources are v$version" >&2
    exit 1
fi
echo "$version"
