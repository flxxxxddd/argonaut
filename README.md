<div align="center">

# Argonaut

**An AI agent for your computer that asks before it acts.**<br>
An engine in Rust, a window in [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), for Linux and macOS.

[What it does](#what-it-does) · [Build](#build) · [Documentation](#documentation) · [Status](#status) · [License](#license)

</div>

You bring the model: a server that speaks the Anthropic or the OpenAI protocol, in the cloud or on your desk. Argonaut
brings the hands, and keeps them on a leash you hold.

## What it does

- **Works in a project.** Reads, searches, edits with a diff you see first, runs commands in a real terminal. Every edit
  can be taken back.
- **Stays behind a fence.** A command of a project sees the project, the system to read, and an empty home. What needs
  more is a question of its own, each time.
- **Plans and asks.** In plan mode nothing changes until you have approved the plan. Questions come as cards, one at a time.
- **Shares the work.** Helpers read side by side, or change a copy of the project. You take their changes or throw them away.
- **Reads the web**, through the server of the model or a SearXNG of your own.
- **Remembers what fits.** A long chat is retold by a quick model before it gets too large. The whole text stays.
- **Goes on without the window**, as a service of your login.
- **Has the same chats on all of your computers.** They are sealed before they leave; the server keeps boxes it cannot
  open. It is a small program and [you run it yourself](apps/sync).

## Build

```sh
cargo build --release --locked    # everything, into target/release
just check                        # formatting, clippy and tests
```

It takes Rust 1.96 or newer. On Linux the fence needs `bubblewrap`; on macOS it uses `sandbox-exec`, which is there.

## Documentation

| | |
|:--|:--|
| [Architecture](docs/architecture.md) | the parts, what may know what, where things are kept |
| [Security](docs/security.md) | what is asked for, what the fence holds, and what it does not |
| [The sync server](apps/sync/README.md) | run your own |
| [Contributing](CONTRIBUTING.md) | how to check a change, rules for code and commits |
| [Changelog](CHANGELOG.md) | what is new |

## Status

Before the first release. The engine runs in the author's desktop shell on Linux; it moved here to get a window of its own. **The window is not
there yet.** The engine compiles for macOS and has not run there yet.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice.
