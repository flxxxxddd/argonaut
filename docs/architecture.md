# Architecture

One Cargo workspace. An arrow means "depends on", and there are no others.

```mermaid
flowchart BT
    platform["<b>platform</b><br/>folders, fence, service,<br/>notices, tools of the desktop"]
    protocol["<b>protocol</b><br/>commands and events"]
    fetch["<b>fetch</b><br/>files from the net"]
    screens["<b>screens</b><br/>pages, phones, programs"]
    engine["<b>engine</b><br/>chats, models, tools,<br/>permissions, sealing"]
    client["<b>client</b><br/>a window without the window"]
    ui["<b>ui</b><br/>colours, movement, controls"]
    voice["<b>voice</b><br/>microphone, whisper,<br/>who reads aloud"]
    update["<b>update</b><br/>new versions"]
    argonaut["<b>argonaut</b><br/>the window"]
    speak["<b>speak</b><br/>makes the voice"]
    draw["<b>draw</b><br/>shapes for other windows"]
    sync["<b>sync</b><br/>keeps sealed boxes"]
    engine --> platform & fetch & screens
    screens --> platform
    client --> protocol & platform
    voice --> fetch & platform
    update --> fetch
    argonaut --> client & ui & voice & update
    speak --> voice
    draw --> ui
    argonaut -. "JSON lines" .-> engine & speak
    engine -. "https" .-> sync
```

The window never links to the engine. It starts it, or finds it running, and speaks [the protocol](protocol.md) with it.

## Folders

```text
crates/platform    what differs between Linux and macOS
crates/protocol    what the engine and a window say to each other, as types
crates/engine      the agent: a library, and the program argonaut-engine
crates/screens     a page, a phone or a program: pictures of it, hands in it, and what it says
crates/client      what the chats look like right now, without drawing any of it
crates/ui          what the window is drawn with, in GPUI
crates/voice       the microphone, the models of speech, and what is said to the program that reads aloud
crates/fetch       files from the net, continued and checked
crates/update      new versions, signed
apps/argonaut      the window
apps/speak         the program that reads aloud
apps/draw          formulas and diagrams as shapes, for windows that are not ours
apps/sync          the server that keeps the sealed chats
packaging          icon, menu entry, the bundle of a Mac, a PKGBUILD
scripts            tests, checks, and all that makes a release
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
| `compact`, `layers`, `retell`, `context`, `accounting` | how much fits, what is shortened, what it has cost |
| `chats`, `storage`, `snapshot` | what is kept, written whole or not at all |
| `memory`, `knowledge`, `recipes`, `profiles`, `schedule`, `verify` | facts, instructions and skills, questions that are kept, roles, plans in time, checks of a project |
| `screens`, `runtime::screens`, `runtime::turn::see` | what is open beside a chat, what a window does with it, and the tool of the agent for the same |
| `repo` | the Git repository of a project: what has changed, and the steps from there to a server |
| `import` | chats of Claude Code and Codex as chats of ours: `story` puts one together, `claude` and `codex` read their files |
| `mcp` | tools of others |
| `runtime::race`, `runtime::twin` | one question to several models, and the copies of a project they work in |
| `runtime::traces`, `runtime::film` | what a command has changed, and the steps of a chat with the way back to each |
| `link` | sealing chats and joining changes of two computers |
| `daemon`, `protocol` | the socket, the lines |

### A long chat

The messages of a chat never change. What the model gets is a **view** of them: the earlier part as a text, large outputs
cut, the rest as it was. A view names the messages it was made from and is void when one of them is another.

Three things make room, and none of them makes anybody wait:

- **Pieces.** From 40% on, when an answer is done, the quick model of the same server retells turns that are two or more
  behind: a title, a weight from 1 to 3, and the same in three lengths. They are kept in the chat and not used yet.
- **What the agent lets go of.** A large output ends with its id. With `context_drop` the agent says which ones it needs no
  more, and `history_search` gives any of them back. At 45% and 62% it hears once what takes the most room.
- **Steps of the answer that runs.** From 50% on the earlier ones are retold beside the work.

All of this is work for the quick model of the same server. Where there is none, nothing is told ahead.

At 70% all of it is used at once: pieces are put in the place of their turns, and as long as they take more than an eighth
of the room, the oldest and lightest gets shorter by one length. That is arithmetic, no model is asked. The wishes of the
user and every refusal are added word for word by the engine. What is not told in time is cut here, and at 80% retold
in one go, as the last resort.

A server with a cache reads the start of a request again only when it has changed. So a view changes seldom and then by
much. Where there is nothing to lose it is folded from 40% on: when a chat has rested for ten minutes, and on a server
that has read nothing from a cache for the last answer.
The last two questions carry marks of their own, or an answer of many steps would push them out of what the cache looks
back to.

### Several models at once

Each of them answers in a chat of its own, a branch of the one that was asked in. Who may change files gets a copy of the
project: a worktree of Git beside the state of Argonaut, with the files as they are on the disk, so also what is not
committed, and without what Git ignores. Without Git the files are copied. Nothing of it touches the branches or the index
of the project.

The one that is taken is joined with the project file by file, from three sides: as it was, as the model has left it and as
it is there now. Either all of it is written or nothing. The steps keep their undo, and the chat takes the place, the name
and the bills of the one it was asked in. The copies go with the last of the others, or with the next start.

### What commands change

An edit says what it does, a command does not. So the files of the project are looked at before one runs and after it, in an
index of Git that is our own and lies beside the chats: the project needs no repository, and if it has one its index and
branches are not touched. An index knows by size and time what it has to read, so a look at a project that was seen before
takes some milliseconds. One that takes more than five seconds is not waited for, and such a project is left alone from
then on. What came out becomes a copy for undo like that of an edit, with the step in `by`, up to 200 files of 2 MB. What
another chat has written meanwhile is not taken for the work of this command.

The film of a chat is made of these records when somebody asks for it, nothing more is kept for it. To go back, the steps
after that moment are taken out of each file one by one, and what somebody else has written there is joined like in Git.

### What is open beside a chat

`crates/screens` makes three things look the same: a picture, a list of what is on it in words (`look`), a hand, and a log.

- A **page** is in a browser without a window and with a profile of its own, and we speak the DevTools protocol with it.
  That is the Chromium, Chrome, Helium, Brave or Edge that is there, or Obscura, or one that runs already.
- A **phone** is a simulator of Apple, a real Android phone or an emulator. On a Mac the simulators of Xcode are used, with
  AXe for the taps; elsewhere x86sim; for Android `adb`.
- A **program** of the desktop runs in an X server without a screen (Xvfb, Linux only), and we are the X client that looks.

Both use the same one. The engine holds it, so a window gets pictures as large as it shows them and only after it has drawn
the last one, and sends back a hand in points. The model gets words first and a picture when something has changed. Before
the first edit of an answer and at its end a picture is taken; that is the slider under the answer. When files that can be
seen were changed and nobody has looked since, the answer does not end before the agent has.

A dev server runs behind the fence like any command and ends with its page.

## The window from inside

`client::Desk` has every open chat and what a window has to know of it. Lines of the engine go in, commands come out, and
it can be tested without a screen. Around it:

| Module | What is in it |
|:--|:--|
| `host` | the one who has everything: the desk, the line to the engine, what the window remembers |
| `page`, `column` | the parts of the window; a column is one chat, and there can be several |
| `floor` | how chats and terminals stand, and how they are moved; the sizes are in `client::grid` |
| `chats`, `start`, `head` | the list, the empty page, the title |
| `composer`, `pane` | the field to write in, and what opens above it: models, effort, context |
| `talk`, `dock` | the answers, the cards that ask |
| `terminal`, `glass` | a command that runs or a shell of the user, and how its letters are drawn |
| `side`, `settings` | the panel beside a chat, and the settings |
| `small` | the small window over everything, a column with another frame around it |
| `tiles`, `usage`, `repo`, `film` | pages over the whole window: all chats, what was used, what has changed, how it was made |
| `voice`, `renew` | speaking, new versions |
| `run`, `single`, `frame`, `menus` | the program around it: one per user, its edge, the menu of a Mac |

What a view shows it reads from the host for every frame, and what it changes goes through the host. Nothing is kept twice.

**The small window** has a talk of its own on the same desk, which is why it can become a chat of the large one with nothing
to send or to load. Under Wayland it is a layer over the whole screen, where a desktop has no layers a window without a
frame, on a Mac a panel that does not bring the large window with it. The key of a Mac is in `platform::anywhere`.

**Movement** is in `ui::motion`. A view says where something should be, `motion::go(key, to, ms, ease)`, and gets where it
is right now. As long as something is on its way the next frame is asked for, and no frame is drawn when all is at rest.
One setting makes it slower, faster or takes it away.

**Colours** come from `ui::look`: what the user chose, else what a desktop shell has written down, else our own. The shell
of the author keeps `rice/look.json` and `quickshell-shell.json` beside the state of Argonaut, any other can do the same.

**Answers** are read and drawn by `ui::prose`. Formulas are taken out before the markdown is read, laid out by `ratex`,
which is KaTeX in Rust, and painted as outlines into an empty space that the text keeps for them, so lines break and are
selected as usual.

**The film** is a function of its moment: `client::film` says which lines of a file are to be seen at a second, how much of
each is written and where the eye is, so it runs back as well as forth and the hand can stop it anywhere.

**Diagrams** are blocks of `mermaid`. `merman` lays them out with the widths of our letters, `usvg` turns its picture into
paths and words, and `ui::diagram::read` finds out which of them are a box, a line or a label and when each of them comes.
What is painted is ours, so a diagram has the colours of the window and answers to the pointer. A long one is laid out
beside the window, and each has a time in which it has to be done.

`argonaut-draw` tells another window what ours paints. It reads one JSON object in a line, with an `id`:

- `sum` is a formula, `wide` says that it has a line of its own, `open` that its end is not written yet. The answer has
  `wide`, `high` and `deep` in ems, and `pieces`: paths (`d`) and words with their place and ink.
- `diagram` is the text of a block, `look` has the colours of the window. The answer is in points and has `parts`, with the
  moments `when` each comes, and the boxes (`knots`) and lines (`ties`) that belong together, for a light under the pointer.
- `dark` says which of the two looks. What can not be drawn is answered with a `problem`.

It is not in the packages, because our window does not need it: `cargo build --release -p argonaut-draw`.

`cargo run -p argonaut --features shots --example pictures DIR` draws the window with prepared chats into pictures. It
needs no screen. `scripts/film.sh` makes the moving picture of the README in the same way.

## The voice

`argonaut-speak FOLDER` has the folder of the model and reads texts on its standard input, one JSON object in a line: `say`
with an `id`, `how`, `from`, `pause`, `ring` and `hush`. It says which text begins and ends and how loud it is. A program of
its own because the model takes 400 MB while it reads: they are free again when it ends, and a crash there is no crash of the
window. Without a folder it takes the voice that is here, `--here` says whether there is one, and `--get` loads it.

- `words` turns what a voice can not read into words: numbers with their case, versions, paths, names of code, units.
- `tongue` finds out the language of a text, also from those before it.
- `made` runs the model, Supertonic 3, with `rten`. Eight steps for each sentence, four where the computer is slow.
- `deck` has what was made and what comes next, so that it can be held, go back, and never stops with a crack.

The window cuts an answer into sentences (`voice::lines`) as it comes, and `ui::prose::aloud` knows where each stands, so the
light is under the right words. In a talk without hands whose turn it is follows from what goes on (`voice::call`), and is
kept nowhere. `voice::hark` hears only from how loud it is when somebody has ended.

## Where things are kept

| | Linux | macOS |
|:--|:--|:--|
| settings and keys | `~/.config/argonaut` | `~/Library/Application Support/argonaut` |
| chats, files, copies for undo | `~/.local/state/argonaut` | the same folder |
| what the files of a project were before a command | `~/.local/state/argonaut-traces` | beside that folder |
| what the window remembers | `window.json` there, and `look.json` with the settings | the same |
| the model of speech | `~/.local/share/whisper` | `whisper` in the same folder |
| the voice that reads aloud | `~/.local/share/supertonic-3` | `supertonic-3` in the same folder |
| the socket, what is trusted until the logout | `$XDG_RUNTIME_DIR/argonaut` | `run` in the same folder |

The `XDG_*` variables win on both. A `shell-ai` folder with settings from before is used as it is, as long as there is no
`argonaut` one with settings: a desktop shell with the same engine then has the same chats.

Everything is only for the user (`0700`, `0600`). Settings hold keys; `{env:NAME}` in the place of a key reads it from the
environment instead.

## Tests

Each file in `crates/engine/tests` starts the real program with a home of its own and plays the server of the model
against it, so whole conversations are tested without a network. `link.rs` lets two engines meet at the real sync server.
The window is tested below its drawing, in `crates/client/tests`.
