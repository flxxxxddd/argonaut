# Install

## The newest release

```sh
curl -fsSL https://github.com/flxxxxddd/argonaut/releases/latest/download/install.sh | sh
```

It asks for no password. On Linux it goes into `~/.local/share/argonaut`, with a link in `~/.local/bin` and an entry in
the menu. On a Mac it is `Argonaut.app` in the applications. The script is [scripts/get.sh](../scripts/get.sh), read it
first if you like.

| System | |
|:--|:--|
| Linux, x86_64 and aarch64 | Wayland or X11, a graphics driver with Vulkan, glibc 2.39 or newer: Arch, Fedora 40, Ubuntu 24.04, Debian 13 |
| macOS 12 or newer | Apple silicon and Intel |

### A Mac says that it can not check it

Argonaut has no paid signature of Apple. A Mac stops what a browser has loaded without one, and it does not stop what came
with the line above. If you took the `.dmg` instead, open Argonaut once, then go to *System Settings*, *Privacy &
Security* and press *Open Anyway*. On older systems a right click on it and *Open* is enough. Or say it once in a terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Argonaut.app
```

## New versions

Argonaut looks for them every six hours, loads them in the background and says so under the list of chats. The new one
starts when you press *restart*, or the next time. *Settings, window* has the switch and a button to look now.

The list of versions is signed with a key that is on no server, and each archive has to match its sum there. What was
installed by a package manager or built from the sources is left alone. Who hands the files out in another place sets
`ARGONAUT_FEED` to the address of its `argonaut.json`, for the script and for the program. The signature has to be the same.

## From the sources

```sh
git clone https://github.com/flxxxxddd/argonaut.git
cd argonaut
just install        # Linux: builds, then installs into ~/.local
just bundle         # macOS: makes out/argonaut-VERSION-macos-ARCH.dmg
```

To build: Rust 1.100 or newer (1.96 for the engine and the sync server alone), a C compiler and `pkg-config`. On Linux
also the development files of `alsa-lib`, `fontconfig`, `libxcb`, `libxkbcommon`, `libxkbcommon-x11` and `wayland`.

Speaking wants a whisper beside the program. `scripts/build-whisper.sh FOLDER` builds it, with `cmake`, and on Linux with
`glslc` and the headers of Vulkan and SPIR-V. Then `WHISPER=FOLDER/argonaut-whisper just install`. Without it Argonaut
takes the `whisper-cli` of your system. Reading aloud needs nothing more: `argonaut-speak` is built with the rest.

[packaging/arch](../packaging/arch) has a PKGBUILD for Arch Linux. Other packages can use
`scripts/install.sh install --prefix /usr --destdir "$pkgdir"`.

## What it uses

None of these has to be there. When one is missing, only what depends on it does not work, and Argonaut says so.

| | Linux | macOS |
|:--|:--|:--|
| the fence around commands | `bubblewrap` | there |
| projects, copies for helpers | `git` | `git` |
| the clipboard, a picture of the screen | `wl-clipboard`, `grim` | there |
| pictures and pdf files | `imagemagick`, `poppler` | there |
| notices | `libnotify` | there |
| commands as root | `polkit` | there |
| the engine as a service | `systemd` | there |
| pages beside a chat | Chromium, Chrome, Helium, Brave or Edge, or Obscura from the settings | the same |
| simulators of iPhone and iPad | `x86sim`, from the settings | Xcode, and AXe from the settings |
| Android phones and emulators | `adb` | `adb` |
| a hidden screen for programs of the desktop | `Xvfb` (`xorg-server-xvfb`, `xvfb`) | not yet |
| videos of what was done | `ffmpeg` | `ffmpeg` |

On the hidden screen a program is drawn by the processor. One that wants Vulkan needs a driver for that, `vulkan-swrast` on
Arch and `mesa-vulkan-drivers` on Debian.

### iPhones on a computer that is not a Mac

[x86sim](https://github.com/x86sim/x86sim) runs the simulator of Apple on Linux. It is a program of others under the GPL, and
Argonaut only starts it when it is there. The button "get it" in *Settings, screens* runs its own installer, which loads files
of Apple from Apple.

The terms of Apple for Xcode and its simulators allow them on computers that Apple has made, and on no others. So whether
you do this is your decision, and nothing of it comes with Argonaut. On a Mac there is no such question.

## Start it

It is in the menu, or `argonaut` in a terminal. `argonaut why is my disk full` opens it with these words in a new chat.
There is one window: a second start brings it back.

`argonaut --quick` opens the small window over everything, and a second time puts it away. On a Mac it is ⌥ and space, in
every program; *Settings, shortcuts* changes the keys. On Linux the keys belong to the desktop, so it is told there:

| | |
|:--|:--|
| niri | `Alt+Space { spawn "argonaut" "--quick"; }` in `binds` |
| Hyprland | `bind = ALT, space, exec, argonaut --quick` |
| Sway | `bindsym Mod1+space exec argonaut --quick` |
| KDE Plasma | *Shortcuts, add new, application*: Argonaut has "Ask over everything" in it |
| GNOME | *Keyboard, view and customise shortcuts, custom shortcuts*, with `argonaut --quick` as the command |

It comes sooner when Argonaut runs already. After it was called alone, Argonaut stays ready for ten minutes.

First of all it wants a server of models: *Settings, models, add a server*. Any that speaks the Anthropic or the OpenAI
protocol will do, one on your own computer as well.

## Take it away

```sh
curl -fsSL https://github.com/flxxxxddd/argonaut/releases/latest/download/install.sh | sh -s -- --remove
just uninstall      # when it was built from the sources
```

Chats, settings and keys stay. [Where they are](architecture.md#where-things-are-kept).
