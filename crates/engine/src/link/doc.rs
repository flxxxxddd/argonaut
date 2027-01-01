//! A chat as it travels: without what belongs to one computer only, and with paths that
//! mean something on the other one.
use crate::{storage::Paths, *};
use sha2::{Digest, Sha256};
use std::path::Path;

/// Stays here: rights, sound, a half written reply, and where the chat has come from.
const LOCAL: [&str; 5] = ["trusted", "free", "mute", "reply", "link"];
const FILES: &str = "{files}/";

/// The attachments of a message, also of what waits behind it.
fn files(m: &mut V) -> impl Iterator<Item = &mut V> {
    let mut all: Vec<&mut V> = vec![];
    if let Some(m) = m.as_object_mut() {
        for (k, v) in m.iter_mut() {
            let Some(rows) = v.as_array_mut() else {
                continue;
            };
            match k.as_str() {
                "files" => all.extend(rows),
                "queued" | "unsent" => all.extend(
                    rows.iter_mut()
                        .filter_map(|q| q["files"].as_array_mut())
                        .flatten(),
                ),
                _ => {}
            }
        }
    }
    all.into_iter()
}
fn plain(name: &str) -> bool {
    !name.is_empty() && name.len() <= 120 && !name.starts_with('.') && !name.contains(['/', '\0'])
}
/// Names of the attachments that travel beside the chat.
pub fn attached(doc: &V) -> Vec<String> {
    let mut doc = doc.clone();
    let mut all: Vec<String> = doc["messages"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .flat_map(files)
        .filter_map(|f| s(&f["path"]).strip_prefix(FILES).map(str::to_owned))
        .filter(|n| plain(n))
        .collect();
    all.sort();
    all.dedup();
    all
}
pub fn pack(chat: &V, paths: &Paths) -> V {
    let mut c = chat.clone();
    let away = remove(&mut c, "link");
    for k in LOCAL {
        remove(&mut c, k);
    }
    let own = paths.state.join("files").join(s(&c["id"]));
    for f in c["messages"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .flat_map(files)
    {
        let path = Path::new(s(&f["path"]));
        if path.parent() == Some(&own)
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
        {
            f["path"] = json!(format!("{FILES}{name}"))
        }
    }
    let project = match c["project"].as_str() {
        Some(p) => Path::new(p).strip_prefix(&paths.home).ok().map_or_else(
            || json!(p),
            |rest| json!(Path::new("~").join(rest).to_string_lossy()),
        ),
        // Its folder is not on this computer. The others still have it.
        None => away.map(|a| a["project"].clone()).unwrap_or_default(),
    };
    remove(&mut c, "project");
    if project.is_string() {
        c["project"] = project
    }
    c
}
/// None: this is no chat.
pub fn unpack(doc: &V, from: &str, here: Option<&V>, paths: &Paths) -> Option<V> {
    let mut c = doc.clone();
    let id = s(&c["id"]).to_owned();
    if !chats::valid(&id) || !c["messages"].is_array() {
        return None;
    }
    for k in LOCAL {
        remove(&mut c, k);
        if let Some(v) = here.and_then(|h| h.get(k)).filter(|_| k != "link") {
            c[k] = v.clone()
        }
    }
    let own = paths.state.join("files").join(&id);
    for f in c["messages"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .flat_map(files)
    {
        let path = s(&f["path"]).to_owned();
        match path.strip_prefix(FILES) {
            Some(name) if plain(name) => f["path"] = json!(own.join(name)),
            // Only a name for the model. What is read must be one of our copies.
            _ if f["kind"] == "other" && !path.starts_with(FILES) => {}
            _ => f["path"] = json!(""),
        }
    }
    let mut link = json!({"from":from});
    if let Some(p) = remove(&mut c, "project").as_ref().and_then(V::as_str) {
        let path = p
            .strip_prefix("~/")
            .map_or_else(|| p.into(), |rest| paths.home.join(rest));
        if path.is_absolute() && path.is_dir() {
            c["project"] = json!(path)
        } else {
            link["project"] = json!(p)
        }
    }
    c["link"] = link;
    Some(c)
}
/// The same for the same content, whatever the order of its fields.
pub fn hash(doc: &V) -> String {
    fn walk(v: &V, h: &mut Sha256) {
        match v {
            V::Object(o) => {
                let mut keys: Vec<_> = o.keys().collect();
                keys.sort();
                h.update(b"{");
                for k in keys {
                    h.update(json!(k).to_string());
                    walk(&o[k], h);
                }
                h.update(b"}")
            }
            V::Array(a) => {
                h.update(b"[");
                for v in a {
                    walk(v, h);
                    h.update(b",")
                }
                h.update(b"]")
            }
            v => h.update(v.to_string()),
        }
    }
    let mut h = Sha256::new();
    walk(doc, &mut h);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
#[derive(Debug, PartialEq)]
pub enum Join {
    Same,
    Theirs,
    Mine,
    /// Both have gone on in their own way: nothing of either may be lost.
    Both,
}
/// Whose is it now? None is a chat that was deleted, `base` the hash of what both had last.
pub fn join(mine: Option<&V>, theirs: Option<&V>, base: Option<&str>) -> Join {
    let (m, t) = match (mine, theirs) {
        (None, None) => return Join::Same,
        (None, Some(_)) => return Join::Theirs,
        // Deleted there. Only if nothing was said here since.
        (Some(m), None) if base == Some(&hash(m)) => return Join::Theirs,
        (Some(_), None) => return Join::Mine,
        (Some(m), Some(t)) => (m, t),
    };
    let (hm, ht) = (hash(m), hash(t));
    if hm == ht {
        return Join::Same;
    }
    if base == Some(&hm) {
        return Join::Theirs;
    }
    if base == Some(&ht) {
        return Join::Mine;
    }
    let (a, b) = (list(&m["messages"]), list(&t["messages"]));
    let same = a
        .iter()
        .zip(b)
        .take_while(|(a, b)| a["id"] == b["id"] && hash(a) == hash(b))
        .count();
    let newer = m["updated"].as_u64() > t["updated"].as_u64();
    match (same == a.len(), same == b.len()) {
        // Only the title, a pin or the model: the later one.
        (true, true) if newer => Join::Mine,
        (_, true) if same < a.len() => Join::Mine,
        (true, _) => Join::Theirs,
        // The same talk, only a mark on one of its messages differs.
        _ if a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a["id"] == b["id"]) => {
            if newer {
                Join::Mine
            } else {
                Join::Theirs
            }
        }
        _ => Join::Both,
    }
}
