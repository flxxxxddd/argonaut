#!/usr/bin/env bash
# Writes the list that programs look for new versions in, and signs it: scripts/feed.sh FOLDER
#
# FOLDER has the archives of all systems. The key is in ARGONAUT_KEY, or in the file ARGONAUT_KEY_FILE. Its open half
# is crates/update/src/key.pub, and nothing is written when the two do not belong together.
set -euo pipefail

folder=$(cd "${1:?where are the archives}" && pwd)
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=$(scripts/version.sh)
home=https://github.com/flxxxxddd/argonaut/releases
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-feed.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

(umask 077 && if [[ -n ${ARGONAUT_KEY:-} ]]; then printf '%s\n' "$ARGONAUT_KEY" >"$work/key"; else cat "${ARGONAUT_KEY_FILE:?there is no key}" >"$work/key"; fi)
openssl pkey -in "$work/key" -pubout -outform DER | tail -c 32 | cmp - crates/update/src/key.pub

python3 -I - "$folder" "$version" "${FEED_HOME:-$home/download/v$version}" "$home/tag/v$version" >"$work/argonaut.json" <<'P'
import hashlib, json, pathlib, sys
folder, version, home, page = sys.argv[1:]
files = {}
for at in sorted(pathlib.Path(folder).glob(f"argonaut-{version}-*.tar.gz")):
    data = at.read_bytes()
    target = at.name.removeprefix(f"argonaut-{version}-").removesuffix(".tar.gz")
    files[target] = {"url": f"{home}/{at.name}", "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}
if not files:
    sys.exit(f"there are no archives of {version} in {folder}")
print(json.dumps({"version": version, "page": page, "files": files}, indent=2))
P
openssl pkeyutl -sign -rawin -inkey "$work/key" -in "$work/argonaut.json" -out "$work/sign"
od -An -v -tx1 "$work/sign" | tr -d ' \n' >"$folder/argonaut.json.sig"
mv "$work/argonaut.json" "$folder/argonaut.json"
echo "$folder/argonaut.json"
