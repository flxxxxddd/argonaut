#!/usr/bin/env bash
# Draws packaging/macos/argonaut.icns from the icon. Needed only when the icon has changed: rsvg-convert and python3.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-icon.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
for n in 16 32 64 128 256 512 1024; do
    rsvg-convert -w "$n" packaging/icons/cloud.cyka.argonaut.svg -o "$work/$n.png"
done
python3 -I - "$work" packaging/macos/argonaut.icns <<'P'
import struct, sys
# the name of a size, and for a screen with twice as many dots
kinds = [("icp4", 16), ("icp5", 32), ("ic11", 32), ("icp6", 64), ("ic12", 64), ("ic07", 128),
         ("ic08", 256), ("ic13", 256), ("ic09", 512), ("ic14", 512), ("ic10", 1024)]
all = b""
for kind, size in kinds:
    data = open(f"{sys.argv[1]}/{size}.png", "rb").read()
    all += kind.encode() + struct.pack(">I", len(data) + 8) + data
open(sys.argv[2], "wb").write(b"icns" + struct.pack(">I", len(all) + 8) + all)
P
