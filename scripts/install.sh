#!/usr/bin/env bash
# Puts what was built from the sources in place, or takes it away. For Linux; on a Mac scripts/bundle.sh makes the app.
#
#   scripts/install.sh install [--prefix DIR] [--destdir DIR]
#   scripts/install.sh uninstall [--prefix DIR] [--destdir DIR]
#
# --prefix   where it goes, ~/.local without it; /usr for a package
# --destdir  a folder in front of the prefix, for those who make packages
#
# WHISPER=path takes along a whisper that was built with scripts/build-whisper.sh. Without it speaking needs the
# whisper-cli of the system.
set -euo pipefail

root="$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/.." && pwd)"
what="${1:-}"
[ $# -eq 0 ] || shift
prefix="${HOME:-}/.local"
destdir=""
while [ $# -gt 0 ]; do
    case "$1" in
        --prefix) prefix="${2:?--prefix wants a folder}"; shift 2 ;;
        --destdir) destdir="${2:?--destdir wants a folder}"; shift 2 ;;
        *) echo "install.sh: what is $1?" >&2; exit 2 ;;
    esac
done
[[ $prefix == /* ]] || { echo "install.sh: the prefix has to begin with /" >&2; exit 2; }

built="${CARGO_TARGET_DIR:-$root/target}/release"
bin="$destdir$prefix/bin"
share="$destdir$prefix/share"
id=cloud.cyka.argonaut

refresh() {
    [ -z "$destdir" ] || return 0
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database -q "$share/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null && [ -f "$share/icons/hicolor/index.theme" ]; then
        gtk-update-icon-cache -q "$share/icons/hicolor" 2>/dev/null || true
    fi
}
# beside the old one and then over it: a running program keeps its file
put() {
    install -Dm755 "$1" "$bin/.$2.new"
    mv "$bin/.$2.new" "$bin/$2"
}

case "$what" in
    install)
        for p in argonaut argonaut-engine argonaut-speak; do
            [ -x "$built/$p" ] || { echo "install.sh: $built/$p is not built, run: just build" >&2; exit 1; }
        done
        for p in argonaut argonaut-engine argonaut-speak; do put "$built/$p" "$p"; done
        [ -z "${WHISPER:-}" ] || put "$WHISPER" argonaut-whisper
        install -Dm644 "$root/packaging/applications/$id.desktop" -t "$share/applications"
        install -Dm644 "$root/packaging/icons/$id.svg" -t "$share/icons/hicolor/scalable/apps"
        install -Dm644 "$root"/LICENSE-MIT "$root"/LICENSE-APACHE "$root"/THIRD-PARTY.md -t "$share/licenses/argonaut"
        refresh
        echo "argonaut is in $destdir$prefix"
        ;;
    uninstall)
        rm -f "$bin"/argonaut{,-engine,-speak,-whisper} "$share/applications/$id.desktop" \
            "$share/icons/hicolor/scalable/apps/$id.svg"
        rm -f "$share"/licenses/argonaut/{LICENSE-MIT,LICENSE-APACHE,THIRD-PARTY.md}
        [ ! -d "$share/licenses/argonaut" ] || rmdir --ignore-fail-on-non-empty "$share/licenses/argonaut"
        refresh
        echo "argonaut is gone; your chats and settings are still there"
        ;;
    *)
        sed -n '2,11s/^# \{0,1\}//p' "$0"
        exit 2
        ;;
esac
