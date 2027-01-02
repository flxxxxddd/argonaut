//! What a mode allows. Checked for every call, whatever the UI or a trust says.
use crate::*;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    Chat,
    Ask,
    Plan,
    #[default]
    Agent,
    Autonomous,
    /// Nobody is asked, and nothing leaves the project.
    Free,
}
impl Mode {
    pub fn of(v: &V) -> Self {
        match s(v) {
            "chat" => Self::Chat,
            "ask" => Self::Ask,
            "plan" => Self::Plan,
            "autonomous" => Self::Autonomous,
            "free" => Self::Free,
            _ => Self::Agent,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Ask => "ask",
            Self::Plan => "plan",
            Self::Agent => "agent",
            Self::Autonomous => "autonomous",
            Self::Free => "free",
        }
    }
    pub fn acts(self) -> bool {
        matches!(self, Self::Agent | Self::Autonomous | Self::Free)
    }
    pub fn note(self) -> &'static str {
        match self {
            Self::Chat => "\n\nThis is chat mode: no tools, answer from what is here.",
            Self::Ask => {
                "\n\nThis is ask mode: look things up with the reading tools only. Nothing can be changed and no command can run."
            }
            Self::Plan => {
                "\n\nThis is plan mode: research with the reading tools, ask when a decision is really open, then call propose_plan once with a complete plan. Nothing can be changed and no command can run until the user approves the plan."
            }
            Self::Free => {
                "\n\nThis is free mode: edits and commands in the project run without a question, so nobody looks at them first. Think before what can not be undone, and leave what the user has not asked for. Nothing outside the project can be reached with the file tools or with commands."
            }
            _ => "",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Effect {
    Read,
    Talk,
    Plan,
    Write,
    Run,
}
/// Every tool there is, for a list that may only leave some of them.
pub const TOOLS: [&str; 24] = [
    "read_file",
    "list_directory",
    "search_files",
    "grep",
    "git_status",
    "git_diff",
    "history_search",
    "context_drop",
    "search_web",
    "read_page",
    "screen",
    "ask_user",
    "todo",
    "load_skill",
    "remember",
    "work_in",
    "propose_plan",
    "propose_exit_plan",
    "delegate",
    "write_file",
    "edit_file",
    "apply_patch",
    "run_command",
    "xvii",
];
pub fn effect(tool: &str) -> Option<Effect> {
    Some(match tool {
        "read_file" | "list_directory" | "search_files" | "grep" | "git_status" | "git_diff"
        | "history_search" | "search_web" | "read_page" | "screen" | "delegate" => Effect::Read,
        "ask_user" | "todo" | "load_skill" | "remember" | "context_drop" | "work_in" => {
            Effect::Talk
        }
        "propose_plan" | "propose_exit_plan" => Effect::Plan,
        "write_file" | "edit_file" | "apply_patch" => Effect::Write,
        "run_command" | "xvii" => Effect::Run,
        _ => return None,
    })
}
/// `platform_read`: an xvii operation its own listing calls harmless.
pub fn permit(mode: Mode, tool: &str, platform_read: bool) -> Result<(), String> {
    let Some(effect) = effect(tool) else {
        return Err(format!("There is no tool {tool}."));
    };
    let ok = match effect {
        Effect::Read | Effect::Talk => mode != Mode::Chat,
        Effect::Plan => mode == Mode::Plan,
        Effect::Write => mode.acts(),
        Effect::Run => mode.acts() || platform_read && mode != Mode::Chat,
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "Refused: {tool} is not allowed in {} mode. Only the user can change the mode. Do not try another way.",
            mode.name()
        ))
    }
}
/// Where typed tools work. Without a project every access is asked for.
#[derive(Clone, Default)]
pub struct Scope {
    pub root: Option<PathBuf>,
    pub home: PathBuf,
    /// The settings of the agent. They hold its keys: no tool reads them, not even with a yes.
    pub settings: PathBuf,
}
pub struct Place {
    pub path: PathBuf,
    pub inside: bool,
    pub shown: String,
}
impl Scope {
    /// The nearest Git root of a chosen folder, or the folder. Never all of home.
    pub fn project(home: &Path, chosen: &Path) -> Result<PathBuf, String> {
        let path = chosen
            .canonicalize()
            .map_err(|_| "This folder does not exist")?;
        if !path.is_dir() {
            return Err("This is not a folder".into());
        }
        let home = home.canonicalize().unwrap_or(home.into());
        let root = path
            .ancestors()
            .take_while(|p| **p != home && p.parent().is_some())
            .find(|p| p.join(".git").exists())
            .unwrap_or(&path)
            .to_owned();
        if root == home || home.starts_with(&root) {
            return Err("Choose a project folder, not the whole home folder".into());
        }
        Ok(root)
    }
    /// `config.json`, what lies beside it as json, and what they may be links to.
    fn own(&self, path: &Path) -> bool {
        let Some(dir) = self.settings.parent().and_then(|d| d.canonicalize().ok()) else {
            return false;
        };
        let json = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().contains(".json"));
        path.parent() == Some(&dir) && json || self.settings.canonicalize().is_ok_and(|s| s == path)
    }
    /// Follow every link first, then compare: a link cannot lead out of the project.
    pub fn place(&self, raw: &str) -> Result<Place, String> {
        if raw.contains('\0') || raw.len() > 4096 {
            return Err("Refused: not a path.".into());
        }
        let base = self.root.as_ref().unwrap_or(&self.home);
        let joined = match raw.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None => base.join(raw),
        };
        let path = match joined.canonicalize() {
            Ok(p) => p,
            Err(_) => {
                // A new file: its folder has to be real, and its name plain.
                if std::fs::symlink_metadata(&joined).is_ok() {
                    return Err("Refused: a link that leads nowhere.".into());
                }
                let name = joined
                    .components()
                    .next_back()
                    .and_then(|c| match c {
                        Component::Normal(n) => Some(n.to_owned()),
                        _ => None,
                    })
                    .ok_or("Refused: not a path.")?;
                let mut missing = vec![name];
                let mut up = joined.parent();
                loop {
                    let dir = up.ok_or("There is no such folder.")?;
                    if let Ok(real) = dir.canonicalize() {
                        break missing.iter().rev().fold(real, |p, n| p.join(n));
                    }
                    match dir.components().next_back() {
                        Some(Component::Normal(n)) => missing.push(n.to_owned()),
                        _ => return Err("Refused: not a path.".into()),
                    }
                    up = dir.parent();
                }
            }
        };
        if self.own(&path) {
            return Err("Refused: these are the settings of the agent itself, with its keys. Only the user looks into them.".into());
        }
        let root = self.root.as_ref().filter(|r| path.starts_with(r));
        let shown = match root {
            Some(r) if path != **r => path.strip_prefix(r).unwrap().display().to_string(),
            _ => path.display().to_string(),
        };
        Ok(Place {
            inside: root.is_some(),
            path,
            shown,
        })
    }
}
/// Names that usually hold keys. Reading one is asked for even inside a project.
pub fn sensitive(path: &Path) -> bool {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let example = [".example", ".sample", ".template"]
        .iter()
        .any(|e| name.ends_with(e));
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_str().unwrap_or_default())
        .collect();
    let folder = parts[..parts.len().saturating_sub(1)]
        .iter()
        .enumerate()
        .any(|(i, c)| match *c {
            ".ssh" | ".gnupg" | ".aws" | ".kube" | ".password-store" | "keyrings" => true,
            // Our own settings and chats, and not any project with this name.
            "argonaut" | "shell-ai" => i.checked_sub(1).is_some_and(|b| {
                matches!(
                    parts[b],
                    ".config"
                        | "cfg"
                        | "state"
                        | "share"
                        | ".cache"
                        | "Application Support"
                        | "Caches"
                )
            }),
            _ => false,
        });
    !example
        && (folder && !name.ends_with(".rs") && !name.ends_with(".toml") && !name.ends_with(".md")
            || name.starts_with(".env")
            || name.starts_with("id_")
            || [
                "credentials",
                "secret",
                ".netrc",
                ".npmrc",
                ".pgpass",
                "token",
            ]
            .iter()
            .any(|w| name.contains(w))
            || [".pem", ".key", ".p12", ".pfx", ".kdbx"]
                .iter()
                .any(|e| name.ends_with(e)))
}
