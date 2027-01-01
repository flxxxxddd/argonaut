//! Opt-in helper edits. Materialize only approved regular files, never run checkout
//! filters or hooks. A worktree is merged or removed only when the user says so.
use super::*;
use std::{
    fs,
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

const LIMIT: std::time::Duration = std::time::Duration::from_secs(20);
type Result<T> = std::result::Result<T, String>;
const CHANGED: &str =
    "The selected files must match the index and HEAD. Review uncommitted changes first.";
const FAILED: &str = "Cannot prepare an isolated Git worktree. Continue in the main chat.";
pub(super) fn files(v: &V) -> Result<Vec<String>> {
    if !(1..=16).contains(&list(v).len()) {
        return Err("List 1 to 16 tracked files to edit.".into());
    }
    let mut names = vec![];
    for value in list(v) {
        let name = s(value);
        if name.len() > 1024
            || name.chars().any(char::is_control)
            || name
                .split('/')
                .any(|p| matches!(p, "" | "." | ".." | ".git"))
            || policy::sensitive(Path::new(name))
            || names.iter().any(|n| n == name)
        {
            return Err("Refused: unsafe or duplicate helper path.".into());
        }
        names.push(name.to_owned());
    }
    Ok(names)
}
pub(super) fn git(dir: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
    git_for(LIMIT, dir, args, input)
}
/// The same with another limit for its time.
pub(super) fn git_for(
    limit: std::time::Duration,
    dir: &Path,
    args: &[&str],
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let mut cmd = Command::new("git");
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.sparseCheckout=false",
            "-C",
        ])
        .arg(dir)
        .args(args);
    let got = argonaut_platform::limit::output(&mut cmd, input, limit).map_err(|_| FAILED)?;
    if !got.status.success() {
        return Err(FAILED.into());
    }
    Ok(got.stdout)
}
fn text(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(git(dir, args, None)?)
        .map_err(|_| FAILED)?
        .trim_end_matches('\n')
        .to_owned())
}
fn source(root: &Path, head: &str, name: &str) -> Result<(Vec<u8>, u32)> {
    let path = root.join(name);
    if path.canonicalize().ok().as_ref() != Some(&path)
        || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 2_000_000)
    {
        return Err(CHANGED.into());
    }
    let content = fs::read(&path).map_err(|_| CHANGED)?;
    let hash = String::from_utf8(git(
        root,
        &["hash-object", "--stdin", "--no-filters"],
        Some(&content),
    )?)
    .map_err(|_| FAILED)?;
    let mode = if path.metadata().map_err(|_| CHANGED)?.permissions().mode() & 0o111 == 0 {
        0o644
    } else {
        0o755
    };
    let prefix = format!("100{mode:o}");
    let id = hash.trim();
    if text(root, &["ls-tree", "-z", head, "--", name])? != format!("{prefix} blob {id}\t{name}\0")
        || text(root, &["ls-files", "--stage", "-z", "--", name])?
            != format!("{prefix} {id} 0\t{name}\0")
    {
        return Err(CHANGED.into());
    }
    Ok((content, mode))
}
pub(super) fn snapshot(root: &Path, names: &[String]) -> Result<String> {
    if text(root, &["rev-parse", "--show-toplevel"])? != root.to_string_lossy() {
        return Err(FAILED.into());
    }
    let head = text(root, &["rev-parse", "--verify", "HEAD^{commit}"])?;
    for name in names {
        source(root, &head, name)?;
    }
    Ok(head)
}
pub(super) fn create(root: &Path, head: &str, tree: &Path, names: &[String]) -> Result<()> {
    if snapshot(root, names)? != head {
        return Err(CHANGED.into());
    }
    let parent = tree.parent().ok_or(FAILED)?;
    storage::private(parent).map_err(|_| FAILED)?;
    if parent.canonicalize().ok().as_deref() != Some(parent)
        || parent.starts_with(root)
        || tree.symlink_metadata().is_ok()
    {
        return Err(FAILED.into());
    }
    git(
        root,
        &[
            "worktree",
            "add",
            "--detach",
            "--no-checkout",
            tree.to_str().ok_or(FAILED)?,
            head,
        ],
        None,
    )?;
    git(tree, &["read-tree", head], None)?;
    let mut omit = vec![];
    for path in git(tree, &["ls-files", "-z"], None)?.split(|b| *b == 0) {
        if !path.is_empty() && !names.iter().any(|n| n.as_bytes() == path) {
            omit.extend_from_slice(path);
            omit.push(0);
        }
    }
    if !omit.is_empty() {
        git(
            tree,
            &["update-index", "-z", "--skip-worktree", "--stdin"],
            Some(&omit),
        )?;
    }
    for name in names {
        let (bytes, mode) = source(root, head, name)?;
        let path = tree.join(name);
        storage::private(path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
        fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(path)
            .and_then(|mut f| f.write_all(&bytes))
            .map_err(|_| FAILED)?;
    }
    Ok(())
}

/// Review against the approved commit, never against a moving working directory.
/// A conflict is a reason for manual reconciliation, not for replacing either copy.
pub(super) fn review(root: &Path, head: &str, tree: &Path, names: &[String]) -> Result<String> {
    let mut out = String::new();
    if snapshot(root, names).as_deref() != Ok(head) {
        out.push_str("Conflict: the project changed. Reconcile manually.\n");
    }
    for name in names {
        let path = tree.join(name);
        if path.canonicalize().ok().as_ref() != Some(&path)
            || !path
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= 2_000_000)
        {
            return Err(CHANGED.into());
        }
        let old = text_blob(root, head, name)?;
        let new = fs::read_to_string(path).map_err(|_| CHANGED)?;
        if old == new {
            continue;
        }
        let patch = similar::TextDiff::from_lines(&old, &new)
            .unified_diff()
            .header(&format!("a/{name}"), &format!("b/{name}"))
            .to_string();
        let clean = export::redact(&patch);
        if out.len() + clean.len() > 24_000 {
            out.push_str("[large diff: review the retained worktree]\n");
            break;
        }
        out.push_str(&clean);
    }
    if out.is_empty() {
        out.push_str("No file changes.");
    }
    Ok(out)
}
fn plain(path: &Path) -> Result<Vec<u8>> {
    if path.canonicalize().ok().as_deref() != Some(path)
        || !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 2_000_000)
    {
        return Err("A file is gone or is no plain file any more. Nothing was written.".into());
    }
    fs::read(path).map_err(|_| "A file could not be read. Nothing was written.".into())
}
/// Three ways: the approved commit, the project as it is now, the copy of the helper.
/// None if both have changed the same place.
pub(super) fn joined(base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<Option<Vec<u8>>> {
    if ours == base {
        return Ok(Some(theirs.into()));
    }
    let dir = tempfile::tempdir().map_err(|_| FAILED)?;
    for (name, data) in [("ours", ours), ("base", base), ("theirs", theirs)] {
        fs::write(dir.path().join(name), data).map_err(|_| FAILED)?
    }
    let mut cmd = Command::new("git");
    cmd.env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["merge-file", "-p", "ours", "base", "theirs"])
        .current_dir(dir.path());
    let out = argonaut_platform::limit::output(&mut cmd, None, LIMIT).map_err(|_| FAILED)?;
    // The code is the number of conflicts, and above 127 something else went wrong.
    match out.status.code() {
        Some(0) => Ok(Some(out.stdout)),
        Some(1..=123) => Ok(None),
        _ => Err(FAILED.into()),
    }
}
type Joined = (Vec<edits::Edit>, Vec<String>);
fn merge(root: &Path, head: &str, tree: &Path, names: &[String]) -> Result<Joined> {
    let (mut ready, mut conflicts) = (vec![], vec![]);
    for name in names {
        let base = git(root, &["cat-file", "blob", &format!("{head}:{name}")], None)?;
        let theirs = plain(&tree.join(name))?;
        let path = root.join(name);
        let ours = plain(&path)?;
        if theirs == base || theirs == ours {
            continue;
        }
        match joined(&base, &ours, &theirs)? {
            Some(all) if all == ours => {}
            Some(all) => ready.push(edits::Edit::between(&path, ours, all).part_of("helper")),
            None => conflicts.push(name.clone()),
        }
    }
    Ok((ready, conflicts))
}
fn discard(root: &Path, tree: &Path) -> Result<()> {
    let path = tree.to_str().ok_or(FAILED)?;
    git(root, &["worktree", "remove", "--force", path], None).map(|_| ())
}
impl Owner {
    /// `helper {act: take|drop, chat, message, step, worker}`: what becomes of the edits of a helper.
    pub(super) fn helper(&mut self, c: &V) -> io::Result<()> {
        let mut told = pick(c, &["chat", "message", "step", "worker"]);
        match self.settled(c) {
            Ok(row) => {
                for (k, v) in row.as_object().into_iter().flatten() {
                    told[k] = v.clone()
                }
            }
            Err(e) => told["error"] = json!(e),
        }
        emit(json!({"helper":told}))
    }
    fn settled(&mut self, c: &V) -> Result<V> {
        let id = s(&c["chat"]);
        if self.busy(id) {
            return Err("Wait for the current response".into());
        }
        let mut chat = self
            .chats
            .items
            .get(id)
            .cloned()
            .ok_or("Chat no longer exists")?;
        let paths = self.paths.clone();
        let part = chat["messages"]
            .as_array_mut()
            .into_iter()
            .flatten()
            .filter(|m| m["id"] == c["message"])
            .flat_map(|m| m["parts"].as_array_mut().into_iter().flatten())
            .find(|p| p["id"] == c["step"] && p["name"] == "delegate")
            .ok_or("These helpers are gone")?;
        let (root, head) = (
            PathBuf::from(s(&part["project"])),
            s(&part["base"]).to_owned(),
        );
        let at = c["worker"].as_u64().unwrap_or(u64::MAX) as usize;
        let row = part["workers"]
            .as_array_mut()
            .and_then(|w| w.get_mut(at))
            .filter(|w| w["tree"].is_string() && w["settled"].is_null())
            .ok_or("There is nothing left to take")?;
        let tree = PathBuf::from(s(&row["tree"]));
        let names = files(&row["files"])?;
        // Only a copy made by this shell, wherever the stored path may point.
        let homes = ["argonaut-worktrees", "nautilus-worktrees"];
        if !homes
            .iter()
            .any(|h| tree.parent() == Some(&paths.state.with_file_name(h)))
            || head.len() < 40
            || !head.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(FAILED.into());
        }
        let title = s(&row["title"]).to_owned();
        let word = if c["act"] == "take" {
            let (ready, conflicts) = merge(&root, &head, &tree, &names)?;
            if !conflicts.is_empty() {
                return Ok(json!({"conflicts":conflicts}));
            }
            let mut steps: Vec<V> = vec![];
            for edit in &ready {
                let step = token();
                if let Err(e) = edit.apply(&paths, id, &step) {
                    // All of it or nothing.
                    edits::undo(&paths, id, &steps, false);
                    return Err(e);
                }
                steps.push(json!(step))
            }
            row["settled"] = json!({"how":"taken","at":millis(),"steps":steps,"files":ready.iter().map(|e| e.path.strip_prefix(&root).unwrap_or(&e.path).display().to_string()).collect::<Vec<_>>()});
            format!("The user has taken the changes of \"{title}\" into the project.")
        } else {
            row["settled"] = json!({"how":"dropped","at":millis()});
            format!("The user has thrown away the changes of \"{title}\".")
        };
        let settled = row["settled"].clone();
        // The model learns of it with the next question.
        part["told"] = json!(format!("{}\n\n{word}", s(&part["told"])));
        self.chats
            .save(&chat)
            .map_err(|_| "Could not update chat storage")?;
        self.chats.items.insert(id.into(), chat);
        self.preview.invalidate();
        // The copy has done its work. If it cannot go, it only takes room.
        let kept = discard(&root, &tree).is_err() && tree.exists();
        Ok(json!({"settled":settled,"kept":kept}))
    }
}
fn text_blob(root: &Path, head: &str, name: &str) -> Result<String> {
    let bytes = git(root, &["cat-file", "blob", &format!("{head}:{name}")], None)?;
    String::from_utf8(bytes).map_err(|_| CHANGED.into())
}
