//! Questions that are kept, each in a file of its own: `commands/NAME.md` beside the settings. Those of a project and of
//! Claude Code are found too. They are only read and shown: a question is sent by whoever sees it.
use crate::*;
use argonaut_protocol::blank;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const MOST: u64 = 32 * 1024;
const MANY: usize = 200;

/// A name that can be typed behind a slash.
pub fn named(name: &str) -> bool {
    let fits = |c: char| c.is_alphanumeric() || "-_".contains(c);
    (1..=40).contains(&name.chars().count())
        && name.starts_with(char::is_alphanumeric)
        && name.chars().all(fits)
}
fn own(config: &Path) -> PathBuf {
    config.with_file_name("commands")
}
/// What stands over the text between two lines of `---`.
fn head(text: &str) -> (Vec<(&str, &str)>, &str) {
    let parts = text.strip_prefix("---\n").and_then(|t| {
        t.split_once("\n---\n")
            .or(t.strip_suffix("\n---").map(|h| (h, "")))
    });
    let Some((head, body)) = parts else {
        return (vec![], text);
    };
    let line = |l: &'_ str| -> Option<(usize, usize)> { l.find(':').map(|i| (i, i + 1)) };
    let lines = head.lines().take(30).filter_map(|l| {
        let (a, b) = line(l)?;
        let value = l[b..].trim();
        let bare = value.strip_prefix('"').and_then(|v| v.strip_suffix('"'));
        Some((l[..a].trim(), bare.unwrap_or(value)))
    });
    (lines.collect(), body)
}
/// `$ARGUMENTS`, `$1` and its like of Claude Code are blanks here. The hint says how they are called.
fn translated(text: &str, hint: &str) -> String {
    let mut names: Vec<String> = hint
        .split(['[', ']', '<', '>', '|'])
        .map(|n| n.trim().to_owned())
        .filter(|n| blank::asked(&format!("{{{n}}}")).len() == 1)
        .collect();
    let all = match &names[..] {
        [one] => one.clone(),
        _ => "what".into(),
    };
    let mut out = text.replace("$ARGUMENTS", &format!("{{{all}}}"));
    for n in 1..=9 {
        while names.len() < n {
            names.push(format!("{}", names.len() + 1))
        }
        out = out.replace(&format!("${n}"), &format!("{{{}}}", names[n - 1]))
    }
    out
}
fn read(path: &Path, from: &str) -> Option<V> {
    let name = path.file_stem()?.to_str()?.to_lowercase();
    if path.extension()? != "md" || !named(&name) {
        return None;
    }
    let about = fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > MOST {
        return None;
    }
    let text = fs::read_to_string(path).ok()?.replace("\r\n", "\n");
    let (head, body) = head(&text);
    let of = |k: &str| head.iter().find(|h| h.0 == k).map_or("", |h| h.1);
    let body = match from {
        "yours" => body.trim().to_owned(),
        _ => translated(body.trim(), of("argument-hint")),
    };
    if body.is_empty() {
        return None;
    }
    let about: String = of("description").chars().take(300).collect();
    Some(
        json!({"name":name,"about":about,"text":body,"fresh":of("chat") == "new","from":from,"path":path}),
    )
}
/// The files of a folder, and of those in it, by their names.
fn files(dir: &Path, deep: bool) -> Vec<PathBuf> {
    let found = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut all: Vec<_> = found.map(|e| e.path()).take(4 * MANY).collect();
    all.sort();
    let (folders, mut out): (Vec<_>, Vec<_>) = all.into_iter().partition(|p| p.is_dir());
    if deep {
        out.extend(folders.iter().flat_map(|d| files(d, false)))
    }
    out
}
/// Those of the user first: of two with one name that is the one that counts.
pub fn all(config: &Path, home: &Path, project: Option<&Path>) -> Vec<V> {
    let mut places = vec![
        (own(config), "yours", None),
        (home.join(".claude/commands"), "claude", None),
    ];
    for name in [".argonaut/commands", ".claude/commands"] {
        places.extend(project.map(|p| (p.join(name), "project", Some(p))))
    }
    let mut out: Vec<V> = vec![];
    for (dir, from, root) in places {
        // nothing in a project may show what is outside of it
        let root = root.and_then(|r| r.canonicalize().ok());
        let inside = |p: &Path| match &root {
            Some(r) => p.canonicalize().is_ok_and(|p| p.starts_with(r)),
            None => true,
        };
        for path in files(&dir, true).into_iter().filter(|p| inside(p)) {
            let Some(r) = read(&path, from) else { continue };
            if out.len() < MANY && !out.iter().any(|o| o["name"] == r["name"]) {
                out.push(r)
            }
        }
    }
    out
}
/// Keeps one of the user. `was` is its name from before, empty for a new one.
pub fn save(config: &Path, was: &str, r: &V) -> Result<String, String> {
    let name = s(&r["name"]).trim().to_lowercase();
    let text = s(&r["text"]).trim();
    if !named(&name) {
        return Err("A name has letters, digits, - and _".into());
    }
    if text.is_empty() {
        return Err("There is no text in it".into());
    }
    if text.len() as u64 > MOST - 1024 {
        return Err("It is too long".into());
    }
    let dir = own(config);
    let path = dir.join(format!("{name}.md"));
    if *was != *name && path.exists() {
        return Err(format!("There is a /{name} already"));
    }
    let about: String = s(&r["about"]).lines().collect::<Vec<_>>().join(" ");
    let mut head = String::new();
    if !about.trim().is_empty() {
        head += &format!("description: {}\n", about.trim())
    }
    if r["fresh"] == true {
        head += "chat: new\n"
    }
    // a text that begins with such a line of its own would lose it
    if !head.is_empty() || text.starts_with("---\n") {
        head = format!("---\n{head}---\n")
    }
    let write = || -> io::Result<()> {
        fs::create_dir_all(&dir)?;
        let new = dir.join(format!(".{name}.new"));
        fs::write(&new, format!("{head}{text}\n"))?;
        fs::rename(new, &path)
    };
    write().map_err(|e| format!("Could not keep it: {e}"))?;
    if *was != *name && named(was) {
        let _ = fs::remove_file(dir.join(format!("{was}.md")));
    }
    Ok(name)
}
pub fn drop(config: &Path, name: &str) -> Result<(), String> {
    if !named(name) {
        return Err("There is no such command".into());
    }
    fs::remove_file(own(config).join(format!("{name}.md")))
        .map_err(|_| "There is no such command".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_claude_code_are_blanks() {
        assert_eq!(translated("fix $ARGUMENTS", "[issue]"), "fix {issue}");
        assert_eq!(translated("fix $ARGUMENTS", ""), "fix {what}");
        assert_eq!(
            translated("$1 then $2 then $3", "[pr number] [priority]"),
            "{pr number} then {priority} then {3}"
        );
    }
    #[test]
    fn a_head_says_what_it_is_for() {
        let (h, b) = head("---\ndescription: \"a b: c\"\nchat: new\n---\ntext\n---\nmore");
        assert_eq!(h, [("description", "a b: c"), ("chat", "new")]);
        assert_eq!(b, "text\n---\nmore");
        assert_eq!(head("no head"), (vec![], "no head"));
        assert_eq!(head("---\nno end"), (vec![], "---\nno end"));
    }
    #[test]
    fn a_name_can_be_typed() {
        for n in ["review", "ревью-2", "a_b"] {
            assert!(named(n), "{n}")
        }
        for n in ["", "a b", "../x", ".x", "a/b", "-a"] {
            assert!(!named(n), "{n}")
        }
    }
}
