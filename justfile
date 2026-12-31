# what there is
default:
    @just --list

# everything, as it is released
build:
    cargo build --release --locked

# from the sources into ~/.local, on Linux
install: build
    scripts/install.sh install

# and away again; chats and settings stay
uninstall:
    scripts/install.sh uninstall

# the archive of a release for this system
bundle folder="out":
    scripts/bundle.sh {{ quote(folder) }}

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

# a new version: the number, the changelog, a commit and a tag. Nothing is pushed
release version:
    scripts/release.sh {{ quote(version) }}
