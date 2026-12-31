#!/usr/bin/env bash
# What a build needs on Ubuntu 24.04 or newer: scripts/ci-ubuntu.sh [release]
set -euo pipefail
sudo=$(command -v sudo || true)
all=(pkg-config libasound2-dev libfontconfig-dev libwayland-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev)
if [[ ${1:-} == release ]]; then
    all+=(cmake make g++ glslc libvulkan-dev spirv-headers)
else
    all+=(bubblewrap imagemagick poppler-utils)
fi
$sudo apt-get update -q
DEBIAN_FRONTEND=noninteractive $sudo apt-get install -yq --no-install-recommends "${all[@]}"
