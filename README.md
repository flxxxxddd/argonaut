<div align="center">

<img src="assets/banner.svg" alt="Argonaut" width="820">

**An AI agent for your computer that asks before it acts.**<br>
An engine in Rust, a window in [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), for Linux and macOS.

[What it does](#what-it-does) · [Install](#install) · [Documentation](#documentation) · [Status](#status) · [License](#license)

</div>

You bring the model: a server that speaks the Anthropic or the OpenAI protocol, in the cloud or on your desk. Argonaut
brings the hands, and keeps them on a leash you hold.

![Three chats work side by side, each in a terminal of its own, and the colour of the window flows. A question is typed, the agent reads, shows its edit as a diff and asks before it runs a command; the tests pass, the answer is written, and the chats come back beside it](assets/screenshots/film.webp)

## What it does

- **Comes when you call it.** One key, in any program, opens a small window over everything. Ask, read, go on with your work.
- **Works in a project.** Reads, searches, edits with a diff you see first, runs commands in a real terminal. Every edit
  can be taken back.
- **Shows how it was made.** The work of a chat plays as a film, file by file and line by line. Stop at any moment, and put
  the project back to it.
- **Stays behind a fence.** A command of a project sees the project, the system to read, and an empty home. What needs
  more is a question of its own, each time.
- **Asks nothing, if you want so.** In free mode the edits and commands of a chat just go, and nothing gets out of the
  project.
- **Has a terminal for you too.** `!` before a line runs it at once, and a shell stands under or beside the chat. The agent
  sees what came out when you want it to.
- **Sees what it builds.** A page, an iPhone or Android simulator, or any program stands beside the chat. The agent looks at
  it, clicks and types like you, reads the console, and puts right what is wrong before it says that it is done. Point at
  something on it, and it goes along with your question.
- **Plans and asks.** In plan mode nothing changes until you have approved the plan. Questions come as cards, one at a time.
- **Asks several models at once.** Up to four answer side by side, each in a copy of the project. You take the best one.
- **Shares the work.** Helpers read side by side, or change a copy of the project. You take their changes or throw them away.
- **Reads the web**, through the server of the model or a SearXNG of your own.
- **Remembers what fits.** A long chat is retold ahead of time, in pieces, by a quick model. The whole text stays.
- **Says what it has used.** Days, models, money and how many novels that is, with a limit for a month if you want one.
- **Goes on where you left off elsewhere.** Your chats from Claude Code and Codex are found, and a copy of each goes on here.
- **Listens, and answers aloud.** Hold the microphone and speak, or talk without hands: it hears when you have ended, reads
  its answer to you and listens again. All of that happens on your computer.
- **Goes on without the window**, as a service of your login.
- **Has the same chats on all of your computers.** They are sealed before they leave; the server keeps boxes it cannot
  open. It is a small program and [you run it yourself](apps/sync).

| | |
|:--:|:--:|
| ![A plan to look at](assets/screenshots/plan.webp) | ![An answer with its steps](assets/screenshots/chat.webp) |

![A shop is open beside the chat, in the dark. The agent has changed its page, looked at it and put a tea into the cart; the console is under it, and a button of the page is pointed at](assets/screenshots/screen.webp)

## Install

```sh
curl -fsSL https://github.com/flxxxxddd/argonaut/releases/latest/download/install.sh | sh
```

For Linux and macOS, without a password. It renews itself after that. [docs/install.md](docs/install.md) tells what it
needs, why a Mac may grumble about it, and how to take it away again.

From the sources, with Rust 1.100 or newer:

```sh
just build          # everything, into target/release
just install        # and into ~/.local, on Linux
just check          # formatting, clippy and tests
```

## Documentation

| | |
|:--|:--|
| [Install](docs/install.md) | systems, new versions, building it, taking it away |
| [Architecture](docs/architecture.md) | the parts, what may know what, where things are kept |
| [The protocol](docs/protocol.md) | what a window and the engine say to each other |
| [Security](docs/security.md) | what is asked for, what the fence holds, and what it does not |
| [The sync server](apps/sync/README.md) | run your own |
| [Contributing](CONTRIBUTING.md) | how to check a change, rules for code and commits |
| [Changelog](CHANGELOG.md) | what is new |

## Status

Young. The engine is in daily use in the author's desktop shell on Linux, the window is new. On macOS it runs on Apple
silicon and all tests pass there, on Intel it is built and has not been tried yet. Settings and the protocol may still
change, and the changelog will say so. The interface is in English.

## License

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your choice. Icons, fonts and libraries have licenses of their own, see
[THIRD-PARTY.md](THIRD-PARTY.md).
