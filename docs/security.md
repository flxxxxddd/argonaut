# Security

Argonaut lets a model act on your computer. This is what stands between the two.

## What is asked for

- Reading inside the project is free. Reading elsewhere, or a file that usually holds keys, is asked for.
- A file you name with an `@` goes along with the question. Outside the project that is only so for one you picked from the
  list, never for a name in a text that was pasted, and a file with keys never goes along.
- A command that comes with a project, from `.argonaut/commands` or `.claude/commands`, is never sent by itself: its text
  stands in the field first, and you send it. One of yours with the same name always comes before it.
- Every edit is shown as a diff first.
- Every command is shown first. You can trust a chat; then its commands and its edits in the project run without a
  question until you log out. **In a chat without a project, or with the fence switched off, a trusted command can reach
  everything you can.**
- Never covered by that trust: commands of a project that have to go outside the fence, commands as root, changes on a platform, plans, and pages of
  the web whose address was neither yours nor found by a search.
- The settings of Argonaut itself, with your keys, are closed for its file tools.

## Free mode

In free mode nobody is asked. It is one chat's, needs a project with a working fence, and ends with another mode or when
you log out. Edits in the project, commands behind the fence, pages of the web and helpers go at once. What would leave the
project is refused, and the model is told to go on without it.

Still asked for: commands as root, changes on a platform, calls of MCP servers, and saved facts if you have set that. With
the network closed for commands, pages nobody has named are asked for too.

What this leaves open is what the fence leaves open: a command can spoil the project itself, so have it in Git, and while the
network is open it can send out what it can read.

## Dangerously skip permissions

A switch under "experimental" in the settings, and it is off. While it is on, no chat asks for anything: commands, edits,
reading anywhere, commands outside the fence, platforms and MCP servers go at once, and what already waits for a yes has it.
A red button over every chat says so and ends it.

Two things are left. A command as root needs your password, in a window of the system. And what is a question to you stays
one: a plan, or something the agent wants to know. The modes that only look around still only look around.

Nothing stands between a mistake of the model, or a text that tricks it, and your files then. It is meant for a computer
or a user account where that does no harm.

## The project goes along

When a step works in another folder than that of the chat, its card offers to make that folder the project, and the agent
can ask for it. With "by itself" in the settings it does so without a question. The fence then stands around the new
folder, and no longer around the old one. Your home folder, `/` and the like never become a project that way, and neither do
the copies several models work in.

## What is open beside a chat

Pages open in a browser without a window and with a clean profile of its own: your logins, your cookies and your extensions
are not in it. What the agent may do there depends on whose it is.

- **Yours**: pages from this computer and files of the project, a simulator, an emulator, a program on the hidden screen.
  It looks at them and uses them by itself.
- **Of others**: a site, a file outside the project, a real phone. The first time in each chat you are asked, also in a
  trusted one. In free mode it is refused. Only "dangerously skip permissions" goes without a question.
- A dev server and a program are commands like any other: they run behind the fence, and are asked for where commands are.
- With the network closed for commands, a script in a page is asked for as well, since a page can send things out.

What stands on a page is text that is not yours, see below. A page that is open can also load from other sites, as it does in
any browser; what is asked for is where the agent goes and what it uses.

A browser of yours that runs already and is given by its address in the settings has your logins in it, and then the agent has
them too. What is done while you record is kept as steps with the texts that were typed, so type no password then.

Nothing is loaded before you press "get it". Obscura and AXe are then checked against a known sum. The installer of x86sim is
the one of its makers and runs as you.

## Several models at once

When several models answer the same and may change files, each works in a copy of the project and is not asked there: the
fence is around the copy, and the project itself can not be written. Where there is no working fence, only edits of the copy go
by themselves, and commands are asked for. Only the changes of the answer you take come into the project, never over a line you have changed since.

## What commands have changed

So that it can be taken back, the files of a project are looked at before and after a command of the agent, and copies of
what has changed are kept beside the chats, only for you, like those of edits. Files that hold keys, files that Git ignores
and large ones are left out. What was not used for two weeks goes. Nothing of it leaves this computer.

To put a project back to an earlier moment is your click alone, no model can do it. You see first what becomes of each
file, and a file outside the project stays as it is.

## What you run yourself

A line that begins with `!`, and a terminal beside a chat, are yours: no model has a say in them, there is no fence around
them, and no mode forbids them. They run as you, like in any other terminal.

The model reads what a `!` command has printed with your next question, and what is in a terminal only when you give it
along. Keys in it are taken out first, as far as they can be told from other text.

## Git in the window

The page with the changes does what you click and nothing else: no model can commit or push there. To look at the changes
starts no hook, no file monitor and no diff program that the repository names; only a filter in its own settings, such as
that of Git LFS, runs, since Git needs it to compare. A commit, a push and a pull run as in your terminal, with the hooks of
the repository and your logins. Nothing is pushed with force.

When the quick model writes a message, it gets the titles of the last commits and the change, without what looks like a
key. Of a file that holds keys it only hears the name. A merge request is made in your browser: Argonaut opens the page
with the words filled in, and has no login there. To learn what kind of server it is, it may ask it for its version.

## Chats of other agents

To go on with a chat of Claude Code or Codex its file is read, and nothing there is ever changed. They are looked for only
when you open that page, a window can name a chat but never a file, and the copy is a chat like any other: it is not
trusted, whatever was allowed there, and it goes to your other computers if your chats do. What is in it goes to the
server of your model with the next question, as in every chat.

## The fence

A command of a project can change the project and an empty home folder that is kept for it. It can read the system and
your compilers. It cannot see the rest of your home, your logins, the clipboard, the desktop, docker or an ssh agent. The
`.git` folder is read only, since Git runs what its settings and hooks name.

On Linux this is bubblewrap with Landlock, on macOS Seatbelt. Where neither works, every command of a project is asked for
and says so.

**What it does not hold.** The network is open unless you close it in the settings, so a command can send out what it can
read: the project. On a Linux kernel before 6.12 sockets without a file, such as that of an X server, are not shut. The
fence is not a virtual machine: a hole in the kernel is a hole in the fence. Without a project there is no fence.

## Text that is not yours

Pages, files and output of commands can hold instructions. The model is told that they are data, but a model can be
fooled. So what it may do does not depend on what it has read: the questions above come either way.

A diagram in an answer is only drawn. No script of it is run, it opens no files and loads nothing, its links do nothing,
and it can not change how the window around it looks.

## Chats on several computers

Chats are sealed on your computer with a key the server never gets. The server sees how many boxes there are, how large
they are, when they change and from which address. The code that adds a computer holds the key: who has it can read the
chats. Settings and keys of models are never sent.

## The small window

The key that opens it on a Mac is registered with the system, which then tells of this one key. No other key is heard, so
it needs no permission for that. The clipboard and a picture of the screen go along only when you press them, for one
question, and the small window is not on the picture.

## What you say

The microphone is open only while you hold or have pressed the button, five minutes at most. It is written down by whisper
on this computer. The sound is kept in a file only you can read, until that is done, and goes nowhere.

In a talk without hands the microphone opens by itself when it is your turn. That begins only when you ask for it, the card
with the waves is there for as long as it lasts, and it ends with one press, with the chat, or when nobody has spoken for 75
seconds. What is heard before somebody speaks is dropped at once. A yes to a command, an edit or a plan can not be said, so
nobody else in the room can say it.

The voice that reads aloud is made on this computer as well. Its model is loaded once from Hugging Face, when you ask for it,
always the same version, and each file has to match its sum.

## New versions

The list of versions is signed with a key that is on no server and that the program knows the open half of. An archive has
to match its sum in that list, and has to start once before it takes the place of the old one. So a changed file on GitHub
is not installed. The first installation has only the certificate of GitHub to go by.

The Mac app has no signature of Apple, see [install](install.md#a-mac-says-that-it-can-not-check-it).

## Reports

Please do not open a public issue for a hole. Use *Report a vulnerability* in the security tab of the repository on GitHub.
