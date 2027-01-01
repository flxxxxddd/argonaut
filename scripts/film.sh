#!/usr/bin/env bash
# Draws the moving picture of the README again, into assets/screenshots/film.webp. It needs ffmpeg, Pillow and numpy.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-film.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

mkdir "$work/look"
echo '{"mode":"dark"}' | tee "$work/look/look.json" >"$work/look/own.json"
echo '{}' >"$work/look/shell.json"
LOOK=$work/look cargo run -q --release -p argonaut --features shots --example pictures -- "$work" film
python3 -I scripts/film.py "$work/film.mkv" "$work/film.txt" assets/screenshots/film.webp
ls -l assets/screenshots/film.webp
