#!/usr/bin/env bash
# Makes the archive of a release for the system it runs on: scripts/bundle.sh FOLDER
#
# On Linux it holds the programs and what the menu needs, on macOS Argonaut.app, and there is an image of a disk too.
# WHISPER=path takes a whisper that is built already, WHISPER=none leaves it out.
set -euo pipefail

to=$(mkdir -p "${1:?where to}" && cd "$1" && pwd)
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=$(scripts/version.sh)
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-bundle.XXXXXX")
trap 'rm -rf -- "$work"' EXIT

cargo build --release --locked -p argonaut -p argonaut-engine -p argonaut-speak
built=${CARGO_TARGET_DIR:-target}/release
programs=("$built"/argonaut{,-engine,-speak})
case ${WHISPER:-} in
    none) ;;
    "")
        whisper=$(scripts/build-whisper.sh "$work")
        programs+=("$whisper")
        ;;
    *) programs+=("$WHISPER") ;;
esac
licenses=(LICENSE-MIT LICENSE-APACHE THIRD-PARTY.md)

arch=$(uname -m)
[[ $arch != arm64 ]] || arch=aarch64
if [[ $(uname) == Darwin ]]; then
    name=argonaut-$version-macos-$arch
    app=$work/disk/Argonaut.app
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    install -m 755 "${programs[@]}" "$app/Contents/MacOS"
    install -m 644 packaging/macos/argonaut.icns "${licenses[@]}" "$app/Contents/Resources"
    sed "s/@VERSION@/$version/" packaging/macos/Info.plist >"$app/Contents/Info.plist"
    # nobody has signed it, but an arm Mac starts nothing without any sign at all
    codesign --force --deep --sign - "$app"
    # no files that only a Mac knows, they would stand beside the others elsewhere
    COPYFILE_DISABLE=1 tar -czf "$to/$name.tar.gz" -C "$work/disk" Argonaut.app
    ln -s /Applications "$work/disk/Applications"
    hdiutil create -quiet -ov -volname Argonaut -srcfolder "$work/disk" -format UDZO "$to/$name.dmg"
else
    name=argonaut-$version-linux-$arch
    root=$work/root
    mkdir -p "$root"
    install -m 755 "${programs[@]}" "$root"
    install -Dm644 packaging/applications/*.desktop -t "$root/share/applications"
    install -Dm644 packaging/icons/*.svg -t "$root/share/icons"
    install -Dm644 "${licenses[@]}" -t "$root/share/licenses"
    tar -czf "$to/$name.tar.gz" --owner=0 --group=0 --sort=name -C "$root" .
fi
echo "$to/$name.tar.gz"
