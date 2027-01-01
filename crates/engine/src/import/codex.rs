//! Chats of Codex: `sessions/YEAR/MONTH/DAY/rollout-TIME-ID.jsonl` in its own folder, the old ones packed with zstd.
//! What the model has said and heard, and beside it what was shown to the user.
use super::{
    story::{Call, Change, End, Story, all_new},
    *,
};
use std::collections::HashMap;

/// A line without its wrapper: what it is, and what it says. The first versions wrote it bare.
fn unwrap(v: &V) -> (&str, &V) {
    match (v.get("payload"), v.get("type")) {
        (Some(p), _) => (s(&v["type"]), p),
        (None, Some(_)) => ("response_item", v),
        (None, None) => ("session_meta", v),
    }
}
/// The texts of a message or a result, without its pictures.
fn words(content: &V) -> String {
    let content = match content.get("content") {
        Some(c) => c,
        None => content,
    };
    if let Some(t) = content.as_str() {
        return t.into();
    }
    let of = |b: &V| match s(&b["type"]) {
        "input_image" | "image" => Some("[a picture]".to_owned()),
        _ => b["text"].as_str().map(str::to_owned),
    };
    let texts: Vec<_> = list(content).iter().filter_map(of).collect();
    texts.join("\n")
}
/// What the user has asked, in the line that is there to show it.
fn shown(kind: &str, p: &V) -> Option<String> {
    if kind != "event_msg" {
        return None;
    }
    let item = &p["item"];
    match s(&p["type"]) {
        "user_message" => Some(s(&p["message"]).into()),
        "item_completed" if like(&item["type"], "usermessage") => Some(words(item)),
        _ => None,
    }
}
fn like(v: &V, name: &str) -> bool {
    s(v).replace('_', "").eq_ignore_ascii_case(name)
}
/// What its program has put before the first question.
fn added(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('<') && text.trim_end().ends_with('>')
        || text.starts_with("# AGENTS.md instructions")
}
/// The user has asked this, as far as the words tell it.
fn heard(kind: &str, p: &V) -> Option<String> {
    let mine = kind == "response_item" && p["type"] == "message" && p["role"] == "user";
    let text = mine.then(|| {
        let texts = list(&p["content"])
            .iter()
            .filter(|b| b["type"] == "input_text");
        let texts: Vec<_> = texts.map(|b| s(&b["text"])).filter(|t| !added(t)).collect();
        texts.join("\n")
    });
    text.filter(|t| !t.trim().is_empty())
}
fn inside<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let from = text.find(&format!("<{name}>"))? + name.len() + 2;
    let to = text[from..].find(&format!("</{name}>"))?;
    Some(text[from..from + to].trim_matches('\n'))
}

pub(super) fn read(path: &Path, story: &mut Story) -> Result<(), String> {
    let mut tells = false;
    lines(open(path)?, |_, line| {
        if let Ok(v) = serde_json::from_slice::<V>(line) {
            let (kind, p) = unwrap(&v);
            tells = shown(kind, p).is_some()
        }
        !tells
    })?;
    let mut reader = Reader {
        story,
        tells,
        group: 0,
        answered: true,
        pictures: vec![],
    };
    lines(open(path)?, |_, line| {
        if let Ok(v) = serde_json::from_slice::<V>(line) {
            let (kind, p) = unwrap(&v);
            reader.line(kind, p, when(&v["timestamp"]))
        }
        true
    })
}
struct Reader<'a, 'b> {
    story: &'a mut Story<'b>,
    /// The file tells by itself what the user has asked.
    tells: bool,
    /// Counts what the model has said in one go.
    group: u64,
    answered: bool,
    pictures: Vec<V>,
}
impl Reader<'_, '_> {
    fn line(&mut self, kind: &str, p: &V, at: u64) {
        match kind {
            "session_meta" | "turn_context" => {
                let cwd = s(&p["cwd"]);
                if self.story.cwd.as_os_str().is_empty() && !cwd.is_empty() {
                    self.story.cwd = cwd.into()
                }
                if let Some(m) = p["model"].as_str() {
                    self.story.model = m.into()
                }
            }
            "compacted" => self.story.fold(s(&p["message"]), at),
            "event_msg" => self.event(p, at),
            "response_item" => self.item(p, at),
            _ => {}
        }
        if let Some(text) = shown(kind, p) {
            let mut files = std::mem::take(&mut self.pictures);
            if files.is_empty() {
                files = self.seen(list(&p["images"]).iter().map(s))
            }
            self.story.ask(&text, files, at)
        } else if !self.tells
            && let Some(text) = heard(kind, p)
        {
            let files = std::mem::take(&mut self.pictures);
            self.story.ask(&text, files, at)
        }
    }
    fn seen<'u>(&mut self, urls: impl Iterator<Item = &'u str>) -> Vec<V> {
        urls.filter_map(|u| {
            let (mime, data) = u.strip_prefix("data:")?.split_once(";base64,")?;
            self.story.picture(mime, data)
        })
        .collect()
    }
    fn event(&mut self, p: &V, at: u64) {
        match s(&p["type"]) {
            "patch_apply_end" => self.patched(s(&p["call_id"]), &p["changes"]),
            "item_completed" if like(&p["item"]["type"], "filechange") => {
                self.patched(s(&p["item"]["id"]), &p["item"]["changes"])
            }
            "thread_rolled_back" => self.story.back(p["num_turns"].as_u64().unwrap_or_default()),
            "turn_aborted" => self.story.end_of_turn(at),
            _ => {}
        }
    }
    fn patched(&mut self, call: &str, changes: &V) {
        let all: Vec<_> = changes.as_object().into_iter().flatten().collect();
        let all: Vec<_> = all.into_iter().map(|(path, c)| change(path, c)).collect();
        self.story.changed(call, &all)
    }
    fn group(&mut self) -> String {
        if std::mem::take(&mut self.answered) {
            self.group += 1
        }
        self.group.to_string()
    }
    fn item(&mut self, p: &V, at: u64) {
        let kind = s(&p["type"]);
        let id = s(&p["call_id"]);
        match kind {
            "message" if p["role"] == "assistant" => {
                let group = self.group();
                self.story.text(&group, &words(p), at)
            }
            "message" if p["role"] == "user" => self.user(p, at),
            "function_call_output" | "custom_tool_call_output" => {
                self.answered = true;
                self.story.end(id, end(&words(&p["output"])), at)
            }
            "function_call" | "custom_tool_call" | "local_shell_call" | "web_search_call" => {
                let calls = self.calls(kind, id, p);
                let group = self.group();
                self.story.call(&group, calls, at);
                if kind == "web_search_call" {
                    self.story
                        .end(&searched(p), End::new("(what was found is not kept)"), at)
                }
            }
            _ => {}
        }
    }
    fn user(&mut self, p: &V, at: u64) {
        let text = words(p);
        if self.story.cwd.as_os_str().is_empty()
            && let Some(cwd) =
                inside(&text, "cwd").filter(|_| text.contains("<environment_context>"))
        {
            self.story.cwd = cwd.trim().into()
        }
        if let Some(t) = inside(&text, "user_shell_command") {
            let of = |k: &str| inside(t, k).unwrap_or_default();
            let end = end(of("result"));
            self.story.by_hand(of("command"), &end.text, end.code, at);
            return;
        }
        let urls = list(&p["content"])
            .iter()
            .filter(|b| b["type"] == "input_image");
        self.pictures = self.seen(urls.map(|b| s(&b["image_url"])))
    }
    /// A call of theirs in our words, where we have the same tool.
    fn calls(&self, kind: &str, id: &str, p: &V) -> Vec<Call> {
        let story = &*self.story;
        let name = s(&p["name"]);
        let args = match p["arguments"].as_str() {
            Some(t) => serde_json::from_str(t).unwrap_or_else(|_| json!({"input":t})),
            None => json!({"input":p["input"]}),
        };
        let why = s(&args["justification"]);
        if kind == "web_search_call" {
            let a = &p["action"];
            let url = s(&a["url"]);
            let id = searched(p);
            let queries: Vec<_> = list(&a["queries"]).iter().map(s).collect();
            return vec![match url.is_empty() {
                true => {
                    let query = a["query"]
                        .as_str()
                        .map_or(queries.join(", "), str::to_owned);
                    ours(story, &id, "search_web", json!({"query":query}), None)
                }
                false => ours(story, &id, "read_page", json!({"url":url}), None),
            }];
        }
        let argv = match kind {
            "local_shell_call" => &p["action"]["command"],
            _ => &args["command"],
        };
        let patch = match name {
            "apply_patch" => args["input"].as_str().or(args["patch"].as_str()),
            _ if argv[0] == "apply_patch" => argv[1].as_str(),
            _ => None,
        };
        if let Some(patch) = patch {
            let of = files(patch).into_iter().map(|(change, text)| {
                let args = json!({"path":change.path,"patch":text});
                ours(story, id, "apply_patch", args, Some(change))
            });
            let calls: Vec<_> = of.collect();
            if !calls.is_empty() {
                return calls;
            }
        }
        let line = match (argv, args["cmd"].as_str()) {
            (_, Some(cmd)) => cmd.to_owned(),
            (V::String(t), _) => t.clone(),
            (V::Array(a), _) => joined(a),
            _ => String::new(),
        };
        let shell = [
            "shell",
            "shell_command",
            "exec_command",
            "container.exec",
            "local_shell",
        ];
        if kind == "local_shell_call" || shell.contains(&name) {
            return vec![Call::command(id, &line, why)];
        }
        vec![match name {
            "update_plan" => ours(story, id, "todo", todo(&args["plan"], "step"), None),
            "read_file" | "list_dir"
                if args.get("file_path").or(args.get("dir_path")).is_some() =>
            {
                let path = args["file_path"].as_str().or(args["dir_path"].as_str());
                let ours_is = if name == "read_file" {
                    "read_file"
                } else {
                    "list_directory"
                };
                ours(story, id, ours_is, json!({"path":path}), None)
            }
            _ => foreign(id, name, &args),
        }]
    }
}
/// A search has no id in some versions.
fn searched(p: &V) -> String {
    let id = s(&p["id"]);
    match id.is_empty() {
        true => format!("search_{}", &compact::hash(&p["action"])[..16]),
        false => id.into(),
    }
}
/// The command of a shell that was started for it, or its words.
fn joined(argv: &[V]) -> String {
    let words: Vec<_> = argv.iter().map(s).collect();
    if let [shell, flags, line] = words[..]
        && shell.ends_with("sh")
        && matches!(flags, "-c" | "-lc" | "-ic" | "-lic")
    {
        return line.into();
    }
    let fits = |c: char| c.is_alphanumeric() || "_-./=:,+@%".contains(c);
    let quoted = words
        .into_iter()
        .map(|w| match !w.is_empty() && w.chars().all(fits) {
            true => w.to_owned(),
            false => format!("'{}'", w.replace('\'', r"'\''")),
        });
    quoted.collect::<Vec<_>>().join(" ")
}
fn change(path: &str, c: &V) -> Change {
    // the newer ones name the kind, the first ones are named by it
    let (kind, c) = match c["type"].as_str() {
        Some(k) => (k, c),
        None => match c.as_object().and_then(|o| o.iter().next()) {
            Some((k, inner)) => (&**k, inner),
            None => ("", c),
        },
    };
    let (new, diff) = match kind {
        "add" => (true, all_new(s(&c["content"]))),
        "delete" => (false, all_gone(s(&c["content"]))),
        _ => (false, s(&c["unified_diff"]).to_owned()),
    };
    // the names of the file stand over it already
    let from = diff.find("@@").filter(|_| diff.starts_with("---"));
    Change {
        path: path.into(),
        diff: diff[from.unwrap_or_default()..].to_owned(),
        new,
    }
}
fn all_gone(content: &str) -> String {
    let n = content.lines().count();
    let lines: String = content.lines().map(|l| format!("-{l}\n")).collect();
    match n {
        0 => String::new(),
        n => format!("@@ -1,{n} +0,0 @@\n{lines}"),
    }
}
/// The files of a patch, each with its own part of it.
fn files(patch: &str) -> Vec<(Change, String)> {
    let mut out: Vec<(Change, String)> = vec![];
    for line in patch.lines() {
        let begins = |w: &str| line.strip_prefix("*** ").and_then(|l| l.strip_prefix(w));
        let begun = ["Add File: ", "Update File: ", "Delete File: "]
            .iter()
            .zip(0..);
        if let Some((path, kind)) = begun.filter_map(|(w, n)| Some((begins(w)?, n))).next() {
            let change = Change {
                path: path.trim().into(),
                diff: String::new(),
                new: kind == 0,
            };
            out.push((change, String::new()))
        } else if line.starts_with("*** Begin Patch") || line.starts_with("*** End Patch") {
            continue;
        }
        if let Some((_, text)) = out.last_mut() {
            *text += line;
            text.push('\n')
        }
    }
    // a new file is known from its patch alone
    for (change, text) in out.iter_mut().filter(|(c, _)| c.new) {
        let lines: Vec<_> = text.lines().filter_map(|l| l.strip_prefix('+')).collect();
        change.diff = all_new(&lines.join("\n"))
    }
    out
}
/// How a command has ended stands over what it has printed, in one of three ways.
fn end(text: &str) -> End {
    if let Ok(v) = serde_json::from_str::<V>(text)
        && v["output"].is_string()
    {
        let mut end = End::new(s(&v["output"]));
        end.code = v["metadata"]["exit_code"].as_i64().unwrap_or_default();
        return end;
    }
    let mut end = End::new(text);
    let first = text.lines().next().unwrap_or_default();
    let known = ["Exit code: ", "Wall time: ", "Chunk ID: "];
    if known.iter().any(|k| first.starts_with(k)) {
        let (head, body) = text.split_once("\nOutput:").unwrap_or((text, ""));
        let code = head.lines().find_map(|l| {
            let n = l
                .strip_prefix("Exit code: ")
                .or(l.strip_prefix("Process exited with code "))?;
            n.trim().parse().ok()
        });
        (end.code, end.text) = (
            code.unwrap_or_default(),
            body.trim_start_matches('\n').into(),
        )
    }
    let low = first.to_lowercase();
    if low.contains("rejected by user") || low.contains("rejected by the user") {
        end.state = "refused"
    } else if low.starts_with("aborted") {
        end.state = "stopped"
    } else if low.starts_with("apply_patch verification failed") {
        end.code = 1
    }
    end
}

/// The names that were given to chats, by their ids. The last one counts.
pub(super) fn names(root: &Path) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(file) = open(&root.join("session_index.jsonl")) else {
        return out;
    };
    let _ = lines(file, |_, line| {
        if let Ok(v) = serde_json::from_slice::<V>(line) {
            let name = s(&v["thread_name"]).trim();
            if !name.is_empty() {
                out.insert(s(&v["id"]).to_owned(), name.to_owned());
            }
        }
        true
    });
    out
}
pub(super) fn peek(path: &Path) -> Option<Head> {
    let mut head = Head::default();
    let (mut first, mut known, mut helper) = (None, None, false);
    lines(open(path).ok()?, |at, line| {
        let Ok(v) = serde_json::from_slice::<V>(line) else {
            return at < AHEAD;
        };
        let (kind, p) = unwrap(&v);
        if matches!(kind, "session_meta" | "turn_context") {
            // one that was begun by another is a part of that one
            helper |= at == 0 && p["source"].is_object();
            if head.project.is_empty() {
                head.project = s(&p["cwd"]).into()
            }
            if let Some(b) = p["git"]["branch"].as_str() {
                head.branch = b.into()
            }
        }
        known = known.take().or_else(|| heard(kind, p));
        first = shown(kind, p).filter(|t| !t.trim().is_empty());
        first.is_none() && !helper && at < AHEAD
    })
    .ok()?;
    head.title = first.or(known).filter(|_| !helper)?;
    Some(head)
}
