//! Edits with a diff before and a private copy for undo. One file per step.
use crate::{compact::hex, storage::Paths, *};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};
pub(crate) const MAX: u64 = 2_000_000;
const UNAVAILABLE: &str = "Cannot check storage for undo. Nothing was written.";
const BAD_LIMIT: &str = "Cannot read the checkpoint limit. Nothing was written.";

/// The process-wide writer lock does not serialize edits running in different chats.
/// Lock the existing state directory, not a file inside the store we are measuring.
pub fn checkpoint_lock(state: &Path) -> io::Result<fs::File> {
    storage::private(state)?;
    let guard = fs::File::open(state)?;
    guard.lock()?;
    Ok(guard)
}

/// Unset or null means no owner-imposed quota. Zero explicitly stops new copies.
fn limit(paths: &Paths) -> Result<Option<u64>, &'static str> {
    // serve loads (or creates) config.json first. A missing file during a run
    // is an error, not permission to silently turn a quota off.
    let cfg = storage::read(&paths.config).map_err(|_| BAD_LIMIT)?;
    let agent = &cfg["agent"];
    if !cfg.is_object() || !(agent.is_null() || agent.is_object()) {
        return Err(BAD_LIMIT);
    }
    match &agent["checkpointBytes"] {
        V::Null => Ok(None),
        n => n.as_u64().map(Some).ok_or(BAD_LIMIT),
    }
}

#[derive(Default)]
struct Inventory {
    bytes: u64,
    records: Vec<PathBuf>,
}

/// Count file lengths, including orphaned copies and leftovers of interrupted saves.
/// Never follow a link, assume an unreadable directory is empty, or wrap the total.
fn inventory(paths: &Paths) -> io::Result<Inventory> {
    let root = paths.state.join("checkpoints");
    let mut usage = Inventory::default();
    match root.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(usage),
        Ok(m) if m.is_dir() => {}
        _ => return Err(io::ErrorKind::InvalidData.into()),
    }
    let mut todo = vec![root.clone()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            let path = entry.path();
            if meta.is_dir() {
                todo.push(path);
            } else if meta.is_file() {
                usage.bytes = usage
                    .bytes
                    .checked_add(meta.len())
                    .ok_or(io::ErrorKind::InvalidData)?;
                if dir.parent() == Some(&root) && path.extension().is_some_and(|x| x == "json") {
                    usage.records.push(path);
                }
            } else {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    Ok(usage)
}

fn check_space(paths: &Paths, extra: u64, target: u64) -> Result<(), String> {
    if let Some(max) = limit(paths)? {
        let used = inventory(paths).map_err(|_| UNAVAILABLE)?.bytes;
        if used.checked_add(extra).is_none_or(|peak| peak > max) {
            return Err(format!(
                "Checkpoint limit: {used} of {max} bytes used, {extra} more needed. Nothing was written. Review copies for undo in Settings."
            ));
        }
    }
    // Keep the existing free-space safeguard separate from the owner's logical quota.
    if argonaut_platform::room(&paths.state).map_err(|_| UNAVAILABLE)?
        < extra.saturating_add(target).saturating_add(16_000_000)
    {
        return Err("There is too little space on the disk. Nothing was written.".into());
    }
    Ok(())
}

pub struct Edit {
    pub path: PathBuf,
    pub existed: bool,
    pub diff: String,
    pub added: usize,
    pub removed: usize,
    before: Vec<u8>,
    after: Vec<u8>,
    /// the file goes
    gone: bool,
    /// for a new file, when it is not an ordinary one
    mode: Option<u32>,
    /// the step or the way back that it is a part of, when it is not the step itself
    by: String,
}
/// What the steps of all chats have written just now: the file, what it has become, and when.
static FRESH: std::sync::Mutex<std::collections::VecDeque<(PathBuf, String, u64)>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());
/// A step has written exactly this since then.
pub(crate) fn wrote(path: &Path, after: &str, since: u64) -> bool {
    let fresh = FRESH.lock().unwrap_or_else(|e| e.into_inner());
    fresh
        .iter()
        .any(|(p, h, at)| p == path && h == after && *at >= since)
}
pub(crate) fn content(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m) if m.is_file() && m.len() <= MAX => fs::read(path)
            .map(Some)
            .map_err(|_| "The file could not be read.".into()),
        Ok(m) if m.is_file() => Err("The file is too large to edit this way.".into()),
        _ => Err("This is not a plain file.".into()),
    }
}
pub(crate) fn save(path: &Path, data: &[u8], mode: Option<u32>) -> std::io::Result<()> {
    let dir = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".argonaut-")
        .tempfile_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode.unwrap_or(0o644)))?;
    argonaut_platform::settle(tmp.as_file())?;
    tmp.persist(path)?;
    Ok(())
}
/// Hunks by their text, not by their line numbers. All of them fit, or none is used.
fn patched(text: &str, patch: &str) -> Result<String, String> {
    let mut out = text.to_owned();
    let mut from = 0;
    let mut hunks = 0;
    let patch = patch.replace("\r\n", "\n");
    let mut lines = patch
        .lines()
        .skip_while(|l| !l.starts_with("@@"))
        .peekable();
    while let Some(head) = lines.next() {
        if !head.starts_with("@@") {
            return Err("The patch has a line outside of a hunk.".into());
        }
        hunks += 1;
        let (mut old, mut new) = (String::new(), String::new());
        let mut last = ' ';
        while let Some(l) = lines.next_if(|l| !l.starts_with("@@")) {
            let kind = l.chars().next().unwrap_or(' ');
            let body = l.get(1..).unwrap_or_default();
            match kind {
                ' ' | '-' | '+' => {
                    if kind != '+' {
                        old += body;
                        old.push('\n')
                    }
                    if kind != '-' {
                        new += body;
                        new.push('\n')
                    }
                    last = kind
                }
                '\\' => {
                    // The line before has no line end in the file.
                    if last != '+' {
                        old.pop();
                    }
                    if last != '-' {
                        new.pop();
                    }
                }
                _ => return Err(format!("Hunk {hunks} has a line without a mark.")),
            }
        }
        if old == new || old.is_empty() {
            return Err(format!(
                "Hunk {hunks} changes nothing, or has no line of the file to go by."
            ));
        }
        // The last line of a file often has no line end.
        if !out[from..].contains(&old)
            && !out.ends_with('\n')
            && out[from..].ends_with(old.trim_end_matches('\n'))
        {
            old.pop();
            new.pop();
        }
        let whole = |at: usize| at == 0 || out.as_bytes()[at - 1] == b'\n';
        let mut places = out[from..]
            .match_indices(&old)
            .map(|(at, _)| from + at)
            .filter(|at| whole(*at));
        let Some(at) = places.next() else {
            return Err(format!(
                "Hunk {hunks} does not fit the file. Read it again."
            ));
        };
        if places.next().is_some() {
            return Err(format!(
                "Hunk {hunks} fits several places. Give more lines around it."
            ));
        }
        out.replace_range(at..at + old.len(), &new);
        from = at + new.len()
    }
    if hunks == 0 {
        return Err("The patch has no hunk.".into());
    }
    Ok(out)
}
impl Edit {
    pub fn plan(tool: &str, args: &V, path: &Path) -> Result<Self, String> {
        let old = content(path)?;
        let existed = old.is_some();
        let before = old.unwrap_or_default();
        let Ok(text) = std::str::from_utf8(&before) else {
            return Err("This is not a text file.".into());
        };
        if text.contains('\0') {
            return Err("This is a binary file.".into());
        }
        // The model writes \n; the file keeps the line ends it has.
        let crlf = text.contains("\r\n");
        let ends = |t: &str| {
            let t = t.replace("\r\n", "\n");
            if crlf { t.replace('\n', "\r\n") } else { t }
        };
        let after = if tool == "apply_patch" {
            if !existed {
                return Err("There is no such file: use write_file for a new one.".into());
            }
            ends(&patched(&text.replace("\r\n", "\n"), s(&args["patch"]))?)
        } else if tool == "write_file" {
            if !args["content"].is_string() {
                return Err("The content is missing.".into());
            }
            ends(s(&args["content"]))
        } else {
            if !existed {
                return Err("There is no such file: use write_file for a new one.".into());
            }
            let (old, new) = (ends(s(&args["old"])), ends(s(&args["new"])));
            let n = if old.is_empty() {
                0
            } else {
                text.matches(&old).count()
            };
            match n {
                0 => return Err("The old text is not in the file. Read it again.".into()),
                1 => {}
                _ if args["all"] == true => {}
                _ => {
                    return Err(format!(
                        "The old text occurs {n} times. Take more lines around it, or set all."
                    ));
                }
            }
            text.replace(&old, &new)
        };
        if after.len() as u64 > MAX {
            return Err("The new content is too large.".into());
        }
        if existed && after == text {
            return Err("This changes nothing.".into());
        }
        let diff = similar::TextDiff::from_lines(text, after.as_str());
        let count = |t| diff.iter_all_changes().filter(|c| c.tag() == t).count();
        let (added, removed) = (
            count(similar::ChangeTag::Insert),
            count(similar::ChangeTag::Delete),
        );
        let shown = diff.unified_diff().context_radius(3).to_string();
        if shown.len() > 200_000 {
            return Err(
                "The change is too large to be looked through. Do it in smaller steps.".into(),
            );
        }
        Ok(Self {
            path: path.into(),
            existed,
            diff: shown,
            added,
            removed,
            after: after.into_bytes(),
            before,
            gone: false,
            mode: None,
            by: String::new(),
        })
    }
    /// From one state of a file to another, also when there is none before or after.
    pub(crate) fn turns(
        path: &Path,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
        mode: Option<u32>,
    ) -> Self {
        let (existed, gone) = (before.is_some(), after.is_none());
        let mut edit = Self::between(path, before.unwrap_or_default(), after.unwrap_or_default());
        (edit.existed, edit.gone, edit.mode) = (existed, gone, mode);
        edit
    }
    pub(crate) fn between(path: &Path, before: Vec<u8>, after: Vec<u8>) -> Self {
        let (old, new) = (
            String::from_utf8_lossy(&before).into_owned(),
            String::from_utf8_lossy(&after).into_owned(),
        );
        let diff = similar::TextDiff::from_lines(&old, &new);
        let count = |t| diff.iter_all_changes().filter(|c| c.tag() == t).count();
        Self {
            path: path.into(),
            existed: true,
            diff: diff.unified_diff().context_radius(3).to_string(),
            added: count(similar::ChangeTag::Insert),
            removed: count(similar::ChangeTag::Delete),
            before,
            after,
            gone: false,
            mode: None,
            by: String::new(),
        }
    }
    pub(crate) fn part_of(mut self, by: &str) -> Self {
        self.by = by.into();
        self
    }
    /// Only what was shown: a file that changed meanwhile is left alone.
    pub fn apply(&self, paths: &Paths, chat: &str, step: &str) -> Result<(), String> {
        let _guard = checkpoint_lock(&paths.state).map_err(|_| UNAVAILABLE)?;
        self.apply_locked(paths, chat, step, false)
    }
    fn apply_locked(&self, paths: &Paths, chat: &str, step: &str, dry: bool) -> Result<(), String> {
        let unchanged = || {
            let now = content(&self.path)?;
            if now.is_some() != self.existed || now.unwrap_or_default() != self.before {
                return Err("The file has changed since the diff was made. Nothing was written. Read it again.".to_owned());
            }
            Ok(())
        };
        unchanged()?;
        let mode = fs::metadata(&self.path)
            .ok()
            .map(|m| m.permissions().mode() & 0o7777)
            .or(self.mode);
        let kept = self.copy(paths, chat, step, mode, self.after.len() as u64, dry)?;
        if dry {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|_| "The folder could not be made.")?
        }
        unchanged()?;
        if self.gone {
            fs::remove_file(&self.path)
        } else {
            save(&self.path, &self.after, mode)
        }
        .map_err(|_| "The file could not be written.")?;
        // The file is written either way; undo compares contents, not this word.
        let _ = storage::store(&kept.0, &kept.1);
        let mut fresh = FRESH.lock().unwrap_or_else(|e| e.into_inner());
        fresh.push_back((self.path.clone(), hex(&self.after), millis()));
        if fresh.len() > 512 {
            fresh.pop_front();
        }
        Ok(())
    }
    /// The file is as it should be already, somebody else has written it. Only the copies are made, for the way back.
    pub(crate) fn keep(&self, paths: &Paths, chat: &str, step: &str) -> Result<(), String> {
        let _guard = checkpoint_lock(&paths.state).map_err(|_| UNAVAILABLE)?;
        let (at, done) = self.copy(paths, chat, step, self.mode, 0, false)?;
        storage::store(&at, &done).map_err(|e| e.to_string())
    }
    /// What it was and what it becomes, on the disk before anything is written. With it comes what stands there once it is.
    fn copy(
        &self,
        paths: &Paths,
        chat: &str,
        step: &str,
        mode: Option<u32>,
        target: u64,
        dry: bool,
    ) -> Result<(PathBuf, V), String> {
        let dir = folder(paths, chat);
        let copy = "The copy for undo could not be saved. Nothing was written.";
        if !plain(chat) || !plain(step) {
            return Err(copy.into());
        }
        for parent in [paths.state.join("checkpoints"), dir.clone()] {
            match parent.symlink_metadata() {
                Ok(m) if m.is_dir() => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(copy.into()),
            }
        }
        let [before, after, meta] =
            ["before", "after", "json"].map(|ext| dir.join(format!("{step}.{ext}")));
        for file in [&before, &after, &meta] {
            if !matches!(file.symlink_metadata(), Err(e) if e.kind() == io::ErrorKind::NotFound) {
                return Err(copy.into());
            }
        }
        let mut prepared = json!({"step":step,"path":self.path,"existed":self.existed,"mode":mode,"before":hex(&self.before),"after":hex(&self.after),"added":self.added,"removed":self.removed,"at":millis(),"state":"prepared"});
        if self.gone {
            prepared["gone"] = json!(true)
        }
        if !self.by.is_empty() {
            prepared["by"] = json!(self.by)
        }
        let mut done = prepared.clone();
        done["state"] = json!("done");
        // Atomic replacement briefly keeps both compact JSON records on disk.
        let peak = self.before.len()
            + self.after.len()
            + prepared.to_string().len()
            + done.to_string().len();
        check_space(paths, peak as u64, target)?;
        if dry {
            return Ok((meta, done));
        }
        storage::private(&dir).map_err(|_| copy)?;
        if self.existed {
            save(&before, &self.before, Some(0o600)).map_err(|_| copy)?;
        }
        save(&after, &self.after, Some(0o600)).map_err(|_| copy)?;
        // store also syncs the directory containing both copies before the edit.
        storage::store(&meta, &prepared).map_err(|_| copy)?;
        Ok((meta, done))
    }
}
/// The separate places of one edit, as its owner sees them.
pub fn hunks(paths: &Paths, chat: &str, step: &str) -> Result<Vec<V>, String> {
    Ok(pieces(paths, chat, step)?
        .1
        .iter()
        .enumerate()
        .map(|(i, p)| json!({"index":i,"diff":p.0}))
        .collect())
}
type Piece = (String, String, String);
fn pieces(paths: &Paths, chat: &str, step: &str) -> Result<(V, Vec<Piece>), String> {
    let gone = "The copies of this edit are gone.";
    if !plain(step) {
        return Err(gone.into());
    }
    let dir = folder(paths, chat);
    let record = storage::read(dir.join(format!("{step}.json"))).map_err(|_| gone)?;
    if record["existed"] != true {
        return Err("A new file can only be taken back as a whole.".into());
    }
    let text = |end: &str, hash: &V| {
        fs::read(dir.join(format!("{step}.{end}")))
            .ok()
            .filter(|d| *hash == hex(d))
            .and_then(|d| String::from_utf8(d).ok())
            .ok_or(gone)
    };
    let (old, new) = (
        text("before", &record["before"])?,
        text("after", &record["after"])?,
    );
    let diff = similar::TextDiff::from_lines(&old, &new);
    let (a, b): (Vec<_>, Vec<_>) = (
        old.split_inclusive('\n').collect(),
        new.split_inclusive('\n').collect(),
    );
    let mut out = vec![];
    for group in diff.grouped_ops(2) {
        let (Some(first), Some(last)) = (group.first(), group.last()) else {
            continue;
        };
        let (o, n) = (
            first.old_range().start..last.old_range().end,
            first.new_range().start..last.new_range().end,
        );
        let shown: String = group
            .iter()
            .flat_map(|op| diff.iter_changes(op))
            .map(|c| format!("{}{}", c.tag(), c.to_string_lossy().trim_end_matches('\n')) + "\n")
            .collect();
        out.push((shown, a[o].concat(), b[n].concat()))
    }
    Ok((record, out))
}
/// Take back some places of an edit, also when other places have changed since.
pub fn undo_hunks(
    paths: &Paths,
    chat: &str,
    step: &str,
    wanted: &[V],
    dry: bool,
) -> Result<V, String> {
    let _guard = checkpoint_lock(&paths.state).map_err(|_| UNAVAILABLE)?;
    let (record, all) = pieces(paths, chat, step)?;
    let path = PathBuf::from(s(&record["path"]));
    let now = content(&path)?.ok_or("The file is gone.")?;
    let mut text = String::from_utf8(now.clone()).map_err(|_| "This is not a text file.")?;
    let mut n = 0;
    for (i, (_, before, after)) in all.iter().enumerate() {
        if !wanted.iter().any(|w| *w == i) {
            continue;
        }
        let mut found = text.match_indices(after.as_str());
        let at = match (found.next(), found.next()) {
            (Some((at, _)), None) if !after.is_empty() => at,
            _ => {
                return Err(format!(
                    "Place {} has changed since then. Nothing was taken back.",
                    i + 1
                ));
            }
        };
        text.replace_range(at..at + after.len(), before);
        n += 1
    }
    if n == 0 {
        return Err("Choose a place.".into());
    }
    let edit = Edit::between(&path, now, text.into_bytes()).part_of("undo");
    // The way back is an edit too, with a copy of its own.
    edit.apply_locked(paths, chat, &token(), dry)?;
    Ok(json!({"step":step,"places":n,"diff":edit.diff}))
}
/// The copies kept for undo: how many edits and bytes. With `before` those older go away, and only those.
pub fn copies(paths: &Paths, busy: &dyn Fn(&str) -> bool, before: Option<u64>) -> V {
    let Ok(_guard) = checkpoint_lock(&paths.state) else {
        return json!({"error":UNAVAILABLE});
    };
    let Ok(mut usage) = inventory(paths) else {
        return json!({"error":UNAVAILABLE});
    };
    let mut gone = 0;
    if let Some(before) = before {
        for path in &usage.records {
            let Some(chat) = path
                .parent()
                .and_then(Path::file_name)
                .and_then(|n| n.to_str())
            else {
                continue;
            };
            if busy(chat)
                || !plain(chat)
                || !path.file_stem().and_then(|n| n.to_str()).is_some_and(plain)
            {
                continue;
            }
            // A record that cannot be read has no known age, so it stays.
            let Ok(record) = storage::read(path) else {
                continue;
            };
            if record["at"].as_u64().is_some_and(|at| at < before) &&
                // The record goes last: half a removal can be finished later.
                ["after", "before", "json"].iter().all(|ext| match fs::remove_file(path.with_extension(ext)) {
                    Ok(()) => true,
                    Err(e) => e.kind() == io::ErrorKind::NotFound,
                })
            {
                gone += 1;
            }
        }
        let Ok(current) = inventory(paths) else {
            return json!({"error":UNAVAILABLE, "gone":gone});
        };
        usage = current;
    }
    let mut report = json!({"count":usage.records.len(),"bytes":usage.bytes,"gone":gone});
    match limit(paths) {
        Ok(max) => report["limitBytes"] = json!(max),
        Err(e) => report["error"] = json!(e),
    }
    report
}
/// What is kept of the edits of one chat belongs to another from now on.
pub fn hand_over(paths: &Paths, from: &str, to: &str) {
    let (from, to) = (folder(paths, from), folder(paths, to));
    let Ok(_guard) = checkpoint_lock(&paths.state) else {
        return;
    };
    let all = fs::read_dir(from).into_iter().flatten().flatten();
    for e in all.filter(|_| storage::private(&to).is_ok()) {
        let _ = fs::rename(e.path(), to.join(e.file_name()));
    }
}
pub fn folder(paths: &Paths, chat: &str) -> PathBuf {
    paths.state.join("checkpoints").join(chat)
}
fn plain(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Every recorded edit of a chat, the oldest first.
pub(crate) fn records(paths: &Paths, chat: &str) -> Vec<V> {
    let mut out: Vec<V> = fs::read_dir(folder(paths, chat))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| storage::read(e.path()).ok())
        .collect();
    // those of one command may have the same moment
    let when = |r: &V| r["at"].as_u64().unwrap_or_default();
    out.sort_by(|a, b| (when(a), s(&a["path"])).cmp(&(when(b), s(&b["path"]))));
    out
}
/// The same with what is there now.
pub fn changes(paths: &Paths, chat: &str) -> Vec<V> {
    let mut out = records(paths, chat);
    for r in &mut out {
        r["now"] = json!(status(r))
    }
    out
}
fn status(r: &V) -> &'static str {
    // Taken back once is final: the same text typed later belongs to the user.
    if r["state"] == "undone" {
        return "undone";
    }
    let now = content(Path::new(s(&r["path"])));
    match now {
        Err(_) => "conflict",
        Ok(None) if r["gone"] == true => "applied",
        Ok(None) if r["existed"] == false => "undone",
        Ok(None) => "conflict",
        Ok(Some(d)) => {
            let h = hex(&d);
            if r["after"] == h && r["gone"] != true {
                "applied"
            } else if r["existed"] == true && r["before"] == h {
                "undone"
            } else {
                "conflict"
            }
        }
    }
}
/// Take edits back, the newest first. Anything edited by someone since then stays.
pub fn undo(paths: &Paths, chat: &str, steps: &[V], dry: bool) -> Vec<V> {
    try_undo(paths, chat, steps, dry).unwrap_or_else(|error| {
        steps
            .iter()
            .map(|step| json!({"step":step,"result":"failed","error":error}))
            .collect()
    })
}
fn try_undo(paths: &Paths, chat: &str, steps: &[V], dry: bool) -> Result<Vec<V>, String> {
    let _guard = checkpoint_lock(&paths.state).map_err(|_| UNAVAILABLE)?;
    let dir = folder(paths, chat);
    let mut out = vec![];
    let mut ready = vec![];
    let (mut growth, mut peak) = (0u64, 0u64);
    // Plan the entire selection before restoring any file. The atomic updates of
    // existing records also consume space, even when undo removes a new file.
    let mut seen: std::collections::HashMap<String, V> = Default::default();
    for r in changes(paths, chat).into_iter().rev() {
        let step = s(&r["step"]);
        if !steps.contains(&r["step"]) || !plain(step) {
            continue;
        }
        let state = match seen.get(s(&r["path"])) {
            Some(before) if *before == r["after"] && r["state"] != "undone" => "applied",
            Some(_) => "conflict",
            None => status(&r),
        };
        let mut row = json!({"step":step,"path":r["path"],"result":state});
        if state == "applied" {
            seen.insert(s(&r["path"]).into(), r["before"].clone());
            row["result"] = json!("ready");
            let meta = dir.join(format!("{step}.json"));
            let mut marked = r.clone();
            remove(&mut marked, "now");
            marked["state"] = json!("undone");
            marked["undone_at"] = json!(millis());
            let size = marked.to_string().len() as u64;
            let old = fs::metadata(&meta).map_err(|_| UNAVAILABLE)?.len();
            peak = peak.max(growth.checked_add(size).ok_or(UNAVAILABLE)?);
            growth += size.saturating_sub(old);
            ready.push((out.len(), r, marked, meta));
        }
        out.push(row);
    }
    if peak != 0 {
        check_space(paths, peak, 0)?;
    }
    if !dry {
        for (i, r, marked, meta) in ready {
            let state = status(&r);
            if state != "applied" {
                out[i]["result"] = json!(state);
                continue;
            }
            let path = PathBuf::from(s(&r["path"]));
            let done = if r["existed"] == true {
                fs::read(meta.with_extension("before")).and_then(|d| {
                    if hex(&d) != s(&r["before"]) {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    // a file that was deleted may have been the last one of its folder
                    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
                    save(&path, &d, r["mode"].as_u64().map(|m| m as u32))
                })
            } else {
                fs::remove_file(&path)
            };
            out[i]["result"] = json!(if done.is_ok() { "undone" } else { "failed" });
            if done.is_ok() && storage::store(&meta, &marked).is_err() {
                out[i]["error"] =
                    json!("The file was restored, but the undo record could not be saved.");
            }
        }
    }
    Ok(out)
}
