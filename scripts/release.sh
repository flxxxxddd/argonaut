#!/usr/bin/env bash
# Makes a version of what is on main: scripts/release.sh 0.2.0
#
# It sets the number, turns "Unreleased" of the changelog into the version, commits and tags. It pushes nothing: look at
# it first, then `git push origin main v0.2.0`. The tag is what makes GitHub build and hand out the release.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=${1:?which version}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "a version is three numbers, like 0.2.0" >&2; exit 2; }
[[ -z $(git status --porcelain) ]] || { echo "there are changes that are not committed" >&2; exit 1; }
[[ $(git branch --show-current) == main ]] || { echo "releases are made of main" >&2; exit 1; }
! git rev-parse -q --verify "refs/tags/v$version" >/dev/null || { echo "v$version is there already" >&2; exit 1; }

old=$(scripts/version.sh)
sed -i "/^\[workspace.package\]/,/^\[/s/^version = \".*\"/version = \"$version\"/" Cargo.toml
cargo update --workspace --offline --quiet
python3 -I - "$version" "$(date +%F)" "$(git tag --list "v$old")" <<'P'
import re, sys
version, today, before = sys.argv[1:]
home = "https://github.com/flxxxxddd/argonaut"
text = open("CHANGELOG.md").read()
new = text.replace("## [Unreleased]\n", f"## [Unreleased]\n\n## [{version}] - {today}\n", 1)
if new == text:
    sys.exit("the changelog has no part that is called Unreleased")
new = re.sub(r"^\[Unreleased\]: .*$", f"[Unreleased]: {home}/compare/v{version}...main", new, flags=re.M)
link = f"{home}/compare/{before}...v{version}" if before else f"{home}/releases/tag/v{version}"
new = new.replace("...main\n", f"...main\n[{version}]: {link}\n", 1)
open("CHANGELOG.md", "w").write(new)
P
scripts/notes.sh "$version" >/dev/null
git commit -qam "chore(release): $version"
git tag -a "v$version" -m "Argonaut $version"
git show --stat --format='%h %s' HEAD
echo "now: git push origin main v$version"
