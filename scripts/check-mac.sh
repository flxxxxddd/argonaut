#!/usr/bin/env bash
# Whether the code compiles for macOS, from a Linux with zig and rustup. It links and runs nothing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
tools=$(mktemp -d "${TMPDIR:-/tmp}/argonaut-cc.XXXXXX")
trap 'rm -rf -- "$tools"' EXIT
# the cc crate names the target in the words of clang, zig wants its own
cat >"$tools/cc" <<'S'
#!/bin/sh
for a; do shift; case "$a" in --target=*|-arch|arm64|-mmacosx-version-min=*) ;; *) set -- "$@" "$a" ;; esac; done
exec zig cc -target aarch64-macos "$@"
S
printf '#!/bin/sh\nexec zig ar "$@"\n' >"$tools/ar"
chmod +x "$tools"/*
export CC_aarch64_apple_darwin="$tools/cc" AR_aarch64_apple_darwin="$tools/ar"
cargo check --locked --target aarch64-apple-darwin -p argonaut-platform -p argonaut-engine "$@"
