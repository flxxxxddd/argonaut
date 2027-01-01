//! Chats that were held with another agent on this computer go on here. Its files are only read, and only when the user
//! has asked for it; a chat that is taken is a copy of ours.
mod claude;
mod codex;
mod story;

use crate::{runtime::GO_ON, storage::Paths, *};
use std::{
    fs,
    io::{self, BufRead, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use story::{Call, Change, Story};

/// A line longer than this holds nothing that is needed.
const LINE: u64 = 64 << 20;
/// So far the first question is looked for.
const AHEAD: u64 = 4 << 20;
/// So much of the end of a file is looked through for its name.
const TAIL: u64 = 256 << 10;
const LARGEST: u64 = 4 << 30;
const MANY: usize = 2000;

/// What is known of a chat before it is taken.
#[derive(Default)]
struct Head {
    title: String,
    project: String,
    branch: String,
}
struct Found {
    id: String,
    path: PathBuf,
    /// in milliseconds
    at: u64,
    size: u64,
}

fn unread(e: io::Error) -> String {
    format!("The file could not be read: {e}")
}
fn open(path: &Path) -> Result<Box<dyn BufRead>, String> {
    let file = fs::File::open(path).map_err(unread)?;
    if path.extension().is_some_and(|e| e == "zst") {
        let plain = ruzstd::decoding::StreamingDecoder::new(io::BufReader::new(file))
            .map_err(|e| format!("The file could not be unpacked: {e}"))?;
        return Ok(Box::new(io::BufReader::with_capacity(1 << 16, plain)));
    }
    Ok(Box::new(io::BufReader::with_capacity(1 << 18, file)))
}
/// Every line with the place where it begins, until `each` has enough.
fn lines(
    mut file: Box<dyn BufRead>,
    mut each: impl FnMut(u64, &[u8]) -> bool,
) -> Result<(), String> {
    let (mut at, mut line) = (0, vec![]);
    loop {
        line.clear();
        let n = (&mut file)
            .take(LINE)
            .read_until(b'\n', &mut line)
            .map_err(unread)? as u64;
        if n == 0 {
            return Ok(());
        }
        let whole = line.ends_with(b"\n");
        if !whole && n == LINE {
            let mut more = n;
            // the rest of it, without keeping it
            while more > 0 && !line.ends_with(b"\n") {
                at += more;
                line.clear();
                more = (&mut file)
                    .take(LINE)
                    .read_until(b'\n', &mut line)
                    .map_err(unread)? as u64;
            }
            at += more;
            continue;
        }
        if !line.trim_ascii().is_empty() && !each(at, &line) {
            return Ok(());
        }
        at += n
    }
}
/// The last part of a file, from `from` on at the earliest.
fn ending(path: &Path, from: u64) -> io::Result<Vec<u8>> {
    let mut f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    f.seek(SeekFrom::Start(from.max(size.saturating_sub(TAIL))))?;
    let mut out = vec![];
    f.take(TAIL).read_to_end(&mut out)?;
    Ok(out)
}
/// Milliseconds of a time that is written out.
fn when(v: &V) -> u64 {
    let t = s(v).parse::<jiff::Timestamp>().ok();
    t.and_then(|t| u64::try_from(t.as_millisecond()).ok())
        .unwrap_or_default()
}

/// A call of a tool that is the same here.
fn ours(story: &Story, id: &str, name: &str, mut args: V, change: Option<Change>) -> Call {
    if let Some(o) = args.as_object_mut() {
        o.retain(|_, v| !v.is_null() && v != "")
    }
    let path = s(&args["path"]);
    let shown = match path.is_empty() {
        true => s(&args["url"]).to_owned(),
        false => story.shown(&story.cwd.join(path)).0,
    };
    Call {
        id: id.into(),
        name: name.into(),
        command: typed::line(name, &args, &shown),
        args,
        why: String::new(),
        change,
    }
}
/// A call of a tool that is not here. It stays what it was.
fn foreign(id: &str, name: &str, args: &V) -> Call {
    let about = ["description", "subject", "title", "query", "url"];
    let about = about.iter().map(|k| s(&args[*k])).find(|t| !t.is_empty());
    let why = match name.strip_prefix("mcp__").and_then(|n| n.split_once("__")) {
        Some((server, tool)) => format!("{tool} of the server {server}"),
        None => match about {
            Some(t) => format!("{name}: {}", chats::first_words(t, 80)),
            None => name.to_owned(),
        },
    };
    let mut args = args.clone();
    for v in args
        .as_object_mut()
        .into_iter()
        .flat_map(|o| o.values_mut())
    {
        if s(v).len() > 8000 {
            *v = json!(story::clip(s(v), (6000, 2000)))
        }
    }
    Call {
        id: id.into(),
        name: name.into(),
        command: args.to_string(),
        args,
        why,
        change: None,
    }
}
fn todo(items: &V, text: &str) -> V {
    let item = |(i, t): (usize, &V)| {
        let state = match s(&t["status"]) {
            "completed" => "done",
            "in_progress" => "active",
            _ => "open",
        };
        json!({"id":(i+1).to_string(),"text":t[text],"state":state})
    };
    json!({"items":list(items).iter().enumerate().map(item).collect::<Vec<_>>()})
}

fn home(variable: &str, home: &Path, name: &str) -> PathBuf {
    match std::env::var_os(variable).filter(|v| !v.is_empty()) {
        Some(p) => p.into(),
        None => home.join(name),
    }
}
fn folder(path: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
/// The files of both agents by their names, the newest first. None of them is opened.
fn all(user: &Path) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let mut add = |from: &str, id: &str, path: PathBuf| {
        let Some(m) = path.metadata().ok().filter(fs::Metadata::is_file) else {
            return;
        };
        let at = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        out.push(Found {
            id: format!("{from}:{id}"),
            at: at.map_or(0, |t| t.as_millis() as u64),
            size: m.len(),
            path,
        })
    };
    for project in folder(&home("CLAUDE_CONFIG_DIR", user, ".claude").join("projects")) {
        for path in folder(&project) {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            // those of its helpers are parts of another one
            if let Some(id) = name
                .strip_suffix(".jsonl")
                .filter(|n| !n.starts_with("agent-"))
            {
                add("claude", id, path)
            }
        }
    }
    let codex = home("CODEX_HOME", user, ".codex");
    let days = folder(&codex.join("sessions")).flat_map(|y| folder(&y).collect::<Vec<_>>());
    let days = days.flat_map(|m| folder(&m).collect::<Vec<_>>());
    for path in days
        .chain([codex.join("archived_sessions")])
        .flat_map(|d| folder(&d))
    {
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let stem = name
            .strip_suffix(".zst")
            .unwrap_or(&name)
            .strip_suffix(".jsonl");
        // rollout-2026-05-07T17-24-21-5973b6c0-94b8-487b-a530-2aeb6098ae0e
        if let Some(id) = stem
            .and_then(|n| n.strip_prefix("rollout-"))
            .and_then(|n| n.get(n.len().checked_sub(36)?..))
        {
            add("codex", id, path)
        }
    }
    out.sort_by(|a, b| b.at.cmp(&a.at).then(b.size.cmp(&a.size)));
    // one that is packed while it is looked at is there twice
    let mut seen = std::collections::HashSet::new();
    out.retain(|f| seen.insert(f.id.clone()));
    out
}
/// What could be taken, the newest first.
pub fn list_all(user: &Path) -> Vec<V> {
    let names = codex::names(&home("CODEX_HOME", user, ".codex"));
    let rows = all(user).into_iter().take(MANY).filter_map(|f| {
        let (from, id) = f.id.split_once(':')?;
        let mut head = match from {
            "claude" => claude::peek(&f.path)?,
            _ => codex::peek(&f.path)?,
        };
        if let Some(name) = names.get(id).filter(|_| from == "codex") {
            head.title = name.clone()
        }
        Some(json!({"id":f.id,"from":from,"title":chats::first_words(&head.title, 90),"project":head.project,
            "branch":head.branch,"at":f.at,"size":f.size}))
    });
    rows.collect()
}
/// How large the file of a chat is now.
pub fn size(paths: &Paths, id: &str) -> Option<u64> {
    all(&paths.home).iter().find(|f| f.id == id).map(|f| f.size)
}
/// A chat of ours with all that was said there. `id` is the name of one of `list_all`, never a path.
pub fn take(paths: &Paths, id: &str, chat: &str) -> Result<V, String> {
    let f = all(&paths.home)
        .into_iter()
        .find(|f| f.id == id)
        .ok_or("This chat is not there any more")?;
    if f.size > LARGEST {
        return Err("This chat is too large".into());
    }
    let (from, own) = id.split_once(':').unwrap_or_default();
    let files = paths.state.join("files").join(chat);
    let by = if from == "claude" {
        "Claude Code"
    } else {
        "Codex"
    };
    let mut story = Story::new(&paths.home, files, by);
    let head = match from {
        "claude" => {
            claude::read(&f.path, &mut story)?;
            claude::peek(&f.path)
        }
        _ => {
            codex::read(&f.path, &mut story)?;
            codex::peek(&f.path)
        }
    };
    let head = head.unwrap_or_default();
    let (cwd, model) = (story.cwd.clone(), story.model.clone());
    let (messages, view) = story.done();
    if messages.is_empty() {
        return Err("Nothing was said in this chat".into());
    }
    let names = codex::names(&home("CODEX_HOME", &paths.home, ".codex"));
    let title = names.get(own).unwrap_or(&head.title);
    let time = |m: Option<&V>| {
        m.and_then(|m| m["at"].as_u64())
            .filter(|t| *t > 0)
            .unwrap_or(f.at)
    };
    let mut new = json!({"id":chat,"created":time(messages.first()),"updated":f.at.max(time(messages.last())),
        "title":chats::first_words(title, 90),"pinned":false,"model":model,"folder":cwd,
        "origin":{"from":from,"id":id,"size":f.size,"at":f.at,"count":messages.len()},"messages":messages});
    if let Some(v) = view {
        new["view"] = v
    }
    Ok(new)
}
