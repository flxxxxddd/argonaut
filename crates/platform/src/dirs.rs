//! Where things are kept.
use std::{
    env, io,
    path::{Path, PathBuf},
};

const NAME: &str = "argonaut";
/// Its name as a part of a desktop shell. Who has these folders keeps them, so that the
/// shell and the program have the same chats.
const OLD: &str = "shell-ai";

#[derive(Clone, Debug, PartialEq)]
pub struct Dirs {
    pub home: PathBuf,
    pub config: PathBuf,
    pub state: PathBuf,
    /// For the socket and what is trusted until the logout. Nobody else may read it.
    pub run: Option<PathBuf>,
}
impl Dirs {
    pub fn discover() -> io::Result<Self> {
        let home = PathBuf::from(env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?);
        let set = |name| {
            env::var_os(name)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        Ok(Self::of(
            &home,
            set("XDG_CONFIG_HOME"),
            set("XDG_STATE_HOME"),
            set("XDG_RUNTIME_DIR"),
        ))
    }
    fn of(
        home: &Path,
        config: Option<PathBuf>,
        state: Option<PathBuf>,
        run: Option<PathBuf>,
    ) -> Self {
        let support = home.join("Library/Application Support");
        let mac = cfg!(target_os = "macos");
        let or = |set: Option<PathBuf>, linux: &str| {
            set.unwrap_or_else(|| {
                if mac {
                    support.clone()
                } else {
                    home.join(linux)
                }
            })
        };
        let (config, state) = (or(config, ".config"), or(state, ".local/state"));
        // an empty folder says nothing, the settings do
        let has = |name: &str| config.join(name).join("config.json").exists();
        let old = has(OLD) && !has(NAME);
        let name = if old { OLD } else { NAME };
        // macOS has no folder of the session. The names there are short enough for a socket.
        let run = run.or_else(|| mac.then(|| support.join(NAME).join("run")));
        Self {
            home: home.into(),
            config: config.join(name),
            state: state.join(name),
            run: run.map(|r| r.join(name)),
        }
    }
    /// Where an engine that runs on its own listens.
    pub fn socket(&self) -> Option<PathBuf> {
        Some(self.run.as_ref()?.join("agent.sock"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_folders_of_the_shell_are_kept() {
        let home = tempfile::tempdir().unwrap();
        let of = || {
            Dirs::of(
                home.path(),
                Some(home.path().join("c")),
                Some(home.path().join("s")),
                Some("/r".into()),
            )
        };
        assert!(of().config.ends_with("c/argonaut"));
        std::fs::create_dir_all(home.path().join("c/shell-ai")).unwrap();
        assert!(
            of().state.ends_with("s/argonaut"),
            "an empty folder is nobody's"
        );
        std::fs::write(home.path().join("c/shell-ai/config.json"), "{}").unwrap();
        let old = of();
        assert!(old.config.ends_with("c/shell-ai") && old.state.ends_with("s/shell-ai"));
        assert_eq!(old.run, Some("/r/shell-ai".into()));
        std::fs::create_dir_all(home.path().join("c/argonaut")).unwrap();
        assert_eq!(of(), old, "nobody has settings there yet");
        std::fs::write(home.path().join("c/argonaut/config.json"), "{}").unwrap();
        assert!(of().config.ends_with("c/argonaut"), "a new one wins");
    }
}
