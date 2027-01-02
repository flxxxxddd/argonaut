# The protocol

What a window and the engine say to each other. [crates/protocol](../crates/protocol/src) has every command and event as a
type with its fields; this is how they go together.

## Lines

One JSON object in a line, UTF-8, both ways.

- A command has its name in `do`: `{"do":"rename","chat":"…","title":"…"}`.
- An event has its name as a key: `{"chats":[…]}`. A line can have two of them; `note`, a sentence for the user, comes
  after the other one.
- What one does not know is left alone, a field as well as an event. That is how old windows and new engines get along.

`argonaut-engine serve` speaks on its standard input and output. With `ARGONAUT_CONTEXT=1` it greets first. Pass that
always: only engines from before the first release did not know it.

## The first words

```text
engine   {"config":{…}}  {"engine":1,"release":"0.1.0","compact":"auto","detached":true}  {"chats":[…]}  {"draft":{…}}
window   {"do":"hello","deltas":true,"tools":true}
engine   {"hello":{…}}
```

`engine` is the version of the protocol, `release` that of the program. `detached` says that it runs as a service and
other windows may be there. `config` has no keys of servers in it, only whether there is one.

`tools` in `hello` says that the window can show steps of tools, questions and plans. `deltas` says that it can put an
answer together from pieces; without it every piece brings the whole answer again.

### Coming back

A service counts what it says: events have `seq`, and `hello` tells the `epoch`, a name for this run of the service. A
window that lost the line says both, `{"do":"hello","since":812,"epoch":"…",…}`. It gets what it missed, or
`"gap":true`: too much has happened, and it opens its chat anew.

To a service each command also has a `req`, a name of its own that is never used again. The engine answers `ack` with it
and does a command only once, so it can be sent again after the line broke.

## Who hears what

News of the store go to every window: `chats`, `live`, `delta`, `message`, `config`, `trusted`, `terminal`, `link` and the
like. An answer goes only to the window that has asked.

`watch` says which chats somebody is looking at. For those there is no notice from the desktop. When a notice is clicked,
the window that was looked at last gets `show`, the others do not.

## A question and its answer

```text
window   {"do":"send","chat":"","text":"why is it slow?","files":[],"with":[],"model":"alias:smart","followup":false}
engine   {"chats":[…]}  {"live":{…}}  {"delta":{…}}  {"delta":{…}}  …  {"message":{…}}
```

An empty `chat` makes a new one, and `project` is then the folder it works in. `live` is the answer as it stands, `delta` is what was added, and `message` is the whole
of it when it is over. What `with` names goes along: with `"clipboard"` the engine asks the desktop for it, unless the
window has read it and sends its text as `clip`. An answer is a list of `parts`: `text`, `thinking`, `tool`, `image`.

A `tool` part has a `state`:

| | |
|:--|:--|
| `ask` | it waits for `{"do":"allow","chat":…,"step":…,"allow":true}` |
| `question` | it waits for `answer` or, for a plan, `plan`. Both name the `revision` they are about |
| `running` | the model still writes it, or it is done right now. `terminal` lets a window see it and type |
| `done` | it is over, well or not. Its full output comes with `tool-detail` |
| `refused`, `stopped` | nobody wanted it, or it was cut off |

A part that asks says more about it: with `plain` a trusted chat does such a step without a question, so only there a window
offers to trust it. `reach` is why reading is asked for: `outside` of the project, or a file that may hold `keys`.
`elsewhere` is a folder that the step works in and the chat does not: `allow` with `"follow":true` is a yes, and makes it the
project. The tool `work_in` asks for just that. A step after which the chat works elsewhere has the folder in `moved`, and
`{"project":{"chat":…,"root":…,"moved":true}}` goes to every window.

`send` while an answer is on its way waits for its turn. With `followup` it goes to the model at the next step.

### By hand

The user can run something without the model. An engine that knows it says `"shells":true` in its `hello`.

`{"do":"shell","chat":…,"command":…}` runs a command in the folder of the chat, and an empty `chat` makes a new one. It is
a message of the user with a `tool` part of its own, and the model is told what came of it with the next question. While
an answer is on its way it is not taken.

`{"do":"shell-open","id":…,"at":…,"cols":…,"rows":…}` opens a shell of the user beside the chats; the window gives it a
hexadecimal `id`. One that is there already is only shown, so a window that comes back says the same again. Its screens
come as `terminal` with an empty `chat` and the `id` as `step`, and it takes `terminal-input` and `terminal-size` in the
same way. `ended` says that it is gone. `shell-close` ends it with all that runs in it. A question takes its last screens
along with `"with":["shell:ID"]`. `over` in a screen is the last command that has ended, when the shell tells so with the
marks of OSC 133: `bad` when it has failed. `"with":["failed:ID"]` takes only that one along, with what it has printed.

`"with":["spoken"]` says that the user has spoken and hears the answer: the model then writes what can be listened to.

### Words in a chat

A window has all that was said, but not what the steps have printed. `{"do":"seek","chat":…,"q":"words"}` is answered with
`{"sought":{"chat":…,"q":…,"steps":[{"step":ID,"n":3}]}}`: the steps whose output or change has these words, and how
often. Small and large letters are the same, and so are all kinds of space.

### Questions that are kept

`{"do":"recipes","chat":…,"project":…}` is answered with `{"recipes":{"project":…,"rows":[…]}}`. Each has a `name`, its
`text` with blanks like `{file}`, `about` when somebody has said what it is for, `fresh` when it wants a new chat, and
`from`: `yours`, `claude` or `project`. Of two with one name the first of these counts. `"act":"save"` with `name`, `text`,
`fresh` and `was`, the name from before, keeps one of yours and `"act":"drop"` deletes it. All windows hear the answer,
with `saved` or `problem`. The window fills the blanks: to the engine it is a question like any other.

They are files: `commands/NAME.md` beside the settings, `.argonaut/commands` and `.claude/commands` in a project, and
`~/.claude/commands`. Between two lines of `---` over the text can be `description:` and `chat: new`. What Claude Code
writes as `$ARGUMENTS` or `$1` is a blank here.

### The repository of a project

`{"do":"git","chat":…,"project":…,"against":"work"}` is answered with `git`, for this window only: `branch`, `upstream`,
`ahead`, `behind`, `base`, the last commits in `log`, `branches`, and `files` with `path`, `state`, `added`, `removed` and a
`seal`. `against` says what the files are compared with: `work` is what is not committed, `branch` what is new in the
branch, and `chat` what the agent has written in this chat, which works without Git. `none` is true where there is no
repository. Paths begin at its `root`, and `prefix` is where in it the project lies.

| `act` | With | What it does |
| --- | --- | --- |
| `diff` | `path`, `from`, `whole` | is answered with `gitDiff`, with all lines of the file when it is `whole` |
| `commit` | `files` as they came, `message` | these files and nothing else. One whose `seal` is another one by now stops it |
| `push` `pull` `fetch` | | never with force, and a `pull` only where nothing has to be merged |
| `switch` | `name`, `new` | to a branch, or to one that begins here |
| `word` | `files` or `request` | the quick model finds a message, or a title and a text for a request to merge |
| `request` | `title`, `body` | the `url` of the page where the request is made. Nothing is sent there |

Each but the first says what became of it with `gitSaid`: `act`, `ok`, and `text` or `url`. After a step that can change
something a new `git` follows.

### The steps of a chat

`{"do":"film","chat":…}` is answered with `{"film":{"chat":…,"shots":[…],"asks":[…]}}`, for this window only: everything
that was done, the oldest first, and the questions between. A shot has an `id`, `at`, the words of the agent before it in
`say`, the `why`, and `files` with `path`, `state` (`new`, `changed` or `gone`), `added` and `removed`. Its `kind` is `edit`,
`command` with its `command`, `code`, `output` and `took`, `back` when the project was put back to the shot `to`, `undo` when
it was only some of it, `race` or `helper` for what was taken from others, and `other`.

`"frames":[ID,…]` asks with the ids of such files for all of their lines around the step, as a `diff` in `frames`.

`"back":ID` puts the project back to how it was after that shot, with `""` to how it was before all of them. With `preview`
it is only told: `back` has a line for each of the `files`, and `how` says what becomes of it. It is `back` to what it was,
`goes`, is `joined` with what somebody else has written there, or goes back `over` that. With `conflict`, `outside` and
`lost` it stays, and then nothing is done unless `leave` is there. It is written as a whole or not at all, and is a shot
itself afterwards, so the way forward again is the same one.

A step that has run a command says in `changed` what that has done: some `files`, their `count`, and how many of them have
no copy in `more`. In the list of `changes` each of them has the step in `by`.

### Chats of other agents

`{"do":"bring"}` is answered with `{"bring":{"rows":[…]}}`, for this window only: the chats of Claude Code and Codex on
this computer, the newest first. Each has an `id` like `claude:SESSION`, `from` (`claude` or `codex`), `title`, `project`,
`branch`, `at` and the `size` of its file. `here` names the chat of ours when it was taken already, and it has `grown`
when there is more in the file since.

`{"do":"bring","act":"take","ids":[ID,…]}` makes chats of ours of them, one after the other. For each comes
`{"brought":{"id":…,"chat":…,"left":2}}`, or a `problem` in the place of `chat`; `left` is how many are still to come. One
that was taken and has not grown is only named again. One that has grown takes the place of its copy, or comes beside it
when something was said in the copy.

### Several models at once

`{"do":"race","act":"start","models":[MODEL,…]}` is a `send` to two to four models: it takes the same fields. When the
copies of the project are there `{"race":{"id":…,"of":CHAT,"chats":[ID,…]}}` comes, one chat for each model in their
order; `of` is the chat it was asked in, empty for a new one. When nothing comes of it, `back` brings the question. The
rows and dialogs of these chats have a `race`, in a dialog with its place `at` of `n`, the `mode` the chat has afterwards
and `copy`, when it works in one. Nothing else can be asked there, and they stay on this computer.

| `act` | |
|:--|:--|
| `take` | `chat` goes on, in the place of the one that was asked in, and its changes come into the project. `files: false` leaves them |
| `drop` | this one goes |
| `end` | all of them go |

`race` says what has become of it: the chat that goes on is `took`, the one it has become `was`, those that are `gone`, the
`files` that were written and the ones that were `left`. When none is left `took` is the chat as it was, and `text` the
question. With `conflicts` nothing was taken: these files have changed in the project too, in the same places. Who was
not chosen stands in the `beat` of the question.

### Files by their names

`@src/main.rs` in a question is a file of the project, `@src/main.rs:10-40` some of its lines, `@"my notes.md"` one with
a space. `{"do":"paths","chat":…,"q":"mai"}` is answered with `{"paths":{"chat":…,"q":…,"found":[{"path":…}]}}`, the best
first: a folder ends with `/`, `near` is one the chat has worked with, and what is `outside` of the project is found where
`q` begins with `/`, `~` or `..`. An older answer may be left out when another question follows.

What is named goes along when the question is sent, up to 60 000 letters of each. A file outside of the project only does
when the window says with `named` that it was picked by hand, and a file that holds keys never does.

### What is open beside a chat

```text
window   {"do":"screens","chat":"…"}
engine   {"screens":{"chat":"…","open":[…],"can":{"browsers":[…],"x86sim":true,"ways":[…],…}}}
window   {"do":"screen","act":"open","chat":"…","serve":true}
engine   {"screen":{"id":"s1","kind":"page","title":"Shop","place":"http://localhost:5173/",…}}
window   {"do":"screen","act":"watch","id":"s1","wide":900,"high":600}
engine   {"frame":{"id":"s1","n":1,"kind":"image/jpeg","data":"…"}}
window   {"do":"screen","act":"seen","id":"s1"}
engine   {"frame":{…}}
```

`hello` has `"screens":true` when an engine can do this. `open` takes one of `address`, `serve`, `command`, `device` and
`program`. A chat that does not exist yet is called by a name the window makes up, `draft`; the same name in `send` makes
what was opened belong to the new chat.

A picture comes only after `seen` has said that the last one was drawn, so a slow window gets fewer and never old ones. All
places are points of the screen, whatever size the picture has. `touch` is `down`, `move`, `up` or `wheel`; `key`, `text`,
`go`, `back`, `reload`, `size`, `dark` and `button` do what they say.

`under` tells what lies at a place (`screen-under`), `pick` takes it: `picked` has its name, its words for the model and a
picture, and goes along in `pointed` and `files` of the next `send`. `screen-log` is the console, the network and the
server. `record`, `stop` and `replay` keep the steps (`screen-film`), `matrix` makes a picture for each size
(`screen-cells`). With `get` the command `screens` loads `obscura`, `axe` or `x86sim`, and `screen-get` says how far it is.

The agent uses the same with its tool `screen`: a `tool` part then has the `screen`, what was done as `act`, and `shots`. In
a state `ask` with a `host` somebody else's site is asked for. A `message` with `seen` has a picture from before its first
edit and one from its end.

### Many at once

`{"do":"tiles","chats":[ID,…]}` is answered with `tiles`, a few words about each: `does` is `thinks`, `writes`, `runs`,
`asks`, `question` or `plan`, and empty when nothing goes on. `step`, `why` and `what` are about the step, and `last` is
the end of what was said. A step that `asks` can be allowed with `allow` from there as well; `brief` says that nobody has
to read more for that: all of the command is in `what`, and it does not run as root or reach beyond the project.

### What could be asked

`{"do":"ideas"}` is answered with at most six suggestions for an empty chat, the most urgent first, by an engine that said
`"ideas":true` in its `hello`. It looks at this computer and the chats for them and asks no model. What a window sends
when one is clicked is in it: `text`, `with` and `project`, or `chat`, one to open. `{"do":"ideas","used":"ID"}` tells that
it was of use, and it comes sooner from then on.

### What was used

`{"do":"spending","days":30}` is answered with `spending`: the sums of the last so many days, of all time without `days`.
`days` in the answer are all days there are, the oldest first, and `hours` are answers by weekday, from Monday, and hour.
The engine keeps one line for each answer, with numbers and no words, and it stays when the chat is deleted. An answer whose
server does not say a price is counted by the public one of its model (`guessed`), or not at all (`unpriced`).

`month` sets a limit for a month, `null` takes it away. When it is reached, `stop` decides: nothing new begins, and a
question comes back as `back`, or it is only told. An answer that runs already is never cut off.

### How full it is

`inspection` says what the next request would take along. Its `view` is the earlier part as the model sees it, if it is
shortened. `layers` in there are the pieces it is made of, the oldest first: a `title`, a `weight` from 1 to 3, and a
`level` that says how much is left of each, 0 for all of it, 1 for a brief, 2 for a line and 3 for nothing. `ready` counts
pieces that are told and not used yet.

## Everything else

| | Commands |
|:--|:--|
| chats | `open` `rename` `pin` `mute` `delete` `wipe` `find` `seek` `paths` `recipes` `git` `bring` `race` `tiles` `fork` `project` `trust` `mode` |
| while it works | `stop` `pause` `resume` `limits` `terminal` `terminal-input` `terminal-size` |
| by hand | `shell` `shell-open` `shell-close` |
| what was changed | `changes` `film` `undo` `copies` `export` `handoff` |
| how much fits | `inspect` `compact` `compact-apply` `compact-undo` `compact-mode` `context-limit` |
| what it knows | `instructions` `skills` `memory` `profiles` |
| what is open beside a chat | `screens` `screen` |
| what runs beside | `verify` `hooks` `schedules` `mcp` `workers` `helper` |
| settings | `provider` `check` `fetch` `alias` `star` `model` `effort` `web` `fence` `access` `link` `doctor` |
| a few words without a chat | `quick` |
| what could be asked now | `ideas` |
| what was used | `spending` |

`access` has two fields, and both are in the `agent` of `config`. With `"skip":true` nothing is asked in any chat. `follow` says
how the project goes along with the work: `ask`, `auto` or `off`.

A command that shows something and one that changes it are often the same: without the field that changes something it only
answers what is there.

## Rules

- The engine never trusts a window: what is asked of the user is decided there, and a window only passes on the answer.
- Keys go from a window to the engine and never back.
- A new event or field is no new version. The number goes up when something that was there means something else.
