#!/usr/bin/env bash
# Builds the whisper that goes with a release, from its own sources: scripts/build-whisper.sh FOLDER
# It needs cmake and a C++ compiler, on Linux also glslc and the headers of vulkan and spir-v.
set -euo pipefail

version=1.9.6
hash=7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445

to=$(mkdir -p "${1:?where to}" && cd "$1" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-whisper.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

curl -fsSL -o "$work/source.tar.gz" "https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v$version.tar.gz"
if command -v sha256sum >/dev/null; then sum=(sha256sum); else sum=(shasum -a 256); fi
echo "$hash  $work/source.tar.gz" | "${sum[@]}" -c - >/dev/null
tar xzf "$work/source.tar.gz" -C "$work"

how=(-DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF)
case $(uname) in
    Darwin) how+=(-DGGML_METAL_EMBED_LIBRARY=ON -DCMAKE_OSX_DEPLOYMENT_TARGET=12.0) ;;
    *) how+=(-DGGML_VULKAN=ON) ;;
esac
cmake -S "$work/whisper.cpp-$version" -B "$work/build" "${how[@]}" >"$work/log" 2>&1 ||
    { tail -40 "$work/log"; exit 1; }
cmake --build "$work/build" --target whisper-cli --parallel "${JOBS:-$(getconf _NPROCESSORS_ONLN)}" >>"$work/log" 2>&1 ||
    { tail -60 "$work/log"; exit 1; }
strip "$work/build/bin/whisper-cli"
install -m 755 "$work/build/bin/whisper-cli" "$to/argonaut-whisper"
echo "$to/argonaut-whisper"
