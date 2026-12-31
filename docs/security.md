# Security

Argonaut lets a model act on your computer. This is what stands between the two.

## What is asked for

- Reading inside the project is free. Reading elsewhere, or a file that usually holds keys, is asked for.
- Every edit is shown as a diff first.
- Every command is shown first. You can trust a chat; then its commands and its edits in the project run without a
  question until you log out. **In a chat without a project, or with the fence switched off, a trusted command can reach
  everything you can.**
- Never covered by that trust: commands of a project that have to go outside the fence, commands as root, changes on a platform, plans, and pages of
  the web whose address was neither yours nor found by a search.
- The settings of Argonaut itself, with your keys, are closed for its file tools.

## The fence

A command of a project can change the project and an empty home folder that is kept for it. It can read the system and
your compilers. It cannot see the rest of your home, your logins, the clipboard, the desktop, docker or an ssh agent. The
`.git` folder is read only, since Git runs what its settings and hooks name.

On Linux this is bubblewrap with Landlock, on macOS Seatbelt. Where neither works, every
command of a project is asked for and says so. The rules for macOS are written and not yet tried on a Mac.

**What it does not hold.** The network is open unless you close it in the settings, so a command can send out what it can
read: the project. On a Linux kernel before 6.12 sockets without a file, such as that of an X server, are not shut. The
fence is not a virtual machine: a hole in the kernel is a hole in the fence. Without a project there is no fence.

## Text that is not yours

Pages, files and output of commands can hold instructions. The model is told that they are data, but a model can be
fooled. So what it may do does not depend on what it has read: the questions above come either way.

## Chats on several computers

Chats are sealed on your computer with a key the server never gets. The server sees how many boxes there are, how large
they are, when they change and from which address. The code that adds a computer holds the key: who has it can read the
chats. Settings and keys of models are never sent.

## Reports

Please do not open a public issue for a hole. Use *Report a vulnerability* in the security tab of the repository on GitHub.
