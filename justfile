# what there is
default:
    @just --list

# everything, as it is released
build:
    cargo build --release --locked

# what the CI looks at
check: fmt lint test

# are the sources formatted
fmt:
    cargo fmt --all --check

# clippy, every warning is an error
lint:
    cargo clippy --workspace --all-targets --locked -- -D warnings

# does it compile for macOS, from Linux with zig and rustup
mac:
    scripts/check-mac.sh

# the tests, all or some files: just test fence typed
test *names:
    scripts/test.sh {{ names }}

# do the commit messages follow the rules
commits range="HEAD":
    scripts/check-commits.sh {{ quote(range) }}
