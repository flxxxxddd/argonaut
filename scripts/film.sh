#!/usr/bin/env bash
# Draws the moving picture of the README again, into assets/screenshots/film.webp. It needs ffmpeg and Pillow.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-film.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

cargo run -q -p argonaut --features shots --example pictures -- "$work" film
python3 -I - "$work/film.mkv" assets/screenshots/film.webp <<'P'
import subprocess, sys
from PIL import Image

film, to = sys.argv[1:]
size = (1280, 800)
raw = subprocess.run(["ffmpeg", "-v", "error", "-i", film, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                     stdout=subprocess.PIPE, check=True).stdout
n = size[0] * size[1] * 3
first, *rest = [Image.frombytes("RGB", size, raw[i:i + n]) for i in range(0, len(raw), n)]
# whole pictures now and then: without them the rest of what has moved stays as spots
first.save(to, save_all=True, append_images=rest, duration=40, loop=0, quality=84, method=4, allow_mixed=True, kmin=9, kmax=25)
P
ls -l assets/screenshots/film.webp
