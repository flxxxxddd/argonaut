//! In which folder a step works, when that is not the project of its chat.
use crate::policy::Scope;
use std::path::{Component, Path, PathBuf};

/// One of these shows that a folder is a project.
const MARKS: [&str; 20] = [
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "setup.py",
    "requirements.txt",
    "go.mod",
    "Package.swift",
    "CMakeLists.txt",
    "meson.build",
    "Makefile",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "composer.json",
    "Gemfile",
    "pubspec.yaml",
    "deno.json",
    "flake.nix",
    "index.html",
    "AGENTS.md",
];
/// Folders of a home that hold all kinds of things. None of them is a project.
const COMMON: [&str; 13] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Music",
    "Videos",
    "Movies",
    "Public",
    "Templates",
    "Library",
    "Applications",
    "bin",
    "go",
];
/// Folders of the system. What is changed there belongs to no project.
const SYSTEM: [&str; 21] = [
    "/usr",
    "/etc",
    "/var",
    "/tmp",
    "/proc",
    "/sys",
    "/dev",
    "/run",
    "/opt",
    "/boot",
    "/lib",
    "/lib64",
    "/bin",
    "/sbin",
    "/nix",
    "/root",
    "/System",
    "/Library",
    "/Applications",
    "/private/var",
    "/private/tmp",
];

/// A folder that a chat may work in: below the home, or beside the system, and nothing that is hidden.
pub fn fits(home: &Path, dir: &Path) -> bool {
    let plain = |p: &Path| {
        p.components().all(|c| match c {
            Component::Normal(n) => !n.to_string_lossy().starts_with('.'),
            _ => true,
        })
    };
    match dir.strip_prefix(home) {
        Ok(rest) => rest.components().next().is_some() && plain(rest),
        Err(_) => {
            !home.starts_with(dir)
                && dir.components().count() > 2
                && !SYSTEM.iter().any(|s| dir.starts_with(s))
                && plain(dir)
        }
    }
}
/// The project that this path belongs to, or would be the beginning of. None when it is that of the chat, or none.
/// `path` is real as far as it exists. `new`: something is written there.
pub fn of(scope: &Scope, path: &Path, new: bool) -> Option<PathBuf> {
    let home = scope.home.canonicalize().unwrap_or(scope.home.clone());
    let root = scope.root.as_deref();
    if root.is_some_and(|r| path.starts_with(r)) {
        return None;
    }
    let dir = if path.is_dir() { path } else { path.parent()? };
    let fitting = || dir.ancestors().take_while(|d| fits(&home, d));
    let common = |d: &Path| {
        d.parent() == Some(&home)
            && d.file_name()
                .is_some_and(|n| COMMON.iter().any(|c| n == *c))
    };
    let marked = |d: &&Path| !common(d) && MARKS.iter().any(|m| d.join(m).exists());
    let git = fitting().find(|d| d.join(".git").exists());
    // the outermost one: a package inside of a workspace has a mark of its own
    let found = git
        .or_else(|| fitting().filter(marked).last())
        .or_else(|| {
            // a folder that is only being made
            new.then(|| fitting().take_while(|d| !d.exists()).last())?
        })
        .or_else(|| {
            let deep = |d: &&Path| {
                d.strip_prefix(&home)
                    .is_ok_and(|r| r.components().count() > 1)
            };
            new.then(|| fitting().next().filter(deep))?
        })?;
    (Some(found) != root).then(|| found.to_owned())
}
/// The words of a command, as far as they are plain. What a shell would fill in is none of ours.
fn words(command: &str) -> Vec<String> {
    let (mut all, mut now, mut quote, mut some) = (vec![], String::new(), None, false);
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quote) {
            (c, Some(q)) if c == q => quote = None,
            (c, Some(_)) => now.push(c),
            ('\'' | '"', None) => (quote, some) = (Some(c), true),
            ('\\', None) => now.extend(chars.next()),
            (c, None) if c.is_whitespace() || ";&|()".contains(c) => {
                if some || !now.is_empty() {
                    all.push(std::mem::take(&mut now))
                }
                some = false;
                if c == '\n' || ";&|()".contains(c) {
                    while chars.next_if(|n| "&|".contains(*n)).is_some() {}
                    all.push(";".into())
                }
            }
            (c, None) => now.push(c),
        }
    }
    if some || !now.is_empty() {
        all.push(now)
    }
    all
}
/// Where a command goes: the last `cd`, or the repository that git is told.
pub fn goes(scope: &Scope, command: &str) -> Option<PathBuf> {
    let all = words(command);
    let mut at = scope.root.clone().unwrap_or(scope.home.clone());
    let mut moved = None;
    for (i, w) in all.iter().enumerate() {
        let first = i == 0 || all[i - 1] == ";";
        let to = match &**w {
            "cd" | "pushd" if first => all.get(i + 1).filter(|n| *n != "--").or(all.get(i + 2)),
            "-C" if all.get(i.wrapping_sub(1)).is_some_and(|p| p == "git") => all.get(i + 1),
            _ => None,
        };
        let Some(to) = to.filter(|t| !t.contains(['$', '`', '*', '?']) && *t != ";" && *t != "-")
        else {
            continue;
        };
        at = match to.strip_prefix("~/") {
            Some(rest) => scope.home.join(rest),
            None => at.join(to),
        };
        moved = Some(at.clone())
    }
    // a folder that the command makes itself has no real path yet
    let place = scope.place(moved?.to_str()?).ok()?;
    if place.inside {
        return None;
    }
    of(scope, &place.path, true).or_else(|| {
        let home = scope.home.canonicalize().unwrap_or(scope.home.clone());
        (!place.path.exists() && fits(&home, &place.path)).then_some(place.path)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn home() -> (tempfile::TempDir, Scope) {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        for d in [
            "Desktop/notes",
            "work/site/src",
            "work/rust/crates/a",
            "lib/tool/.git",
            "lib/tool/deep/in",
            ".config/app",
            "here/.git",
        ] {
            fs::create_dir_all(home.join(d)).unwrap()
        }
        for f in [
            "work/site/package.json",
            "work/rust/Cargo.toml",
            "work/rust/crates/a/Cargo.toml",
        ] {
            fs::write(home.join(f), "").unwrap()
        }
        let scope = Scope {
            root: Some(home.join("here")),
            home,
            settings: PathBuf::new(),
        };
        (t, scope)
    }
    #[test]
    fn the_project_of_a_file_is_found() {
        let (_t, scope) = home();
        let is = |path: &str, new| {
            of(&scope, &scope.home.join(path), new)
                .map(|p| p.strip_prefix(&scope.home).unwrap().display().to_string())
        };
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(is("here/a.txt", true), None, "it is the one of the chat");
        assert_eq!(is("lib/tool/deep/in/x.c", false), some("lib/tool"));
        assert_eq!(is("work/site/src/a.ts", false), some("work/site"));
        assert_eq!(is("work/rust/crates/a/lib.rs", true), some("work/rust"));
        // the first folder that is not there yet
        assert_eq!(is("work/new/src/main.rs", true), some("work/new"));
        assert_eq!(is("new/src/main.rs", true), some("new"));
        assert_eq!(is("work/new/src/main.rs", false), None, "only looked at");
        // a place for all kinds of things is no project
        assert_eq!(is("Desktop/a.txt", true), None);
        assert_eq!(is("a.txt", true), None);
        assert_eq!(is("Desktop/notes/a.txt", true), some("Desktop/notes"));
        assert_eq!(is(".config/app/a.toml", true), None);
        assert_eq!(of(&scope, Path::new("/etc/fstab"), true), None);
        assert_eq!(of(&scope, Path::new("/usr/share/x/a"), true), None);
    }
    #[test]
    fn a_command_says_where_it_goes() {
        let (_t, scope) = home();
        let is = |c: &str| {
            goes(&scope, c).map(|p| p.strip_prefix(&scope.home).unwrap().display().to_string())
        };
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(is("ls -la"), None);
        assert_eq!(is("cd src && ls"), None);
        assert_eq!(is("cd ~/work/site && npm test"), some("work/site"));
        assert_eq!(is("cd ../work && cd site; ls"), some("work/site"));
        assert_eq!(is("git -C ../lib/tool/deep status"), some("lib/tool"));
        assert_eq!(
            is("mkdir -p ~/work/fresh && cd ~/work/fresh && git init"),
            some("work/fresh")
        );
        assert_eq!(is("cd '../work/site'\nls"), some("work/site"));
        assert_eq!(is("echo cd ~/work/site"), None);
        assert_eq!(is("cd $HOME/work/site"), None);
        assert_eq!(is("cd /etc"), None);
        assert_eq!(is("cd"), None);
        assert_eq!(is("cd -"), None);
    }
}
