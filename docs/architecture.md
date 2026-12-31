# Architecture

One Cargo workspace. An arrow means "depends on", and there are no others.

```mermaid
flowchart BT
    platform["<b>platform</b><br/>folders, fence, limits,<br/>notices, tools of the desktop"]
    engine["<b>engine</b><br/>chats, models, tools,<br/>permissions, sealing"]
    sync["<b>sync</b><br/>keeps sealed boxes"]
    window["<b>argonaut</b><br/>the window, not there yet"]
    engine --> platform
    window -. "JSON lines" .-> engine
    engine -. "https" .-> sync
```

## Folders

```text
crates/platform    what differs between Linux and macOS
crates/engine      the agent: a library, and the program argonaut-engine
apps/sync          the server that keeps the sealed chats
scripts            tests side by side, the check of commit messages
docs               you are here
```

## The engine and its windows

The engine has no window. It reads commands and writes events, one JSON object in a line.

- `argonaut-engine serve` speaks on its standard input and output, and ends with the window that has started it.
- `argonaut-engine daemon` listens on a socket that only programs of the same user can open. Several windows can be there
  at once; an answer goes on when all of them are gone.
- `serve` looks for a running `daemon` first and then only passes lines on. So a window never has to know which of the two
  it talks to, and a profile never has two writers.

A window that comes back says what it has seen last. It gets what it missed, or is told to open the chat anew.

## The engine from inside

| Module | What is in it |
|:--|:--|
| `runtime` | the loop: commands come in, runs go on, events go out |
| `stream`, `providers`, `generation` | the two protocols of models, retries, pictures |
| `typed`, `tools`, `edits`, `terminal`, `web` | what the agent can do |
| `policy`, `fence`, `hooks` | what it may do, and who is asked |
| `compact`, `retell`, `context`, `accounting` | how much fits, what is shortened, what it has cost |
| `chats`, `storage`, `snapshot` | what is kept, written whole or not at all |
| `memory`, `knowledge`, `profiles`, `schedule`, `verify` | facts, instructions and skills, roles, plans in time, checks of a project |
| `mcp` | tools of others |
| `link` | sealing chats and joining changes of two computers |
| `daemon`, `protocol` | the socket, the lines |

## Where things are kept

| | Linux | macOS |
|:--|:--|:--|
| settings and keys | `~/.config/argonaut` | `~/Library/Application Support/argonaut` |
| chats, files, copies for undo | `~/.local/state/argonaut` | the same folder |
| the socket, what is trusted until the logout | `$XDG_RUNTIME_DIR/argonaut` | `run` in the same folder |

The `XDG_*` variables win on both. A `shell-ai` folder with settings from before is used as it is, as long as there is no
`argonaut` one: a desktop shell with the same engine then has the same chats.

Everything is only for the user (`0700`, `0600`). Settings hold keys; `{env:NAME}` in the place of a key reads it from the
environment instead.

## Tests

Each file in `crates/engine/tests` starts the real program with a home of its own and plays the server of the model
against it, so whole conversations are tested without a network. `link.rs` lets two engines meet at the real sync server.
