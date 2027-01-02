# Changelog

The format is that of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), the versions follow
[Semantic Versioning](https://semver.org).

## [Unreleased]

## [0.4.0] - 2027-01-02

### Added

- A page beside the chat, in the same window: the button with the two screens, or `/screen`. The agent opens what you work
  on, sees it, clicks, types and reads its console, and you can use the same page with your own hands. It is the browser
  that you have (Chrome, Chromium, Brave, Edge, Helium), hidden and with a profile of its own. In the settings you can
  take Obscura instead, which comes with one click, or any browser at an address.
- After it has changed something it looks at its own work and puts right what is wrong. Before and after stand under the
  answer, with a slider between them.
- The server of a project is found and started with its page, behind the fence, and ends with it.
- An iPhone or an iPad beside the chat: the simulator of Xcode on a Mac, x86sim on Linux, which one click installs, and
  Android phones and emulators through adb. The agent taps, types and swipes there, reads what is on the screen and starts
  your app. `docs/install.md` says what the terms of Apple are about that.
- Point at a thing on a page or a phone, and it goes into your question with its picture, its markup and its styles.
- Console, network and the server under the page, with a button that has the agent fix what is red there.
- As large as a phone, a tablet, a computer or its place, light or dark, or all of them at once.
- Record what you do on a screen: a video, its steps in words, and the same steps again with one click. "It goes wrong here"
  gives all of it to the agent.
- Lay the picture of a design over a page or an app. It says how much is different, and the agent works until it fits.
- Any program of the desktop on a hidden screen, on Linux: the agent starts yours there and tries it, and it is never in
  your way.
- What is open can be moved into a window of its own, and back.
- The agent looks at pages of your own computer and of the project by itself. Any other site is asked for once in a chat.
- A button for everything that had only a key or a slash command. Three dots over a chat open all that can be done with it,
  with the keys beside. Under the list of chats are what was used, chats of other agents, the palette and the keys, and
  the headphones beside the microphone begin a talk without hands.
- "Dangerously skip permissions", under "experimental" in the settings: no chat asks for anything, also not for what goes
  outside the fence. It wants a second click, and a red button over every chat ends it. A command as root still needs your
  password.
- The project goes along with the work. When the agent begins on the desktop and goes on in a folder of its own, the card
  of that step offers to work there from then on, or the agent asks. In the settings it can do so by itself, or never.
- `argonaut-draw`, a program for other windows over the engine: it tells formulas and diagrams as shapes, so that they can
  paint what ours does. It is not in the packages.
- `argonaut-speak` finds the voice by itself, and loads it with `--get`.

### Fixed

- Text from another program can be pasted again: it was put into the field and taken out of it in the same moment. The
  window now reads the clipboard by itself, with pictures and files, and no longer needs `wl-paste` for it.
- What is marked in an answer is copied with ctrl or ⌘ and C. On Linux the middle button puts in what was marked last, and
  shift and insert pastes.
- On a Mac the small window over everything stood in a large empty frame.
- A picture of the screen also works on GNOME and KDE, and the engine finds the clipboard where there is no Wayland.
- On Linux the window moves evenly: on a fast screen it no longer waits too long for the next picture, it is not slowed
  down while another window has the keyboard, and a step of the mouse wheel rolls instead of jumping.
- The suggestions of a new chat fly in once, and not again whenever one of them changes.
- A touchpad scrolled the lines of a terminal far too fast.
- The list of chats stands evenly: its buttons end where the search ends, the line beside it is as far away as the edge of
  the window, and on a Mac "new chat" fits into its button.
- The end of a short line in a diagram goes to the nearest box and no longer to its own label.

## [0.3.0] - 2027-01-02

### Added

- Every shortcut can be changed: settings, shortcuts. A press on one takes the next keys, and says whose they were. There
  are many new ones: one more chat beside (ctrl or ⌘ and T), the last closed one back (shift and T), to a chat by its
  number (1 to 9), a model (shift and M), into the field to write in (L), a yes or a no to what is asked for (enter and
  backspace), stop (the dot), a terminal (J) and more. The help and the menu of a Mac always show the keys that count.
- A palette for everything: ctrl or ⌘ and P, then a few letters of what you want to do, a chat, a model, a folder or a
  setting. It shows the shortcut of each, and what is none of these can be asked at once.
- All chats at once: ctrl or ⌘ and O, or `/overview`. Each one is a tile that says what it does right now; who waits for
  you comes first, and a command can be allowed or refused right there. In the list a dot marks a chat that was done while
  you looked elsewhere.
- Search inside a chat: ctrl or ⌘ and F, or `/find`. Every place is lit, enter goes to the next one and shift and enter
  back, and what the commands have printed is looked through as well, also where it was not opened yet.
- What was used, on a page of its own: ctrl or ⌘ and U, or `/spent`. A square for each day of the year, bars by day or
  week for each model, the hours you work at, the folders and chats it went to, and a shelf of books that says how much has
  been written: 3 × War and Peace, perhaps. Point at anything for its numbers.
- A limit for a month, on the same page. It is told at 80% and when it is reached, and if you want, nothing new begins after
  it. A server that does not say its prices is counted by the public ones.
- `@` names a file in a question: a few letters find it, `comp` or the first ones of each part, and tab goes into a folder.
  Its text goes along at once, `@src/main.rs:10-40` takes some lines only, and pictures and documents go as they are. With
  `~/` or `/` it is any file you pick. Files with keys never go along by their name.
- Commands of your own: a question you ask often gets a name, and `/review` asks it. `{file}` or `{what to look for}` in it
  is a blank: the list of files opens for the first, tab goes to the next, and `/review src/main.rs` fills it at once.
  They are written in the settings or kept with one click from a question, are in the palette, and can have a shortcut.
  Those of Claude Code are found too, and those of a project, which you see before they are sent.
- What has changed in the project, on one page: ctrl or ⌘ and G, `/git`, or the branch over the chat. Lines with their
  numbers and the words that are others, all of it against the last commit, against the main branch, or only what the agent
  has written in this chat, which needs no Git. A press on a line begins a note, a drag takes more of them, and all notes go
  to the agent as one review.
- From there to the server, one step at a time and each by your click: choose the files, have the quick model write the
  message in the way of your earlier commits, commit, push, pull, change the branch or begin one, and open a merge or pull
  request in the browser with its words filled in. Nothing is ever pushed with force, a file that has changed since you
  looked is not committed, files with keys are left out until you choose them, and a hook that says no can be handed to
  the agent.
- Formulas in answers are drawn as formulas: LaTeX between `$`, `$$`, `\(` or `\[`, chemistry too, in the text, in tables
  and on lines of their own, and already while they are being written. They are selected, copied and found as they were
  written. Nothing is loaded for it, and `$5` stays five dollars.
- Diagrams in answers are drawn: a `mermaid` block becomes a picture in the colours of the window, and grows box by box
  along its lines when it was just written. Point at a box to see what it is tied to; a press opens it over all of the
  window, where it is dragged and zoomed. Its source is one button away, and when it has a mistake you read which one.
- Chats of Claude Code and Codex go on here: `/import`, or settings, chats. They are found by themselves, with their
  folders and titles; press one and it is open, or choose many and they come together. Steps, diffs and pictures come
  along, and what the other agent had already retold of a long chat is taken over, so the model knows what it knew there.
  Their files are only read. One that has grown over there since is taken again, and what you wrote here stays.
- One question to several models: ctrl or ⌘, shift and A, or `/several`, and tick two to four of them. Their answers grow
  beside each other, and below each stands how long it took, what it cost and what it has changed; the quickest and the
  cheapest are marked. Take the best one and the chat goes on with it, the others go. Who is to change files does so in a
  copy of the project of its own, with what you have not committed in it, and only the changes of the one you take come
  into the project, where they can be undone like any other. What you have changed there meanwhile stays.
- A small window over everything: ask from wherever you are, and read the answer under the question. On a Mac it is ⌥ and
  space in every program, on Linux you give `argonaut --quick` to a key of your desktop. What is in the clipboard or on
  the screen goes along with one press, esc puts it away while the answer goes on, and ctrl or ⌘ and O makes a chat in
  the large window of it.
- What commands change is kept too, not only the edits of the agent. A step that ran `cargo fmt` or `sed` says how many
  files it has changed and which, they stand in the list of changes, and can be taken back like any other. Git has to be
  installed for it, the project does not have to be a repository.
- The work of a chat as a film: ctrl or ⌘, shift and H, `/film`, or the button under an answer that has changed files. The
  files change before your eyes, line by line, in the order it was done, with the commands between them and what the agent
  said to each step. Draw along the strip to any moment, go step by step with the arrows, or to where a question begins.
- And back to any of these moments: one press, and you see what becomes of each file before it is done. What you have
  written there yourself stays where it can. Going back is a step as well, so you can go forward again, and the agent hears
  with your next question that the files are others now.
- "Fix it", when a command of yours has failed: under one that began with `!`, and in a terminal of your own. The agent
  gets the command with what it printed, and looks for the reason. fish, zsh and a bash from 4.4 on tell how a command
  has ended, none of your files are changed for it, and one that you stopped yourself counts as no failure.
- Answers are read aloud: the loudspeaker under an answer, alt and R, or `/read`. A light goes along with the voice, the
  chat follows it, and a pill holds it, goes a sentence back or ahead and makes it faster. Numbers, versions, paths and
  names of code are said the way one says them, in Russian and English; 31 languages are spoken by ten voices. The voice is
  made on your computer: 401 MB are loaded when you ask for them in the settings, window. Every answer can be read, too.
- A talk without hands: alt, shift and V, `/talk`, or the headphones beside the microphone. It listens, hears by itself when
  you have ended, sends it, reads the answer while it is written, and listens again. Space sends at once or lets you speak in
  between, a question of the agent is read with its choices and answered by "the second one", and "that's all" ends it. A
  command, an edit or a plan never goes by voice: that yes is given by hand.
- A new chat can begin in a folder: the button under the greeting, or the palette. It used to take a first question.
- An empty chat suggests what makes sense now: a service that has failed, a full disk, changes in the project you worked in
  last, an error or a picture in the clipboard, a chat that waits for you, what you ask often. All of that is looked up on
  your computer, and no model hears of it before you click.

### Fixed

- How hard a model thinks can be chosen when its server lists the model and says no more. The levels of 1400 models go
  along, for the others the three usual ones can be tried. A server that refuses a level and names its own is believed,
  and so is OpenRouter's list.
- A list of models older than a day no longer takes the levels away.
- A chat that goes on without questions is no longer marked as one that waits for you for a blink, while others work too.
- "Trust this chat" goes on with the step it is under. Under a file outside the project it did nothing but remember it. A
  chat without a project can now be trusted with files as well, and files with keys are always asked for.
- A project whose folder is called `argonaut` is not taken for a folder with keys.

## [0.2.0] - 2027-01-01

### Added

- Open chats can be put anywhere: dragged by their name, also from the list, beside one another or one under the other. What
  lies between them is pulled, and a double click on a name gives one chat the whole window. All of it has keys.
- Free mode: edits and commands go without a question, and nothing can leave the project. Root is still asked for.
- A line that begins with `!` is a command: it runs at once in a terminal in the chat, without the model, and the agent
  knows what came out when you ask it something.
- Terminals of your own beside and under the chats, in the folder of the project. The engine keeps them when the window is
  closed, and a button gives what is in one to the agent. They are opened by `/terminal`, a button, or ctrl and `` ` ``.
- A long chat is retold ahead of time, in pieces, by the quick model and while nobody waits. When room gets short they are
  there already: old and light ones shrink to a line, decisions stay. The context pane shows how much is left of each.
- The agent lets go of large outputs it needs no more, and gets any of them back by its id.

### Changed

- In a terminal text is picked with the mouse, every letter has its own cell, and a program that can take a pasted text gets
  it without a question. F-keys, ctrl and alt with the arrows, and the wheel in a program that fills the screen do what they
  do elsewhere.
- The steps of a long answer are retold while it goes on, so it no longer stops for that in the middle.
- With the paid cache on, an answer of many steps no longer makes the server read the whole chat anew for the next question.
- A chat that has rested for ten minutes, or is on a server without a cache, is folded sooner, which costs less.

### Fixed

- A retelling no longer calls something unread or unchecked because the quick model got a shortened copy of it.
- After a click on an answer one just writes on: the letters go to the chat that was clicked and are not lost. All of the
  composer is its field, also between the buttons.
- The chat that was in front is in front again after a restart.
- In a narrow chat the model is shown by its sign alone, not by three dots.

## [0.1.1] - 2027-01-01

### Changed

- A chat gets its name when it is clear what it is about: a greeting says nothing, the next question may. The name is in
  the language of the question, and a branch has one of its own.
- "Or go on with" shows whole names, and only the newest of a chat and its branches.
- The window is calmer with several busy chats: what turns and glows without an end is drawn sixty times a second at
  most, in even steps, and costs about a quarter less. It looks the same.
- A run of hundreds of steps takes a fifth less of the engine: a chat is no longer copied to be saved and shown.

### Fixed

- An open step no longer shows half of a second button between the command and what it has printed, and the two scroll
  each by itself.
- A held key does a thing once: Tab, Escape, Enter and the keys that open or close something no longer flicker. Letters
  and arrows repeat as before.
- A chat that is still being read no longer shows the greeting for a moment.
- The glow around the composer has no dark teeth at its corners.

## [0.1.0] - 2027-01-01

The engine was a part of the author's desktop shell before; here it is on its own.

### Added

- The window: chats with their steps, plans and questions, several chats side by side, a panel with the diffs, the
  timeline and what the agent knows, and settings that can be searched.
- Speaking instead of typing, heard by whisper on the computer itself.
- New versions come by themselves, signed. The engine can go on as a service of the login.
- Builds for Linux and macOS, x86_64 and aarch64, and a script that installs them.
- The engine: chats with servers of the Anthropic and the OpenAI protocol, tools, plans, questions, helpers, skills,
  memory, MCP, schedules, a fence around commands, web search, and the same chats on several computers.
- The sync server that keeps the sealed chats.
- A layer for what differs between systems, the same on Linux and macOS for all above it.

### Changed

For those who used it as a part of the shell:

- Folders are called `argonaut`. Who has `shell-ai` keeps it, and the shell and Argonaut then have the same chats.
- Skills of a project are in `.argonaut/skills`; `.shell-ai/skills` is read as well.

[Unreleased]: https://github.com/flxxxxddd/argonaut/compare/v0.4.0...main
[0.4.0]: https://github.com/flxxxxddd/argonaut/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/flxxxxddd/argonaut/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/flxxxxddd/argonaut/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/flxxxxddd/argonaut/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/flxxxxddd/argonaut/releases/tag/v0.1.0
