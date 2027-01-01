//! Chats of Claude Code: `projects/FOLDER/SESSION.jsonl` in its own folder, a line for everything that has happened.
//! The lines are a tree: what was asked again another way stays in the file beside what counts.
use super::{
    story::{Call, Change, End, Story, all_new},
    *,
};
use serde::{Deserialize, de::IgnoredAny};
use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

/// What is needed of a line to find its place in the tree.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Line {
    #[serde(rename = "type")]
    kind: String,
    uuid: Option<String>,
    parent_uuid: Option<String>,
    logical_parent_uuid: Option<String>,
    is_sidechain: bool,
    message: Option<Message>,
    attachment: Option<Kind>,
    tool_use_result: Option<IgnoredAny>,
    #[serde(rename = "sourceToolAssistantUUID")]
    source: Option<IgnoredAny>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Message {
    id: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Kind {
    #[serde(rename = "type")]
    kind: String,
}
struct Mark {
    at: u64,
    size: usize,
    id: String,
    parent: Option<String>,
    /// lines of the same answer have the same one
    message: Option<String>,
    what: What,
}
#[derive(Clone, Copy, PartialEq)]
enum What {
    Asked,
    Result,
    Said,
    /// Only a knot in the tree.
    Knot,
}

fn marks(path: &Path) -> Result<Vec<Mark>, String> {
    let mut out = vec![];
    lines(open(path)?, |at, line| {
        let Ok(l) = serde_json::from_slice::<Line>(line) else {
            return true;
        };
        let Some(id) = l.uuid.filter(|_| !l.is_sidechain) else {
            return true;
        };
        let what = match &*l.kind {
            "user" if l.tool_use_result.is_some() || l.source.is_some() => What::Result,
            "user" => What::Asked,
            "assistant" => What::Said,
            "attachment" if l.attachment.is_some_and(|a| a.kind == "queued_command") => What::Asked,
            _ => What::Knot,
        };
        out.push(Mark {
            at,
            size: line.len(),
            id,
            parent: l.parent_uuid.or(l.logical_parent_uuid),
            message: l.message.and_then(|m| m.id),
            what,
        });
        true
    })?;
    Ok(out)
}
/// The lines that lead to the newest one, in their order.
fn way(marks: &[Mark]) -> Vec<&Mark> {
    let place: HashMap<&str, usize> = marks.iter().enumerate().map(|(i, m)| (&*m.id, i)).collect();
    let mut on = vec![false; marks.len()];
    let mut next = marks.iter().rposition(|m| m.what != What::Knot);
    while let Some(i) = next.filter(|&i| !on[i]) {
        on[i] = true;
        next = marks[i].parent.as_deref().and_then(|p| {
            // a line that is not here any more: what stands before this one will be it
            place.get(p).copied().or(i.checked_sub(1))
        })
    }
    // Several calls of one answer go beside the way, and so do their results.
    let mut said: HashSet<&str> = HashSet::new();
    for (m, _) in marks
        .iter()
        .zip(&on)
        .filter(|(m, on)| **on && m.what == What::Said)
    {
        said.extend(m.message.as_deref())
    }
    let mut calls: HashSet<&str> = HashSet::new();
    for (i, m) in marks.iter().enumerate() {
        on[i] |= match m.what {
            What::Said => m.message.as_deref().is_some_and(|id| said.contains(id)),
            What::Result => m.parent.as_deref().is_some_and(|p| calls.contains(p)),
            _ => false,
        };
        if on[i] && m.what == What::Said {
            calls.insert(&m.id);
        }
    }
    let on = marks.iter().zip(on);
    on.filter(|(m, on)| *on && m.what != What::Knot)
        .map(|(m, _)| m)
        .collect()
}

/// The text between `<name>` and its end.
fn inside<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let from = text.find(&format!("<{name}>"))? + name.len() + 2;
    let to = text[from..].find(&format!("</{name}>"))?;
    Some(&text[from..from + to])
}
fn bare(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}
/// What its program has added for the model alone.
fn without_notes(text: &str) -> String {
    static NOTE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?s)\s*<system-reminder>.*?</system-reminder>").unwrap()
    });
    let text = NOTE.replace_all(text, "");
    // the first line of a file may begin with space
    text.trim_start_matches(['\r', '\n']).trim_end().to_owned()
}
/// A line of the user, for what it is.
enum Asked {
    Fold(String),
    Question(String),
    /// Something that ran beside has ended, or another agent has written.
    Told(String),
    /// A command of theirs with its own name, and what is known of it: `/review main`
    Command(String),
    /// What such a command has told the model.
    Meant(String),
    /// A command of theirs that only changes their own window, and what it has said.
    Own,
    Typed(String),
    Printed(String),
    Stopped,
    Nothing,
}
fn asked(v: &V) -> Asked {
    let queued = &v["attachment"];
    let content = match queued["type"] == "queued_command" {
        true if queued["commandMode"] != "prompt"
            && queued["commandMode"] != "task-notification" =>
        {
            return Asked::Nothing;
        }
        true => &queued["prompt"],
        false => &v["message"]["content"],
    };
    let text = match content {
        V::String(t) => t.clone(),
        _ => words(content),
    };
    if v["isCompactSummary"] == true {
        return Asked::Fold(text);
    }
    let text = without_notes(&text);
    let begins = |t: &str| text.starts_with(t);
    let from = [&v["origin"]["kind"], &queued["origin"]["kind"]];
    let person = from.iter().all(|k| matches!(s(k), "" | "human"));
    if person && (v["isMeta"] == true || queued["isMeta"] == true) {
        return match begins("<local-command-caveat>") || begins("[Image") {
            true => Asked::Nothing,
            false => Asked::Meant(text),
        };
    }
    if v["isVisibleInTranscriptOnly"] == true {
        return Asked::Nothing;
    }
    if begins("[Request interrupted by user") {
        return Asked::Stopped;
    }
    if begins("<local-command-std") {
        return Asked::Own;
    }
    if let Some(name) = inside(&text, "command-name").filter(|_| begins("<command-")) {
        let more = inside(&text, "command-args").unwrap_or_default().trim();
        let name = format!("/{}", name.trim().trim_start_matches('/'));
        return Asked::Command(format!("{name} {}", bare(more)).trim().into());
    }
    if let Some(t) = inside(&text, "bash-input").filter(|_| begins("<bash-input>")) {
        return Asked::Typed(bare(t));
    }
    if begins("<bash-std") {
        let of = |k: &str| bare(inside(&text, k).unwrap_or_default());
        let (out, bad) = (of("bash-stdout"), of("bash-stderr"));
        return Asked::Printed([out.trim_end(), bad.trim_end()].join("\n").trim().into());
    }
    match person && !begins("<task-notification>") {
        true => Asked::Question(text),
        false => Asked::Told(text),
    }
}
/// The first words of the user in a line, when it has some.
pub(super) fn question(v: &V) -> Option<String> {
    if v["type"] != "user" || v["isSidechain"] == true || v.get("toolUseResult").is_some() {
        return None;
    }
    match asked(v) {
        Asked::Question(t) if !t.is_empty() => Some(t),
        _ => None,
    }
}
/// The texts of a message or a result, without its pictures.
fn words(content: &V) -> String {
    let of = |b: &V| match s(&b["type"]) {
        "text" => Some(s(&b["text"]).to_owned()),
        "tool_reference" => Some(format!("[the tool {}]", s(&b["tool_name"]))),
        _ => None,
    };
    let texts: Vec<_> = list(content).iter().filter_map(of).collect();
    texts.join("\n")
}

pub(super) fn read(path: &Path, story: &mut Story) -> Result<(), String> {
    let marks = marks(path)?;
    let mut file = fs::File::open(path).map_err(unread)?;
    let mut command: Option<(String, Vec<String>)> = None;
    let mut typed: Option<String> = None;
    let mut seen = HashSet::new();
    for m in way(&marks) {
        let mut line = vec![0; m.size];
        file.seek(SeekFrom::Start(m.at)).map_err(unread)?;
        file.read_exact(&mut line).map_err(unread)?;
        let Ok(v) = serde_json::from_slice::<V>(&line) else {
            continue;
        };
        let at = when(&v["timestamp"]);
        if story.cwd.as_os_str().is_empty() {
            story.cwd = s(&v["cwd"]).into()
        }
        if m.what == What::Said {
            send(story, &mut command, true, at);
            said(story, &v, at);
            continue;
        }
        let content = &v["message"]["content"];
        for b in list(content).iter().filter(|b| b["type"] == "tool_result") {
            let call = s(&b["tool_use_id"]);
            if let Some(c) = change(&v["toolUseResult"]) {
                story.changed(call, &[c])
            }
            story.end(call, end(b), at)
        }
        if m.what == What::Result && list(content).iter().all(|b| b["type"] == "tool_result") {
            continue;
        }
        // one that waited in a line is there twice
        let twice = v["attachment"]["source_uuid"].as_str().unwrap_or(&m.id);
        if !seen.insert(twice.to_owned()) {
            continue;
        }
        let what = asked(&v);
        match (&what, &mut command) {
            (Asked::Meant(text), Some((_, known))) => {
                known.push(text.clone());
                continue;
            }
            (Asked::Own, _) => command = None,
            _ => send(story, &mut command, false, at),
        }
        match what {
            Asked::Fold(text) => story.fold(retold(&text), at),
            Asked::Question(text) => {
                let files = pictures(story, &v);
                story.ask(&text, files, at)
            }
            Asked::Told(text) => {
                let about = inside(&text, "summary").unwrap_or("another agent wrote");
                story.told(&text, &bare(about), at)
            }
            Asked::Command(name) => command = Some((name, vec![])),
            Asked::Typed(line) => typed = Some(line),
            Asked::Printed(text) => {
                if let Some(line) = typed.take() {
                    story.by_hand(&line, &text, 0, at)
                }
            }
            Asked::Stopped => story.stop(),
            Asked::Own | Asked::Meant(_) | Asked::Nothing => {}
        }
    }
    send(story, &mut command, false, 0);
    Ok(())
}
/// A command of theirs is a question once the model has heard of it.
fn send(story: &mut Story, command: &mut Option<(String, Vec<String>)>, heard: bool, at: u64) {
    let Some((name, known)) = command.take().filter(|c| heard || !c.1.is_empty()) else {
        return;
    };
    let label = name.split(' ').next().unwrap_or_default().to_owned();
    for text in known.iter().filter(|t| !t.is_empty()) {
        story.along(&label, text)
    }
    story.ask(&name, vec![], at)
}
/// Where their own file lies says nothing here.
fn retold(text: &str) -> &str {
    let end = text.find("\nIf you need specific details from before compaction");
    text[..end.unwrap_or(text.len())].trim()
}
fn pictures(story: &mut Story, v: &V) -> Vec<V> {
    let content = match v["attachment"]["prompt"].is_array() {
        true => &v["attachment"]["prompt"],
        false => &v["message"]["content"],
    };
    let of = list(content).iter().filter(|b| b["type"] == "image");
    of.filter_map(|b| story.picture(s(&b["source"]["media_type"]), s(&b["source"]["data"])))
        .collect()
}
fn said(story: &mut Story, v: &V, at: u64) {
    let m = &v["message"];
    // their own words about a server that did not answer
    if m["model"] == "<synthetic>" || v["isApiErrorMessage"] == true {
        return;
    }
    story.model = s(&m["model"]).into();
    let group = s(&m["id"]);
    for b in list(&m["content"]) {
        match s(&b["type"]) {
            "text" => story.text(group, s(&b["text"]), at),
            "tool_use" => {
                let call = call(story, s(&b["id"]), s(&b["name"]), &b["input"]);
                story.call(group, vec![call], at)
            }
            _ => {}
        }
    }
}
/// A call of theirs in our words, where we have the same tool.
fn call(story: &Story, id: &str, name: &str, i: &V) -> Call {
    let path = |k: &str| s(&i[k]).to_owned();
    let n = |k: &str| i[k].as_u64();
    let (name, args, file) = match name {
        "Bash" => return Call::command(id, s(&i["command"]), s(&i["description"])),
        "Read" => {
            let args = json!({"path":path("file_path"),"offset":n("offset"),"limit":n("limit")});
            ("read_file", args, "file_path")
        }
        "Edit" => {
            let args = json!({"path":path("file_path"),"old":i["old_string"],"new":i["new_string"],"all":i["replace_all"]==true});
            ("edit_file", args, "file_path")
        }
        "Write" => {
            let args = json!({"path":path("file_path"),"content":i["content"]});
            ("write_file", args, "file_path")
        }
        "MultiEdit" => {
            let args = json!({"path":path("file_path"),"patch":i["edits"].to_string()});
            ("apply_patch", args, "file_path")
        }
        "LS" => ("list_directory", json!({"path":path("path")}), "path"),
        "Glob" => {
            let args = json!({"pattern":i["pattern"],"path":path("path")});
            ("search_files", args, "path")
        }
        "Grep" => {
            let args = json!({"pattern":i["pattern"],"path":path("path"),"glob":i["glob"]});
            ("grep", args, "path")
        }
        "WebSearch" => ("search_web", json!({"query":i["query"]}), ""),
        "WebFetch" => ("read_page", json!({"url":i["url"]}), ""),
        "TodoWrite" => ("todo", todo(&i["todos"], "content"), ""),
        _ => return foreign(id, name, i),
    };
    let changes = matches!(name, "edit_file" | "write_file" | "apply_patch");
    let change = changes.then(|| Change {
        path: path(file),
        ..Change::default()
    });
    ours(story, id, name, args, change)
}
fn end(b: &V) -> End {
    let text = match &b["content"] {
        V::String(t) => without_notes(t),
        content => {
            let pictures = list(content)
                .iter()
                .filter(|b| b["type"] == "image")
                .count();
            let mut text = without_notes(&words(content));
            for _ in 0..pictures {
                text += "\n[a picture]"
            }
            text.trim_start_matches('\n').to_owned()
        }
    };
    let mut end = End::new(text);
    if b["is_error"] == true {
        let text = std::mem::take(&mut end.text);
        let text = inside(&text, "tool_use_error").unwrap_or(&text);
        let coded = text.strip_prefix("Exit code ").and_then(|t| {
            let (n, rest) = t.split_once('\n').unwrap_or((t, ""));
            Some((n.trim().parse().ok()?, rest))
        });
        if text.starts_with("The user doesn't want to") {
            end.state = "refused"
        } else if text.contains("[Request interrupted by user") {
            end.state = "stopped"
        }
        let (code, text) = coded.unwrap_or((1, text));
        (end.code, end.text) = (code, text.to_owned());
        return end;
    }
    end
}
/// How a file was changed stands beside what the model has heard.
fn change(more: &V) -> Option<Change> {
    let path = more["filePath"].as_str()?;
    let new = more["type"] == "create";
    let mut diff = hunks(more["structuredPatch"].as_array()?);
    if new && diff.is_empty() {
        diff = all_new(s(&more["content"]))
    }
    Some(Change {
        path: path.into(),
        diff,
        new,
    })
}
fn hunks(rows: &[V]) -> String {
    let mut out = String::new();
    for h in rows {
        let n = |k: &str| h[k].as_u64().unwrap_or_default();
        out += &format!(
            "@@ -{},{} +{},{} @@\n",
            n("oldStart"),
            n("oldLines"),
            n("newStart"),
            n("newLines")
        );
        for l in list(&h["lines"]) {
            out += s(l);
            out.push('\n')
        }
    }
    out
}

pub(super) fn peek(path: &Path) -> Option<Head> {
    let mut head = Head::default();
    let mut first = None;
    let mut name = [None, None, None];
    let mut look = |v: &V| {
        for (k, slot) in ["customTitle", "aiTitle", "summary"].iter().zip(&mut name) {
            if let Some(t) = v[*k].as_str().filter(|t| !t.trim().is_empty()) {
                *slot = Some(t.to_owned())
            }
        }
        if let Some(b) = v["gitBranch"].as_str() {
            head.branch = b.into()
        }
        if head.project.is_empty() && v["isSidechain"] != true {
            head.project = s(&v["cwd"]).into()
        }
    };
    let mut read = 0;
    lines(open(path).ok()?, |at, line| {
        read = at + line.len() as u64;
        if let Ok(v) = serde_json::from_slice::<V>(line) {
            look(&v);
            first = first.take().or_else(|| question(&v))
        }
        first.is_none() && read < AHEAD
    })
    .ok()?;
    let first = first?;
    // names are written again and again, the last one counts
    for line in ending(path, read).ok()?.split(|b| *b == b'\n') {
        if let Ok(v) = serde_json::from_slice::<V>(line) {
            look(&v)
        }
    }
    let [by_hand, by_model, summary] = name;
    head.title = by_hand.or(by_model).or(summary).unwrap_or(first);
    Some(head)
}
