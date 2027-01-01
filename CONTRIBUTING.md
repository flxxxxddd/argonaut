# Contributing

Bug reports, fixes and ideas are welcome. For something large, open an issue first, so that no work is lost.
A hole in the fence or in what is asked for belongs into a private report, see [docs/security.md](docs/security.md#reports).

## Build and check

```sh
just check          # formatting, clippy and tests, the same as the CI
just test fence     # one file of tests
```

`just test` runs the files of tests side by side, with homes of their own and no way to your session. No test talks to a
real model or needs a key.

How the code is laid out is in [docs/architecture.md](docs/architecture.md).

## Code

- `cargo fmt`, and no warnings of clippy.
- Everything is in English: names, comments, the interface, documentation.
- A comment says why, not what.
- What differs between systems is in `crates/platform`, and the engine has no `cfg(target_os)`. The window asks for the
  system only where it meets the desktop: its edge, its menu, its keys.
- The engine does not know the window. Whatever a window needs goes through the protocol.
- A tool or a service may be missing. Look first, and say in words what does not work.
- What changes something of the user's asks first. A new tool comes with a test that shows it asking.
- Keys never go into an event, a log, a test or a message of an error.
- A new dependency needs a license that goes with MIT and Apache-2.0.

## Commits

[Conventional Commits](https://www.conventionalcommits.org), in English:

```text
type(scope): what it does now

Why, when that is not clear from the subject.
```

- **type**: `feat`, `fix`, `docs`, `style`, `refactor`, `perf`, `test`, `build`, `ci`, `chore`, `revert`
- **scope**: the crate or program, for example `engine` or `sync`; leave it out when it is about everything
- the subject is in the imperative, at most 72 letters, without a dot at the end
- one change in one commit
- `!` before the colon and a `BREAKING CHANGE:` line when settings, the protocol or arguments stop working
- no `Co-Authored-By` lines

`just commits origin/main..` checks them; the CI does the same.

## Changes that people notice

Add a line to the *Unreleased* part of [CHANGELOG.md](CHANGELOG.md).

## A release

The version is in one place, `Cargo.toml`, and follows [Semantic Versioning](https://semver.org).

```sh
just release 0.2.0               # the number, the changelog, a commit and a tag
git push origin main v0.2.0      # the tag makes GitHub build, sign and hand it out
```

Before it, `scripts/known.py` brings the table of known models up to date. Look at what changed in it.

[release.yml](.github/workflows/release.yml) builds on Linux and macOS and signs the list of versions with the secret
`ARGONAUT_KEY`. Its open half is `crates/update/src/key.pub`. Who changes the key shuts out everybody who has the program:
they look for the old one.

## License of your work

What you send in is under MIT OR Apache-2.0, like the rest, without further conditions.
