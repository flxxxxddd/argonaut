#!/usr/bin/env bash
# Whether the code compiles for macOS, from a Linux with zig and rustup. It links and runs nothing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
target=aarch64-apple-darwin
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
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-target}
check=(cargo check --locked --target "$target" --features gpui_platform/runtime_shaders)

# only a Mac can put the shaders of the window together: here an empty file stands for them
"${check[@]}" -p argonaut "$@" >/dev/null 2>&1 || true
for out in "$CARGO_TARGET_DIR/$target"/debug/build/gpui_platform_apple/*/out; do
    [[ -e $out/stitched_shaders.metal ]] || : >"$out/stitched_shaders.metal"
done
"${check[@]}" --workspace --all-targets "$@"
