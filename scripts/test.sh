#!/usr/bin/env bash
# Builds the tests once, then runs their files side by side, away from your session and home:
#
#   scripts/test.sh [NAME…]   only the test files with these names
#
# AT_ONCE says how many files run at the same time. Each of them starts engines of its own.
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
        if "lib" in m["target"]["kind"]: name += "-unit"
        # a library and its program often have the same name, and each needs a log of its own
        if "bin" in m["target"]["kind"]: name += "-bin"
        print(name, m["executable"], m["manifest_path"].rsplit("/", 1)[0])' >"$logs/programs" ||
    { cat "$logs/build"; exit 1; }

cores=$(nproc 2>/dev/null || sysctl -n hw.ncpu)
at_once=${AT_ONCE:-$((cores / 2 > 2 ? cores / 2 : 2))}
# two with one name would hide what the first of them says
twice=$(cut -d' ' -f1 "$logs/programs" | sort | uniq -d)
[[ -z $twice ]] || { echo "two test programs are called $twice" >&2; exit 1; }
names=()
while read -r name program dir; do
    if (($#)) && [[ " $* " != *" $name "* ]]; then continue; fi
    names+=("$name")
    while (($(jobs -pr | wc -l) >= at_once)); do sleep .05; done
    # no way to the session: no test may start a service or talk to a program that runs
    (cd "$dir"; code=0; env -u WAYLAND_DISPLAY -u DISPLAY DBUS_SESSION_BUS_ADDRESS=unix:path=/nowhere \
        "$program" --test-threads "$((cores > 4 ? 4 : cores))" >"$logs/$name.log" 2>&1 || code=$?; echo "$code" >"$logs/$name.code") &
done <"$logs/programs"
wait

bad=0
for name in "${names[@]}"; do
    if [[ $(<"$logs/$name.code") == 0 ]]; then echo "ok    $name"; else
        bad=1
        echo "FAIL  $name"
        tail -60 "$logs/$name.log"
        # the logs on GitHub want a login, what stands on the page of a run does not
        [[ -z ${GITHUB_ACTIONS:-} ]] || grep -A3 "panicked at" "$logs/$name.log" | head -c 3000 |
            python3 -c 'import sys
text = sys.stdin.read().replace("%", "%25").replace("\r", "").replace("\n", "%0A")
print(f"::error title={sys.argv[1]}::{text or sys.argv[1]}")' "$name" || true
    fi
done
cat "$logs"/*.log | awk '/^test result/ {p+=$4; f+=$6; i+=$8} END {print p" passed, "f" failed, "i" ignored"}'
exit "$bad"
