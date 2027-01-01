//! Narrow tools with bounded output. Reading only; edits live in `edits`.
use crate::{
    policy::{Effect, Mode, Scope, effect, sensitive},
    stream::Call,
    *,
};
use std::{
    io::{BufRead, Read},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

static TOOLS: LazyLock<Vec<V>> =
    LazyLock::new(|| serde_json::from_str(include_str!("typed.json")).unwrap());
const LIMIT: usize = 24_000;

pub fn schema(mode: Mode) -> impl Iterator<Item = &'static V> {
    TOOLS
        .iter()
        .filter(move |t| policy::permit(mode, s(&t["name"]), false).is_ok())
}
pub fn known(name: &str) -> bool {
    TOOLS.iter().any(|t| t["name"] == name)
}
pub struct Job {
    pub part: V,
    pub free: bool,
    /// Nothing outside the project is touched.
    pub inside: bool,
    pub act: Act,
}
pub enum Act {
    Read(PathBuf),
    History,
    Drop,
    Todo,
    Ask,
    Plan,
    Edit(Box<edits::Edit>),
}
fn number(args: &V, key: &str, default: u64, max: u64) -> usize {
    args[key].as_u64().unwrap_or(default).clamp(1, max) as usize
}
pub(crate) fn line(name: &str, args: &V, shown: &str) -> String {
    let mut out = name.to_owned();
    for k in ["pattern", "query"] {
        if !s(&args[k]).is_empty() {
            out += &format!(" {:?}", s(&args[k]))
        }
    }
    if let Some(steps) = args["steps"].as_array() {
        out += &format!(" {}", steps.len())
    }
    if !shown.is_empty() {
        out += &format!(" {shown}")
    }
    if name == "read_file" {
        let from = number(args, "offset", 1, u64::MAX);
        out += &format!(
            ":{from}-{}",
            from.saturating_add(number(args, "limit", 400, 2000)) - 1
        )
    }
    if args["staged"] == true {
        out += " --staged"
    }
    out
}
impl Job {
    pub fn plan(call: &Call, step: u64, scope: &Scope) -> Result<Self, tools::Outcome> {
        let bad = |e: String| (e, true);
        let args = &call.args;
        let mut part = json!({"type":"tool","id":token(),"call":call.id,"step":step,"root":false,"name":call.name,"args":args,"why":s(&args["why"]),"state":"ask","output":""});
        let kind = effect(&call.name);
        if matches!(kind, Some(Effect::Talk | Effect::Plan)) || call.name == "history_search" {
            let act = match call.name.as_str() {
                "todo" => {
                    ask::todo(args).map_err(bad)?;
                    Act::Todo
                }
                "ask_user" => {
                    part["args"] = ask::questions(args).map_err(bad)?;
                    part["state"] = json!("question");
                    part["told"] = json!("The user has not answered this.");
                    Act::Ask
                }
                "propose_plan" | "propose_exit_plan" => {
                    let mut proposal = args.clone();
                    if call.name == "propose_exit_plan" {
                        if !args["plan"].is_object()
                            || s(&args["rationale"]).trim().is_empty()
                            || s(&args["next"]).trim().is_empty()
                        {
                            return Err(bad(
                                "Show a plan, rationale and intended next action.".into()
                            ));
                        }
                        proposal = args["plan"].clone();
                        for k in ["rationale", "next"] {
                            proposal[k] = args[k].clone();
                        }
                        part["name"] = json!("propose_plan");
                    }
                    part["args"] = ask::plan(&proposal).map_err(bad)?;
                    part["state"] = json!("question");
                    part["told"] = json!("The user has not decided about this plan.");
                    Act::Plan
                }
                "context_drop" => Act::Drop,
                _ => Act::History,
            };
            part["command"] = json!(line(&call.name, args, ""));
            return Ok(Self {
                part,
                free: true,
                inside: true,
                act,
            });
        }
        let raw = s(&args["path"]);
        let place = scope
            .place(if raw.is_empty() { "." } else { raw })
            .map_err(bad)?;
        part["command"] = json!(line(&call.name, args, &place.shown));
        let guarded = sensitive(&place.path);
        if kind == Some(Effect::Write) {
            if guarded {
                return Err(bad("Refused: this file may hold keys. A copy for undo would keep them. Ask the user to change it.".into()));
            }
            let edit = edits::Edit::plan(&call.name, args, &place.path).map_err(bad)?;
            part["diff"] = json!(edit.diff);
            part["change"] = json!({"path":place.path,"shown":place.shown,"added":edit.added,"removed":edit.removed,"new":!edit.existed,"outside":!place.inside});
            // The content is in the diff: do not keep it twice.
            for k in ["content", "old", "new", "patch"] {
                if s(&args[k]).len() > 2000 {
                    part["args"][k] = json!(format!("({} bytes, see the diff)", s(&args[k]).len()))
                }
            }
            return Ok(Self {
                part,
                free: false,
                inside: place.inside,
                act: Act::Edit(Box::new(edit)),
            });
        }
        if !place.path.exists() {
            return Err(bad(format!("There is no {}.", place.shown)));
        }
        if part["why"] == "" {
            part["why"] = json!(match call.name.as_str() {
                "read_file" => "read a file",
                "list_directory" => "look into a folder",
                "search_files" => "find files",
                "grep" => "search in files",
                _ => "look at the repository",
            })
        }
        // Why it is asked for, and whether a yes for the whole chat counts for it.
        if guarded {
            part["reach"] = json!("keys")
        } else if !place.inside {
            part["reach"] = json!("outside")
        }
        Ok(Self {
            part,
            free: place.inside && !guarded,
            inside: place.inside,
            act: Act::Read(place.path),
        })
    }
}
fn clip(mut text: String, hint: &str) -> String {
    if text.len() > LIMIT {
        let mut n = LIMIT;
        while !text.is_char_boundary(n) {
            n -= 1
        }
        text.truncate(n);
        text += &format!("\n[cut here: {hint}]")
    }
    text
}
fn walk(path: &Path, glob: &str) -> Result<ignore::Walk, String> {
    let mut w = ignore::WalkBuilder::new(path);
    w.follow_links(false)
        .max_filesize(Some(4_000_000))
        .require_git(false);
    if !glob.is_empty() {
        let mut o = ignore::overrides::OverrideBuilder::new(path);
        // An override that starts with ! would hide files instead of choosing them.
        o.add(glob.trim_start_matches('!'))
            .map_err(|_| "This is not a valid pattern.")?;
        w.overrides(o.build().map_err(|_| "This is not a valid pattern.")?);
    }
    Ok(w.build())
}
pub fn read(name: &str, args: &V, path: &Path) -> Result<String, String> {
    let io = |_| "It could not be read.".to_owned();
    match name {
        "read_file" => {
            let file = std::fs::File::open(path).map_err(io)?;
            if !file.metadata().map_err(io)?.is_file() {
                return Err("This is not a file.".into());
            }
            let from = number(args, "offset", 1, u64::MAX);
            let limit = number(args, "limit", 400, 2000);
            let mut lines = std::io::BufReader::new(file);
            let mut out = String::new();
            let (mut n, mut size, mut more) = (0, 0, false);
            loop {
                let mut buf = vec![];
                // One endless line must not fill the memory.
                let got = lines
                    .by_ref()
                    .take(1_000_000)
                    .read_until(b'\n', &mut buf)
                    .map_err(io)?;
                if got == 0 {
                    break;
                }
                if buf.contains(&0) {
                    return Err("This is a binary file.".into());
                }
                n += 1;
                size += got;
                if n < from {
                    if size > 50_000_000 {
                        return Err("The file is too large to look that far into.".into());
                    }
                    continue;
                }
                if n >= from + limit || out.len() > LIMIT {
                    more = true;
                    break;
                }
                let text = String::from_utf8_lossy(&buf);
                let text = text.trim_end_matches(['\n', '\r']);
                let short: String = text.chars().take(1000).collect();
                out += &format!(
                    "{n:>5}  {short}{}\n",
                    if short.len() < text.len() {
                        " [...]"
                    } else {
                        ""
                    }
                );
            }
            if out.is_empty() {
                return Ok(format!("(nothing there, the file has {n} lines)"));
            }
            if more {
                out += &format!("[more follows, go on with offset {n}]")
            }
            Ok(out)
        }
        "list_directory" => {
            let mut rows: Vec<_> = std::fs::read_dir(path)
                .map_err(io)?
                .filter_map(Result::ok)
                .map(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    match e.metadata() {
                        Ok(m) if m.is_dir() => format!("{name}/"),
                        Ok(m) if m.is_symlink() => format!("{name} (link)"),
                        Ok(m) => format!("{name}  {} bytes", m.len()),
                        Err(_) => name,
                    }
                })
                .collect();
            rows.sort();
            Ok(clip(
                if rows.is_empty() {
                    "(empty)".into()
                } else {
                    rows.join("\n")
                },
                "use search_files with a pattern",
            ))
        }
        "search_files" => {
            let mut rows = vec![];
            for e in walk(path, s(&args["pattern"]))?.filter_map(Result::ok) {
                if e.file_type().is_some_and(|t| t.is_file()) {
                    rows.push(
                        e.path()
                            .strip_prefix(path)
                            .unwrap_or(e.path())
                            .display()
                            .to_string(),
                    )
                }
                if rows.len() >= 500 {
                    rows.push("[more exist: use a narrower pattern]".into());
                    break;
                }
            }
            Ok(if rows.is_empty() {
                "(no such files)".into()
            } else {
                clip(rows.join("\n"), "use a narrower pattern")
            })
        }
        "grep" => {
            let re = regex::RegexBuilder::new(s(&args["pattern"]))
                .size_limit(4_000_000)
                .build()
                .map_err(|_| "This is not a valid regular expression.")?;
            let started = std::time::Instant::now();
            let (mut out, mut hits) = (String::new(), 0);
            'files: for e in walk(path, s(&args["glob"]))?.filter_map(Result::ok) {
                if started.elapsed() > Duration::from_secs(20) {
                    out += "[stopped after 20 seconds: search a smaller folder]";
                    break;
                }
                // A key file never gets into a search by accident.
                if !e.file_type().is_some_and(|t| t.is_file())
                    || sensitive(e.path()) && e.path() != path
                {
                    continue;
                }
                let Ok(data) = std::fs::read(e.path()) else {
                    continue;
                };
                if data[..data.len().min(4096)].contains(&0) {
                    continue;
                }
                let name = e
                    .path()
                    .strip_prefix(path)
                    .unwrap_or(e.path())
                    .display()
                    .to_string();
                for (n, text) in String::from_utf8_lossy(&data).lines().enumerate() {
                    if re.is_match(text) {
                        hits += 1;
                        out += &format!(
                            "{name}:{}: {}\n",
                            n + 1,
                            text.trim().chars().take(300).collect::<String>()
                        );
                        if hits >= 200 || out.len() > LIMIT {
                            out += "[more exist: use a narrower pattern]";
                            break 'files;
                        }
                    }
                }
            }
            Ok(if out.is_empty() {
                "(nothing found)".into()
            } else {
                out
            })
        }
        "git_status" | "git_diff" => git(name, args, path),
        _ => Err("There is no such tool.".into()),
    }
}
fn git(name: &str, args: &V, path: &Path) -> Result<String, String> {
    let dir = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let mut cmd = std::process::Command::new("git");
    // A repository can name programs in its own config. None of them may start here.
    cmd.args(["--no-optional-locks", "--no-pager"])
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "diff.external=",
            "-C",
        ])
        .arg(dir)
        .env("GIT_TERMINAL_PROMPT", "0");
    if name == "git_status" {
        cmd.args([
            "status",
            "--porcelain=v1",
            "--branch",
            "--untracked-files=normal",
            "--ignore-submodules=all",
        ]);
    } else {
        cmd.args([
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--ignore-submodules=all",
        ]);
        if args["staged"] == true {
            cmd.arg("--staged");
        }
    }
    if !s(&args["path"]).is_empty() {
        cmd.arg("--").arg(path);
    }
    let out = argonaut_platform::limit::output(&mut cmd, None, std::time::Duration::from_secs(20))
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::TimedOut => "git took too long.",
            _ => "git could not start.",
        })?;
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        return Err(format!("git: {}", text.lines().next().unwrap_or("failed")));
    }
    let text = String::from_utf8_lossy(&out.stdout).trim_end().to_owned();
    Ok(if text.is_empty() {
        "(no changes)".into()
    } else {
        clip(text, "name a path to see less")
    })
}
/// Only this chat: another one is never searched for the model.
pub fn history<'a>(messages: impl IntoIterator<Item = &'a V>, query: &str) -> String {
    let query = query.trim();
    let mut out = String::new();
    let words: Vec<_> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if words.is_empty() {
        return "(say what to look for)".into();
    }
    for m in messages {
        let mut rows = vec![(s(&m["id"]), "message", s(&m["text"]), true)];
        for p in list(&m["parts"]) {
            match s(&p["type"]) {
                "text" => rows.push((s(&m["id"]), "answer", s(&p["text"]), true)),
                // what an earlier search has found is not found a second time
                "tool" => rows.push((
                    s(&p["id"]),
                    "step",
                    s(&p["told"]),
                    p["name"] != "history_search",
                )),
                _ => {}
            }
        }
        for (id, kind, text, open) in rows {
            if id == query {
                out += &format!("{kind} {id}:\n{text}\n\n");
                continue;
            }
            let low = text.to_lowercase();
            if open && words.iter().all(|w| low.contains(w.as_str())) {
                // Lower case can change the length: count characters, not bytes.
                let at = low
                    .find(&words[0])
                    .map(|b| low[..b].chars().count())
                    .unwrap_or(0);
                let bit: String = text
                    .chars()
                    .skip(at.saturating_sub(300))
                    .take(1200)
                    .collect();
                out += &format!("{kind} {id}: [...]{bit}[...]\n\n")
            }
        }
    }
    if out.is_empty() {
        "(nothing found in this chat)".into()
    } else {
        clip(out, "use the id of one step")
    }
}
