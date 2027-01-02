//! A fence around commands: they see one project, the system to read, and an empty home of their own.
//! Going outside is asked for each time, whatever the chat is trusted with.
use crate::{storage::Paths, *};
use argonaut_platform::fence::Walls;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

/// Settings that are worth having, as long as no key is written in them.
const NOTES: [&str; 4] = [
    ".gitconfig",
    ".config/git/config",
    ".config/git/ignore",
    ".cargo/config.toml",
];
const KEEP: [&str; 13] = [
    "LANG",
    "LANGUAGE",
    "TERM",
    "COLORTERM",
    "NO_COLOR",
    "TZ",
    "USER",
    "LOGNAME",
    "SHELL",
    "EDITOR",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "JAVA_HOME",
];

/// What the settings say.
#[derive(Clone, Default)]
pub struct Fence {
    pub on: bool,
    net: bool,
    also: Vec<(PathBuf, bool)>,
}
/// One project behind the fence.
#[derive(Clone)]
pub struct Room {
    pub root: PathBuf,
    home: PathBuf,
    own: PathBuf,
    net: bool,
    also: Vec<(PathBuf, bool)>,
    hide: Vec<PathBuf>,
}
impl Fence {
    /// Commands may use the network.
    pub fn open(&self) -> bool {
        self.net
    }
    pub fn of(cfg: &V) -> Self {
        let f = &cfg["agent"]["fence"];
        Self {
            on: f["on"] != false,
            net: f["net"] != false,
            also: list(&f["also"])
                .iter()
                .map(|a| (PathBuf::from(s(&a["path"])), a["write"] == true))
                .collect(),
        }
    }
    /// The room of a project. None when the fence is off or the chat has no project.
    pub fn room(&self, root: Option<&Path>, paths: &Paths) -> Option<Room> {
        use sha2::{Digest, Sha256};
        use std::os::unix::ffi::OsStrExt;
        let root = root.filter(|_| self.on)?;
        let name = format!("{:x}", Sha256::digest(root.as_os_str().as_bytes()));
        Some(Room {
            root: root.into(),
            home: paths.home.clone(),
            own: paths.state.join("rooms").join(&name[..16]),
            net: self.net,
            also: self.also.clone(),
            hide: vec![paths.config.clone(), paths.state.clone()],
        })
    }
    /// What the model has to know about it. `free`: nobody is there to be asked for the way outside.
    pub fn note(&self, free: bool) -> String {
        format!(
            "\nCommands start in the project, behind a fence: they can change only the project{}. The system, the toolchains and the Git folder are there to read: a commit, a stash or a switch of the branch needs outside. The home folder is an empty one that is kept between commands: files, logins and caches of the user are not in it. Services, the desktop, docker and sessions of the user are out of reach{}. {} Do not look for ways around the fence.",
            if self.also.iter().any(|a| a.1) {
                " and the folders the user has opened"
            } else {
                ""
            },
            if self.net {
                ""
            } else {
                ", and so is the network"
            },
            if free {
                "There is no way outside in this mode, do not set outside: when a step really needs one of them, go on without it and say at the end what is left for the user."
            } else {
                "When a step really needs one of them, set outside to true and say in why what it is needed for: the user is asked each time."
            }
        )
    }
}
/// A folder the user opens for commands. Never one that holds the home folder or the keys of this program.
pub fn folder(paths: &Paths, raw: &str) -> Result<PathBuf, String> {
    let raw = raw.trim();
    let path = match raw.strip_prefix("~/") {
        Some(rest) => paths.home.join(rest),
        None => raw.into(),
    };
    if !path.is_absolute() {
        return Err("Write the whole path, or one that starts with ~/".into());
    }
    let path = path.canonicalize().map_err(|_| "There is no such folder")?;
    let real = |p: &Path| p.canonicalize().unwrap_or(p.into());
    if [&paths.home, &paths.config, &paths.state]
        .iter()
        .any(|p| real(p).starts_with(&path))
        || [&paths.config, &paths.state]
            .iter()
            .any(|p| path.starts_with(real(p)))
    {
        return Err("This would open the whole home folder, or the keys kept here".into());
    }
    if ["/proc", "/sys", "/dev", "/run"]
        .iter()
        .any(|p| path.starts_with(p))
    {
        return Err("This is not a folder for commands".into());
    }
    Ok(path)
}
/// Why there is no fence on this computer.
pub fn missing() -> Option<&'static str> {
    argonaut_platform::fence::missing()
}
impl Room {
    /// One more folder is open, for this command only.
    pub fn with(mut self, path: &Path, write: bool) -> Self {
        self.also.push((path.into(), write));
        self
    }
    /// A server that nobody can reach shows nothing.
    pub fn reachable(mut self) -> Self {
        self.net = true;
        self
    }
    /// What to put before a command. `tty`: it has a terminal and Ctrl+C is for the command alone.
    pub fn argv(&self, tty: bool) -> io::Result<Vec<OsString>> {
        storage::private(&self.own)?;
        storage::private(&self.own.join("tmp"))?;
        // Folders of a session may not be there; those of the system are.
        let mut path = std::env::var_os("PATH").unwrap_or_default();
        if !std::env::split_paths(&path).any(|p| p == Path::new("/usr/bin")) {
            path.push(":/usr/local/bin:/usr/bin:/bin")
        }
        let mut env = vec![
            ("HOME".into(), self.home.clone().into()),
            ("PATH".into(), path),
        ];
        env.extend(std::env::vars_os().filter(|(k, _)| {
            k.to_str()
                .is_some_and(|k| KEEP.contains(&k) || k.starts_with("LC_"))
        }));
        if tty {
            env.push(("TERM".into(), "xterm-256color".into()))
        }
        Walls {
            root: self.root.clone(),
            home: self.home.clone(),
            own: self.own.clone(),
            net: self.net,
            also: self.also.clone(),
            notes: NOTES
                .map(|n| self.home.join(n))
                .into_iter()
                .filter(|at| fs::read_to_string(at).is_ok_and(|t| !keyed(&t)))
                .collect(),
            git: self.git(),
            modules: self.modules(),
            // The settings of this program hold keys. A project may lie around them.
            hide: self
                .hide
                .iter()
                .filter(|at| {
                    at.is_dir()
                        && (at.starts_with(&self.root)
                            || self.also.iter().any(|(open, _)| at.starts_with(open)))
                })
                .cloned()
                .collect(),
            env,
            tty,
        }
        .argv()
    }
    /// What Git of the project reads. The folder of a worktree lies elsewhere and has to point back
    /// here: a command could write any other place into the file.
    fn git(&self) -> Vec<PathBuf> {
        let at = self.root.join(".git");
        let Ok(kind) = fs::symlink_metadata(&at) else {
            return vec![];
        };
        let common = || {
            let text = fs::read_to_string(&at).ok()?;
            let own = self.root.join(text.strip_prefix("gitdir:")?.trim());
            let own = own.canonicalize().ok()?;
            let back = PathBuf::from(fs::read_to_string(own.join("gitdir")).ok()?.trim());
            let common = fs::read_to_string(own.join("commondir")).ok()?;
            (back.canonicalize().ok()? == at.canonicalize().ok()?)
                .then(|| own.join(common.trim()).canonicalize().ok())?
        };
        if kind.is_symlink() {
            return vec![];
        }
        let far = kind.is_file().then(common).flatten();
        [at].into_iter().chain(far).collect()
    }
    /// Submodules inside the project: `git status` outside goes into them.
    fn modules(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, deep: u8, out: &mut Vec<PathBuf>) {
            for at in fs::read_dir(dir).into_iter().flatten().flatten() {
                let at = at.path();
                if deep > 4 || !at.is_dir() || at.is_symlink() {
                    continue;
                }
                if let Ok(text) = fs::read_to_string(at.join("config")) {
                    let tree = text
                        .lines()
                        .find_map(|l| l.trim().strip_prefix("worktree")?.trim().strip_prefix('='));
                    out.extend(tree.and_then(|t| at.join(t.trim()).canonicalize().ok()));
                    walk(&at.join("modules"), deep + 1, out)
                } else {
                    walk(&at, deep + 1, out)
                }
            }
        }
        let mut out = vec![];
        walk(&self.root.join(".git/modules"), 0, &mut out);
        out.retain(|p| *p != self.root && p.starts_with(&self.root) && p.join(".git").exists());
        out.sort();
        out
    }
}
fn keyed(text: &str) -> bool {
    use std::sync::LazyLock;
    static KEY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)token|passw|secret|extraheader|://[^/\s]*@").unwrap()
    });
    KEY.is_match(text)
}
