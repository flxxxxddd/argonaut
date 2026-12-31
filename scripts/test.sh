#!/usr/bin/env bash
# Builds the tests once, then runs their files side by side, away from your session and home:
#
#   scripts/test.sh [NAME…]   only the test files with these names
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."
logs=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-test.XXXXXX")
trap 'rm -rf -- "$logs"' EXIT

# `name path` of every test program
cargo test --workspace --locked --no-run --message-format=json 2>"$logs/build" |
    python3 -c '
import json, sys
for line in sys.stdin:
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("executable") and m.get("profile", {}).get("test"):
        name = m["target"]["name"]
        if "lib" in m["target"]["kind"] or "bin" in m["target"]["kind"]: name += "-unit"
        print(name, m["executable"], m["manifest_path"].rsplit("/", 1)[0])' >"$logs/programs" ||
    { cat "$logs/build"; exit 1; }

names=()
while read -r name program dir; do
    if (($#)) && [[ " $* " != *" $name "* ]]; then continue; fi
    names+=("$name")
    # no way to the session: no test may start a service or talk to a program that runs
    (cd "$dir"; code=0; env -u WAYLAND_DISPLAY -u DISPLAY DBUS_SESSION_BUS_ADDRESS=unix:path=/nowhere \
        "$program" >"$logs/$name.log" 2>&1 || code=$?; echo "$code" >"$logs/$name.code") &
done <"$logs/programs"
wait

bad=0
for name in "${names[@]}"; do
    if [[ $(<"$logs/$name.code") == 0 ]]; then echo "ok    $name"; else
        bad=1
        echo "FAIL  $name"
        tail -60 "$logs/$name.log"
    fi
done
cat "$logs"/*.log | awk '/^test result/ {p+=$4; f+=$6; i+=$8} END {print p" passed, "f" failed, "i" ignored"}'
exit "$bad"
