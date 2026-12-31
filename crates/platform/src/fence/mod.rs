//! The walls around a command: it sees one project, the system to read, and an empty home of its own.
//! What belongs inside is decided above. Here it becomes what the system understands.
pub mod linux;
pub mod macos;

use std::{ffi::OsString, io, path::PathBuf, sync::OnceLock};

/// Compilers and runtimes that live in a home folder. Nothing with a login in it.
pub const KITS: [&str; 19] = [
    ".cargo/bin",
    ".rustup",
    ".local/bin",
    ".local/share/mise",
    ".local/share/uv",
    ".local/share/pnpm",
    ".local/share/fnm",
    ".nvm",
    ".volta",
    ".bun/bin",
    ".deno/bin",
    ".pyenv",
    ".asdf",
    ".sdkman",
    ".juliaup",
    ".ghcup",
    ".dotnet",
    ".opam",
    "go/bin",
];

/// Everything a command may touch. All paths are real ones, without links in them.
#[derive(Clone, Debug, Default)]
pub struct Walls {
    /// The project. It may change all of it, except `git` and `modules`.
    pub root: PathBuf,
    /// The home of the user, and what stands in its place.
    pub home: PathBuf,
    pub own: PathBuf,
    pub net: bool,
    /// Folders the user has opened, and whether they can be changed.
    pub also: Vec<(PathBuf, bool)>,
    /// Settings of the user without a key in them, to read.
    pub notes: Vec<PathBuf>,
    /// What Git of the project reads. Git runs what stands there, later and outside.
    pub git: Vec<PathBuf>,
    /// The folders of submodules inside the project. Their `.git` is only read as well.
    pub modules: Vec<PathBuf>,
    /// The keys of this program, when they lie inside of what is open.
    pub hide: Vec<PathBuf>,
    /// The environment, whole. Nothing else gets in.
    pub env: Vec<(OsString, OsString)>,
    /// The command has a terminal, and Ctrl+C is for it alone.
    pub tty: bool,
}
impl Walls {
    /// What to put before the command.
    pub fn argv(&self) -> io::Result<Vec<OsString>> {
        if cfg!(target_os = "macos") {
            Ok(macos::argv(self))
        } else {
            linux::argv(self)
        }
    }
}
/// The program that builds the walls. It is shown to the user.
pub const PROGRAM: &str = if cfg!(target_os = "macos") {
    "sandbox-exec"
} else {
    "bwrap"
};
/// The walls are a program that stands around the command and gets its signals too.
pub const AROUND: bool = cfg!(target_os = "linux");
/// Why no walls can be built on this computer. Tried for real, once.
pub fn missing() -> Option<&'static str> {
    static WHY: OnceLock<Option<&'static str>> = OnceLock::new();
    *WHY.get_or_init(|| {
        if cfg!(target_os = "macos") {
            macos::missing()
        } else {
            linux::missing()
        }
    })
}
/// The last step before the command starts. Only calls that are safe between fork and exec.
pub fn shut() -> io::Result<()> {
    #[cfg(target_os = "linux")]
    linux::shut()?;
    Ok(())
}
