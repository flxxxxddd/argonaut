//! Branches and exports. A branch owns its files: hard links keep them alive.
use crate::{storage::Paths, *};
use std::{fs, io, path::Path};

/// Stands behind the name of a chat until its branch has one of its own.
pub(crate) const BRANCH: &str = ", branch";

/// The files of these messages in the folder of another chat as well.
pub(crate) fn carry(paths: &Paths, from: &str, to: &str, messages: &mut [V]) -> io::Result<()> {
    let [own, dir] = [from, to].map(|id| paths.state.join("files").join(id));
    let result = (|| {
        for f in messages
            .iter_mut()
            .filter_map(|m| m.get_mut("files"))
            .flat_map(|f| f.as_array_mut().into_iter().flatten())
        {
            let path = Path::new(s(&f["path"])).to_owned();
            if path.parent() != Some(&own) || !path.exists() {
                continue;
            }
            storage::private(&dir)?;
            let new = dir.join(path.file_name().unwrap());
            if !new.exists() {
                fs::hard_link(&path, &new).or_else(|_| fs::copy(&path, &new).map(|_| ()))?
            }
            f["path"] = json!(new)
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(dir);
    }
    result
}
pub fn fork(paths: &Paths, chat: &V, at: usize) -> io::Result<V> {
    fork_as(paths, chat, at, &token())
}
pub(crate) fn fork_as(paths: &Paths, chat: &V, at: usize, id: &str) -> io::Result<V> {
    if list(&chat["messages"])[..=at].iter().any(|m| {
        list(&m["parts"])
            .iter()
            .any(|p| matches!(s(&p["state"]), "ask" | "question" | "running"))
    }) {
        return Err(io::Error::other("Decide or stop the pending action first"));
    }
    let mut messages = list(&chat["messages"])[..=at].to_vec();
    carry(paths, s(&chat["id"]), id, &mut messages)?;
    for m in &mut messages {
        for k in ["unsent", "halt", "queued", "plan_end"] {
            remove(m, k);
        }
    }
    let whole = s(&chat["title"]).trim_end_matches(BRANCH);
    let title: String = whole.chars().take(110).collect::<String>() + BRANCH;
    let mut new = json!({"id":id,"created":millis(),"updated":millis(),"title":title,"branched":messages.len(),"pinned":false,"model":chat["model"],"messages":messages,"parent":{"chat":chat["id"],"message":chat["messages"][at]["id"]}});
    // Settings of the work come along. Trust, approvals and undo copies do not.
    for k in [
        "project",
        "folder",
        "limits",
        "profileLimits",
        "compact",
        "effort",
        "tools",
        "private",
        "workers",
    ] {
        if let Some(v) = chat.get(k) {
            new[k] = v.clone()
        }
    }
    if compact::valid(list(&new["messages"]), &chat["view"]) {
        new["view"] = chat["view"].clone()
    }
    let pieces = layers::sound(list(&new["messages"]), &chat["layers"]);
    if !pieces.is_empty() {
        new["layers"] = json!({"pieces":pieces})
    }
    Ok(new)
}
/// Looks for the usual shapes of keys. It lowers a risk and proves nothing.
pub fn redact(text: &str) -> String {
    static KEYS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?i)\b(?:sk|pk|rk)-[a-z0-9_-]{12,}|\bgh[pousr]_[a-z0-9]{20,}|\bgithub_pat_\w{20,}|\bxox[abprs]-[\w-]{10,}|\bAKIA[0-9A-Z]{16}|\beyJ[\w-]{10,}\.[\w-]{10,}\.[\w-]{5,}|-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)"#).unwrap()
    });
    static PAIRS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?i)((?:api[_-]?key|token|secret|passw(?:or)?d|authorization)["']?\s*[:=]\s*(?:bearer\s+)?["']?)[^\s"']{6,}"#).unwrap()
    });
    let text = KEYS.replace_all(text, "(hidden)");
    PAIRS.replace_all(&text, "$1(hidden)").into_owned()
}
pub fn render(chat: &V, format: &str, output: bool) -> io::Result<String> {
    let text = if format == "json" {
        let messages: Vec<V> = list(&chat["messages"])
            .iter()
            .map(|m| {
                // Do not export hidden reasoning, raw captures, tool arguments, grants or opaque extension fields.
                let mut m = pick(
                    m,
                    &[
                        "id", "role", "at", "model", "mode", "text", "took", "note", "error",
                        "files", "parts",
                    ],
                );
                if let Some(parts) = m["parts"].as_array_mut() {
                    parts.retain(|p| matches!(s(&p["type"]), "text" | "tool"));
                    for p in parts {
                        let mut shown = pick(
                            p,
                            &[
                                "id", "type", "text", "name", "why", "command", "state", "code",
                            ],
                        );
                        if output && p["output"].is_string() {
                            shown["output"] = p["output"].clone();
                        }
                        *p = shown;
                    }
                }
                for f in m["files"].as_array_mut().into_iter().flatten() {
                    *f = pick(f, &["name", "kind", "size"]);
                }
                m
            })
            .collect();
        let mut data = json!({"format":"argonaut-chat","version":1,"title":chat["title"],"model":chat["model"],"created":chat["created"],"messages":messages});
        hide(&mut data);
        serde_json::to_string_pretty(&data)?
    } else {
        let mut out = format!("# {}\n", s(&chat["title"]));
        let ran = |p: &V| {
            let mut out = format!("\n````sh\n{}\n````\n{}\n", s(&p["command"]), s(&p["state"]));
            if output && !s(&p["output"]).is_empty() {
                out += &format!("\n````\n{}\n````\n", s(&p["output"]))
            }
            out
        };
        for m in list(&chat["messages"]) {
            if let Some(p) = chats::by_hand(m) {
                out += &format!("\n## Run by hand\n{}", ran(p));
                continue;
            }
            if m["role"] == "user" {
                out += &format!("\n## Question\n\n{}\n", s(&m["text"]));
                for f in list(&m["files"]) {
                    out += &format!("\n- attached: {}\n", s(&f["name"]))
                }
                continue;
            }
            out += "\n## Answer\n";
            for p in list(&m["parts"]) {
                match s(&p["type"]) {
                    "text" => out += &format!("\n{}\n", s(&p["text"])),
                    "tool" => out += &ran(p),
                    _ => {}
                }
            }
            for k in ["note", "error"] {
                if !s(&m[k]).is_empty() {
                    out += &format!("\n*{}*\n", s(&m[k]))
                }
            }
        }
        redact(&out)
    };
    Ok(text)
}
pub fn save(paths: &Paths, format: &str, text: &str) -> io::Result<std::path::PathBuf> {
    let dir = paths.state.join("exports");
    storage::private(&dir)?;
    let mut file = tempfile::Builder::new()
        .prefix("chat-")
        .suffix(if format == "json" { ".json" } else { ".md" })
        .tempfile_in(&dir)?;
    io::Write::write_all(&mut file, text.as_bytes())?;
    file.keep().map(|(_, p)| p).map_err(|e| e.error)
}
fn hide(v: &mut V) {
    match v {
        V::String(t) => *t = redact(t),
        V::Array(a) => a.iter_mut().for_each(hide),
        V::Object(o) => o.values_mut().for_each(hide),
        _ => {}
    }
}
