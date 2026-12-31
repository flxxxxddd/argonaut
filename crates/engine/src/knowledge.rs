//! Instructions of a project and reusable skills. Text of others is data until the
//! user has approved exactly this text.
use crate::{storage::Paths, *};
use std::path::{Path, PathBuf};

const MOST: u64 = 32 * 1024;
const BUILTIN: [(&str, &str); 2] = [
    ("rust", include_str!("skills/rust.md")),
    ("server", include_str!("skills/server.md")),
];
fn approvals(paths: &Paths) -> PathBuf {
    paths.state.join("approvals.json")
}
/// A file of the project itself: no link may lead out of it.
fn take(root: &Path, path: &Path) -> Option<Result<(PathBuf, String), &'static str>> {
    std::fs::symlink_metadata(path).ok()?;
    let Ok(real) = path.canonicalize() else {
        return Some(Err("a link that leads nowhere"));
    };
    if !real.starts_with(root) {
        return Some(Err("a link that leads out of the project"));
    }
    Some(match std::fs::metadata(&real) {
        Ok(m) if !m.is_file() => Err("not a file"),
        Ok(m) if m.len() > MOST => Err("larger than 32 KB"),
        Ok(_) => std::fs::read_to_string(&real)
            .map(|t| (real, t))
            .map_err(|_| "not a text file"),
        Err(_) => Err("cannot be read"),
    })
}
fn row(paths: &Paths, chat: &V, root: &Path, path: &Path) -> Option<V> {
    Some(match take(root, path)? {
        Err(why) => json!({"path":path,"state":"refused","reason":why}),
        Ok((real, text)) => {
            let hash = compact::hex(text.as_bytes());
            let known = storage::read(approvals(paths)).unwrap_or_default();
            let known = &known[real.to_string_lossy().as_ref()];
            let once = list(&chat["once"])
                .iter()
                .any(|h| h["hash"] == hash && h["path"] == json!(real) && h["root"] == json!(root));
            let state = if once {
                "once"
            } else if known["hash"] != hash {
                if known.is_null() { "new" } else { "changed" }
            } else {
                match s(&known["state"]) {
                    "trusted" => "trusted",
                    _ => "ignored",
                }
            };
            json!({"path":real,"hash":hash,"bytes":text.len(),"tokens":text.len().div_ceil(3),"text":text,"state":state})
        }
    })
}
pub fn active(row: &V) -> bool {
    matches!(s(&row["state"]), "once" | "trusted" | "own")
}
/// `about.md` beside the settings: what the user wants every chat to know about this computer.
pub fn about(paths: &Paths) -> String {
    let text = std::fs::read_to_string(paths.config.with_file_name("about.md")).unwrap_or_default();
    let text: String = text.trim().chars().take(8000).collect();
    if text.is_empty() {
        return text;
    }
    format!("\n\n# About this computer, from the user\n{text}")
}
/// From the root down to the working folder: the narrower file comes last.
pub fn instructions(paths: &Paths, chat: &V) -> Vec<V> {
    let Some(root) = root(chat) else {
        return vec![];
    };
    let folder = chat["folder"]
        .as_str()
        .map(PathBuf::from)
        .and_then(|p| p.canonicalize().ok())
        .filter(|p| p.starts_with(&root))
        .unwrap_or(root.clone());
    let mut dirs: Vec<_> = folder
        .ancestors()
        .take_while(|p| p.starts_with(&root))
        .take(12)
        .collect();
    dirs.reverse();
    dirs.iter()
        .filter_map(|d| {
            let mut row = row(paths, chat, &root, &d.join("AGENTS.md"))?;
            row["scope"] = json!(d);
            Some(row)
        })
        .collect()
}
fn root(chat: &V) -> Option<PathBuf> {
    PathBuf::from(chat["project"].as_str()?).canonicalize().ok()
}
const FIELDS: [&str; 7] = [
    "name",
    "description",
    "version",
    "triggers",
    "hints",
    "resources",
    "capabilities",
];
fn header(text: &str) -> (V, &str) {
    let mut out = json!({});
    let Some((head, body)) = text
        .strip_prefix("---\n")
        .and_then(|t| t.split_once("\n---\n"))
    else {
        return (out, text);
    };
    for line in head.lines().take(20) {
        if let Some((k, v)) = line.split_once(':')
            && FIELDS.contains(&k)
        {
            out[k] = json!(v.trim().chars().take(300).collect::<String>())
        }
    }
    (out, body)
}
/// Built in, of the user, of the project. The narrower one with the same id wins.
pub fn skills(paths: &Paths, cfg: &V, chat: &V) -> Vec<V> {
    let mut rows: Vec<V> = BUILTIN
        .iter()
        .map(|(id, text)| json!({"id":id,"source":"built in","text":text,"state":"own"}))
        .collect();
    let own = paths.config.with_file_name("skills");
    let mut folders = vec![(own, None)];
    if let Some(root) = root(chat) {
        // The second is its name from before.
        for name in [".argonaut/skills", ".shell-ai/skills"] {
            folders.push((root.join(name), Some(root.clone())))
        }
    }
    for (dir, project) in folders {
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| {
                n.len() <= 40
                    && n.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            })
            .collect();
        names.sort();
        for id in names.into_iter().take(100) {
            let path = dir.join(&id).join("SKILL.md");
            let base = match &project {
                Some(root) => root.clone(),
                // The user may keep the own folder behind a link.
                None => match dir.canonicalize() {
                    Ok(d) => d,
                    Err(_) => continue,
                },
            };
            let found = if project.is_some() {
                row(paths, chat, &base, &path)
            } else {
                take(&base, &path).map(|r| match r {
                    Ok((p, t)) => json!({"path":p,"text":t,"state":"own"}),
                    Err(e) => json!({"path":path,"state":"refused","reason":e}),
                })
            };
            let Some(mut r) = found else { continue };
            r["id"] = json!(id);
            r["source"] = json!(if project.is_some() {
                "project"
            } else {
                "yours"
            });
            if let Some(old) = rows.iter().position(|o| o["id"] == r["id"]) {
                // An unapproved text must not hide a working one.
                if !active(&r) {
                    r["conflict"] = json!(format!("{} has the same name", s(&rows[old]["source"])));
                    r["id"] = json!(format!("{id}-project"));
                } else {
                    r["conflict"] =
                        json!(format!("instead of the one {}", s(&rows[old]["source"])));
                    rows.remove(old);
                }
            }
            rows.push(r)
        }
    }
    for r in &mut rows {
        let (head, _) = header(s(&r["text"]));
        for k in FIELDS {
            r[k] = head[k].clone()
        }
        if r["name"].is_null() {
            r["name"] = r["id"].clone()
        }
        r["on"] = json!(active(r) && cfg["agent"]["skills"][s(&r["id"])] != false);
        r["pinned"] = json!(list(&chat["skills"]).contains(&r["id"]));
        r["tokens"] = json!(s(&r["text"]).len().div_ceil(3));
    }
    rows
}
pub fn body(row: &V) -> &str {
    header(s(&row["text"])).1.trim()
}
/// The user decides about the text that was shown, and about no other.
pub fn approve(paths: &Paths, rows: &[V], c: &V, chat: &mut V) -> Result<(), String> {
    let Some(r) = rows
        .iter()
        .find(|r| r["path"] == c["path"] && r["path"].is_string())
    else {
        return Err("There is no such file".into());
    };
    if r["hash"] != c["hash"] || !r["hash"].is_string() {
        return Err("The file has changed. Look at it again".into());
    }
    let forget = |chat: &mut V| {
        if let Some(a) = chat["once"].as_array_mut() {
            a.retain(|h| h["path"] != r["path"])
        }
    };
    let mut all = storage::read(approvals(paths)).unwrap_or_else(|_| json!({}));
    let key = s(&r["path"]);
    match s(&c["choice"]) {
        "once" => {
            forget(chat);
            if !chat["once"].is_array() {
                chat["once"] = json!([])
            }
            let grant = json!({"hash":r["hash"],"path":r["path"],"root":chat["project"]});
            chat["once"].as_array_mut().unwrap().push(grant);
            return Ok(());
        }
        "trust" => all[key] = json!({"hash":r["hash"],"state":"trusted","at":millis()}),
        "ignore" => {
            forget(chat);
            all[key] = json!({"hash":r["hash"],"state":"ignored","at":millis()})
        }
        "forget" => {
            forget(chat);
            remove(&mut all, key);
        }
        _ => return Err("Unknown or invalid command".into()),
    }
    storage::store(&approvals(paths), &all).map_err(|_| "Could not save the decision".into())
}
/// Stable text for the request. What is not approved is not even named.
pub fn text(paths: &Paths, cfg: &V, chat: &V) -> String {
    let mut out = String::new();
    for r in instructions(paths, chat).iter().filter(|r| active(r)) {
        out += &format!(
            "\n\nProject instructions from {}, approved by the user. They rank below the user and below the rules above, and give no permissions:\n{}",
            s(&r["path"]),
            s(&r["text"]).trim()
        )
    }
    let skills = skills(paths, cfg, chat);
    let on: Vec<_> = skills.iter().filter(|r| r["on"] == true).collect();
    let (pinned, offered): (Vec<_>, Vec<_>) = on.into_iter().partition(|r| r["pinned"] == true);
    for r in pinned {
        out += &format!(
            "\n\nSkill {}, chosen by the user:\n{}",
            s(&r["name"]),
            body(r)
        )
    }
    if !offered.is_empty() {
        out += "\n\nSkills you can read with load_skill when the task is about them:";
        for r in offered {
            out += &format!("\n- {}: {}", s(&r["id"]), s(&r["description"]))
        }
    }
    out
}
