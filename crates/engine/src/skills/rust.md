---
name: Rust
description: Work on a Rust crate with the checks it already has
version: 1
triggers: rust, cargo, crate, clippy
---
- Look at Cargo.toml, the lock file and the tests before changing code.
- Keep the lock file: build and test with --locked, and say so when a new dependency is really needed.
- Order of checks: cargo fmt --check, cargo clippy --all-targets -- -D warnings, cargo test, then a release build when the result is used.
- Return errors instead of panicking on input from outside. No unwrap on data of the user, the network or a file.
- Add a test that fails without the change.
