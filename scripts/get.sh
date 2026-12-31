#!/bin/sh
# Installs the newest Argonaut for this user, or takes it away again:
#
#   curl -fsSL https://github.com/flxxxxddd/argonaut/releases/latest/download/install.sh | sh
#   curl -fsSL https://github.com/flxxxxddd/argonaut/releases/latest/download/install.sh | sh -s -- --remove
#
# Linux: into ~/.local/share/argonaut, with a link in ~/.local/bin and an entry in the menu.
# macOS: Argonaut.app into /Applications, or into ~/Applications when that one is not yours.
# It needs no root. From then on it renews itself. Chats and settings are never touched.
set -eu

feed=${ARGONAUT_FEED:-https://github.com/flxxxxddd/argonaut/releases/latest/download/argonaut.json}
data=${XDG_DATA_HOME:-$HOME/.local/share}
root=$data/argonaut
bin=$HOME/.local/bin
id=cloud.cyka.argonaut

say() { printf '%s\n' "$*"; }
die() { say "$*" >&2; exit 1; }
has() { command -v "$1" >/dev/null 2>&1; }
menu() {
    if has update-desktop-database; then update-desktop-database -q "$data/applications" 2>/dev/null || true; fi
    if has gtk-update-icon-cache && [ -f "$data/icons/hicolor/index.theme" ]; then
        gtk-update-icon-cache -q "$data/icons/hicolor" 2>/dev/null || true
    fi
}
case $(uname -s) in
    Linux) system=linux ;;
    Darwin) system=macos ;;
    *) die "argonaut is for Linux and macOS" ;;
esac
case $(uname -m) in
    x86_64 | amd64) target=$system-x86_64 ;;
    arm64 | aarch64) target=$system-aarch64 ;;
    *) die "there is no argonaut for $(uname -m)" ;;
esac
apps=/Applications
[ -w "$apps" ] || apps=$HOME/Applications

if [ "${1:-}" = --remove ]; then
    if [ "$system" = linux ]; then
        has systemctl && systemctl --user disable --now argonaut.service 2>/dev/null || true
        rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/argonaut.service"
        if [ -L "$bin/argonaut" ]; then rm -f "$bin/argonaut"; fi
        rm -f "$data/applications/$id.desktop" "$data/icons/hicolor/scalable/apps/$id.svg"
        rm -rf "$root/versions" "$root/new" "$root/current"
        rmdir "$root" 2>/dev/null || true
        menu
    else
        launchctl bootout "gui/$(id -u)/$id.engine" 2>/dev/null || true
        rm -f "$HOME/Library/LaunchAgents/$id.engine.plist"
        rm -rf "$apps/Argonaut.app"
    fi
    say "argonaut is gone, your chats and settings are still there"
    exit 0
fi

has curl || die "it needs curl"
work=$(mktemp -d "${TMPDIR:-/tmp}/argonaut.XXXXXX")
trap 'rm -rf "$work"' EXIT
curl -fsSL "$feed" -o "$work/feed" || die "there is no list of versions, is the net there?"
# one line of the list belongs to one word of it
version=$(sed -n 's/^  "version": "\([0-9.]*\)",*$/\1/p' "$work/feed")
part=$(sed -n "/^    \"$target\": {/,/^    }/p" "$work/feed")
url=$(say "$part" | sed -n 's/.*"url": "\([^"]*\)".*/\1/p')
sum=$(say "$part" | sed -n 's/.*"sha256": "\([0-9a-f]*\)".*/\1/p')
[ -n "$version" ] && [ -n "$url" ] && [ ${#sum} -eq 64 ] || die "there is no argonaut for $target yet"

say "argonaut $version for $target"
curl -fL --progress-bar "$url" -o "$work/archive" || die "it did not come"
if has sha256sum; then got=$(sha256sum "$work/archive"); else got=$(shasum -a 256 "$work/archive"); fi
[ "${got%% *}" = "$sum" ] || die "the archive is not what it should be, nothing was changed"
mkdir "$work/new"
tar -xzf "$work/archive" -C "$work/new"

if [ "$system" = macos ]; then
    mkdir -p "$apps"
    rm -rf "$apps/Argonaut.app"
    mv "$work/new/Argonaut.app" "$apps/Argonaut.app"
    say "Argonaut.app is in $apps"
    exit 0
fi
"$work/new/argonaut" --version >/dev/null || die "it does not start on this system"
mkdir -p "$root/versions" "$bin" "$data/applications" "$data/icons/hicolor/scalable/apps"
rm -rf "$root/versions/$version"
mv "$work/new" "$root/versions/$version"
ln -sfn "versions/$version" "$root/current"
ln -sf "$root/current/argonaut" "$bin/argonaut"
sed "s|^Exec=argonaut|Exec=\"$bin/argonaut\"|" "$root/current/share/applications/$id.desktop" >"$data/applications/$id.desktop"
cp "$root/current/share/icons/$id.svg" "$data/icons/hicolor/scalable/apps/$id.svg"
menu
say "it is in the menu, and here: $bin/argonaut"
has bwrap || say "without bubblewrap there is no fence around commands, your package manager has it"
