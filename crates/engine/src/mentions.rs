//! Files that are named in a question with an `@`: which ones there are, and what of them goes along.
use crate::{policy::sensitive, *};
use argonaut_protocol::mention;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Duration, Instant, UNIX_EPOCH},
};

/// A project with more files than that is known in part.
const MOST: usize = 60_000;
/// So many are offered at once.
const SHOWN: usize = 24;
/// So much of one file goes along, and of all in one question.
const ONE: usize = 60_000;
const ALL: usize = 200_000;
const NAMED: usize = 24;

pub struct File {
    /// from the root, a folder with its `/`
    pub path: String,
    low: String,
    /// when it was written last, in seconds
    pub at: u64,
}
/// What is in a project, without what git ignores.
pub struct Listing {
    pub root: PathBuf,
    pub read: Instant,
    pub files: Vec<File>,
}
fn slashed(p: &Path) -> String {
    let all: Vec<_> = p
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    all.join("/")
}
fn written(m: &std::fs::Metadata) -> u64 {
    let at = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    at.map_or(0, |d| d.as_secs())
}
impl Listing {
    /// It may take a moment: not for the thread that answers.
    pub fn read(root: &Path) -> Self {
        let started = Instant::now();
        let mut files = vec![];
        let walk = ignore::WalkBuilder::new(root)
            .follow_links(false)
            .require_git(false)
            .build();
        for e in walk.filter_map(Result::ok) {
            if files.len() >= MOST || started.elapsed() > Duration::from_secs(4) {
                break;
            }
            let Some(mut path) = e.path().strip_prefix(root).ok().map(slashed) else {
                continue;
            };
            let Ok(meta) = e.metadata() else { continue };
            if path.is_empty() || sensitive(e.path()) {
                continue;
            }
            let folder = meta.is_dir();
            if folder {
                path.push('/')
            } else if !meta.is_file() {
                continue;
            }
            files.push(File {
                low: path.to_lowercase(),
                path,
                at: if folder { 0 } else { written(&meta) },
            })
        }
        Self {
            root: root.into(),
            read: Instant::now(),
            files,
        }
    }
    /// The best ones for these letters. Without any: what the chat works with (`near`), and what was written last.
    pub fn find(&self, near: &[String], q: &str) -> Vec<V> {
        let q = q.trim_start_matches("./").to_lowercase();
        let place = |f: &File| near.iter().position(|n| *n == f.path);
        let mut all: Vec<_> = self
            .files
            .iter()
            .filter_map(|f| {
                let place = place(f);
                let score = match q.is_empty() {
                    true if f.at == 0 && place.is_none() => return None,
                    true => 0,
                    false => fits(&f.low, &q)?,
                };
                let close = place.map_or(0, |p| 12 - p.min(11) as i32);
                Some((score + close, f.at, place.is_some(), f))
            })
            .collect();
        all.sort_unstable_by(|a, b| {
            // of two that fit as well, the one that was worked on
            (b.0, b.1)
                .cmp(&(a.0, a.1))
                .then_with(|| a.3.path.cmp(&b.3.path))
        });
        let row = |(_, _, near, f): &(i32, u64, bool, &File)| json!({"path":f.path,"near":near});
        all.iter().take(SHOWN).map(row).collect()
    }
}
/// How well the letters fit a path, nothing when they do not. Both are small.
fn fits(path: &str, q: &str) -> Option<i32> {
    let whole = path.trim_end_matches('/');
    let name = whole.rsplit('/').next().unwrap_or(whole);
    let parts = |text: &str| {
        text.match_indices(q).any(|(i, _)| {
            !text[..i]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
        })
    };
    let score = match () {
        _ if name == q || whole == q => 130,
        _ if name.split('.').next() == Some(q) => 120,
        _ if name.starts_with(q) => 105,
        _ if parts(name) => 85,
        _ if name.contains(q) => 65,
        _ if parts(path) => 55,
        _ if path.contains(q) => 40,
        // the first letters of its parts: `cmo` for `composer/mod.rs`
        _ => match steps(path, q)? {
            n if n <= 3 => 30,
            n if n <= 5 => 15,
            _ => return None,
        },
    };
    Some(score - (path.chars().count() / 12) as i32)
}
/// In how many pieces the letters stand in a path, when each piece but the first begins a word.
fn steps(path: &str, q: &str) -> Option<usize> {
    let all: Vec<char> = path.chars().collect();
    let begins = |i: usize| i == 0 || !all[i - 1].is_alphanumeric();
    let mut pieces = 0;
    let (mut at, mut last) = (0, usize::MAX);
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        let next = (last != usize::MAX && all.get(last + 1) == Some(&c)).then(|| last + 1);
        let i = match next {
            Some(i) => i,
            None => {
                pieces += 1;
                (at..all.len()).find(|i| all[*i] == c && begins(*i))?
            }
        };
        (at, last) = (i + 1, i)
    }
    Some(pieces)
}

/// A way that leads out of the project, or of a chat without one.
pub fn outside(q: &str) -> bool {
    q.starts_with(['/', '~']) || q == ".." || q.starts_with("../")
}
pub fn whole(root: Option<&Path>, home: &Path, path: &str) -> Option<PathBuf> {
    if path == "~" {
        return Some(home.into());
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return Some(home.join(rest));
    }
    if path.starts_with('/') {
        return Some(path.into());
    }
    Some(root?.join(path))
}
/// What is in the folder that is written, as it goes on there. `q` is a path that is not complete yet.
pub fn beside(root: Option<&Path>, home: &Path, q: &str) -> Vec<V> {
    let q = match q {
        "" => "~/".to_owned(),
        "~" | ".." => format!("{q}/"),
        _ if outside(q) => q.to_owned(),
        // without a project one looks around at home
        _ => format!("~/{q}"),
    };
    let (folder, name) = q.rsplit_once('/').unwrap_or(("", &q));
    let (folder, low) = (format!("{folder}/"), name.to_lowercase());
    let Some(at) = whole(root, home, &folder) else {
        return vec![];
    };
    let Ok(rows) = std::fs::read_dir(at) else {
        return vec![];
    };
    let mut all: Vec<_> = rows
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let small = name.to_lowercase();
            let score = match () {
                _ if name.starts_with('.') && !low.starts_with('.') => return None,
                _ if small.starts_with(&low) => 2,
                _ if small.contains(&low) => 1,
                _ => return None,
            };
            let meta = std::fs::metadata(e.path()).ok()?;
            if sensitive(&e.path()) {
                return None;
            }
            let end = if meta.is_dir() { "/" } else { "" };
            Some((score, written(&meta), format!("{folder}{name}{end}")))
        })
        .collect();
    all.sort_unstable_by_key(|a| std::cmp::Reverse((a.0, a.1)));
    let row = |r: &(i32, u64, String)| json!({"path":r.2,"outside":true});
    all.iter().take(SHOWN).map(row).collect()
}

/// What a file that is named in a question gives to it.
pub enum Gives {
    Text(V),
    /// a picture or a document, which goes along as it is
    File(PathBuf),
}
fn fenced(text: &str) -> String {
    let mut fence = "````".to_owned();
    while text.contains(&fence) {
        fence.push('`')
    }
    format!("{fence}\n{}\n{fence}", text.trim_end_matches('\n'))
}
fn cut(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1
    }
    // not in the middle of a line
    match text[..end].rfind('\n') {
        Some(n) if end < text.len() => &text[..n],
        _ => &text[..end],
    }
}
fn folder(path: &Path, name: &str) -> Option<String> {
    let mut rows: Vec<_> = std::fs::read_dir(path)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| {
            let end = if e.path().is_dir() { "/" } else { "" };
            format!("{}{end}", e.file_name().to_string_lossy())
        })
        .collect();
    rows.sort();
    let n = rows.len();
    rows.truncate(200);
    let more = if n > 200 {
        format!("\n[{n} in all]")
    } else {
        String::new()
    };
    Some(format!(
        "The folder {name}, named in the question. It holds:\n{}{more}",
        rows.join("\n")
    ))
}
/// Each name in the text that is a file of the project, or one of `named`, which the user has picked outside of it. A file
/// with keys never goes along by its name alone: the agent can ask for it.
pub fn expand(root: Option<&Path>, home: &Path, text: &str, named: &[V]) -> Vec<Gives> {
    let (mut seen, mut out, mut left) = (BTreeSet::new(), vec![], ALL);
    for m in mention::mentions(text).into_iter().take(NAMED) {
        let picked = named.iter().any(|n| *n == *m.path);
        if outside(&m.path) && !picked || !seen.insert((m.path.clone(), m.lines)) {
            continue;
        }
        let Some(path) = whole(root, home, &m.path).and_then(|p| p.canonicalize().ok()) else {
            continue;
        };
        // a link may lead out of the project
        let inside = root
            .and_then(|r| r.canonicalize().ok())
            .is_some_and(|r| path.starts_with(r));
        if !inside && !picked || sensitive(&path) {
            continue;
        }
        let name = match m.lines {
            Some((a, b)) if a == b => format!("{}:{a}", m.path),
            Some((a, b)) => format!("{}:{a}-{b}", m.path),
            None => m.path.clone(),
        };
        let row = |text: String| Gives::Text(json!({"name":name,"text":text,"at":path}));
        if path.is_dir() {
            out.extend(folder(&path, &m.path).map(row));
            continue;
        }
        let Ok(meta) = path.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let end = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let whole = [
            "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "heic", "pdf",
        ];
        if whole.contains(&&*end) && m.lines.is_none() {
            out.push(Gives::File(path));
            continue;
        }
        let about = |what: &str| format!("The file {}, named in the question{what}", m.path);
        let data = match meta.len() {
            n if n > 8_000_000 => None,
            _ => std::fs::read(&path)
                .ok()
                .filter(|d| !d[..d.len().min(4096)].contains(&0)),
        };
        let Some(data) = data else {
            let size = meta.len();
            out.push(row(about(&format!(
                " ({size} bytes). It is not in here: it is large, or no text."
            ))));
            continue;
        };
        let data = String::from_utf8_lossy(&data);
        let (body, what) = match m.lines {
            Some((a, b)) => {
                let some: Vec<_> = data.lines().skip(a - 1).take(b - a + 1).collect();
                (some.join("\n"), format!(", lines {a} to {b}"))
            }
            None => (data.into_owned(), String::new()),
        };
        let shown = cut(&body, ONE.min(left));
        left -= shown.len();
        let rest = if shown.len() < body.len() {
            let (n, all) = (shown.lines().count(), body.lines().count());
            format!("\n[the first {n} of {all} lines: read the others when you need them]")
        } else {
            String::new()
        };
        out.push(row(format!("{}:\n{}{rest}", about(&what), fenced(shown))))
    }
    out
}
/// The files a chat has worked with, the last ones first, as they are called in its project.
pub fn near(chat: &V) -> Vec<String> {
    let root = s(&chat["project"]);
    let mut out: Vec<String> = vec![];
    let parts = list(&chat["messages"])
        .iter()
        .rev()
        .flat_map(|m| list(&m["parts"]).iter().rev());
    for p in parts.filter(|p| p["type"] == "tool").take(200) {
        let path = [&p["change"]["path"], &p["args"]["path"]]
            .into_iter()
            .find_map(V::as_str);
        let Some(path) = path else { continue };
        let path = path
            .strip_prefix(root)
            .unwrap_or(path)
            .trim_matches('/')
            .to_owned();
        if !path.is_empty() && !out.contains(&path) {
            out.push(path)
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in [
            (".gitignore", "target\n"),
            ("README.md", "# Hello\n"),
            ("src/main.rs", "one\ntwo\nthree\nfour\n"),
            ("src/composer/mod.rs", "mod files;\n"),
            ("src/model.rs", "struct M;\n"),
            ("target/main.rs", "built\n"),
            (".env", "KEY=1\n"),
            ("deploy.pem", "KEY\n"),
        ] {
            let at = dir.path().join(path);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap()
        }
        dir
    }
    fn names(rows: &[V]) -> Vec<&str> {
        rows.iter().map(|r| s(&r["path"])).collect()
    }
    fn texts(all: Vec<Gives>) -> Vec<String> {
        all.into_iter()
            .map(|g| match g {
                Gives::Text(v) => format!("{} | {}", s(&v["name"]), s(&v["text"])),
                Gives::File(p) => format!("file {}", p.file_name().unwrap().display()),
            })
            .collect()
    }
    #[test]
    fn the_name_counts_more_than_the_way_to_it() {
        let dir = project();
        let all = Listing::read(dir.path());
        assert_eq!(names(&all.find(&[], "main")), ["src/main.rs"]);
        assert_eq!(
            names(&all.find(&[], "mod"))[..2],
            ["src/composer/mod.rs", "src/model.rs"]
        );
        assert_eq!(names(&all.find(&[], "comp"))[0], "src/composer/");
        assert_eq!(names(&all.find(&[], "scmod")), ["src/composer/mod.rs"]);
        assert!(all.find(&[], "deploy").is_empty(), "keys are not offered");
        // without letters: what the chat has worked with, and no folders
        let first = all.find(&["src/model.rs".into()], "");
        assert_eq!(first[0], json!({"path":"src/model.rs","near":true}));
        assert!(names(&first).iter().all(|n| !n.ends_with('/')));
    }
    #[test]
    fn a_way_goes_on_outside_of_the_project() {
        let dir = project();
        let home = dir.path();
        assert_eq!(names(&beside(None, home, "~/src/ma")), ["~/src/main.rs"]);
        assert_eq!(names(&beside(None, home, "read")), ["~/README.md"]);
        assert!(names(&beside(None, home, "")).contains(&"~/src/"));
        let root = home.join("src");
        assert_eq!(
            names(&beside(Some(&root), home, "../REA")),
            ["../README.md"]
        );
    }
    #[test]
    fn what_is_named_goes_along() {
        let dir = project();
        let root = dir.path();
        let all = |text: &str, named: &[V]| texts(expand(Some(root), root, text, named));
        let got = all("why @src/main.rs:2-3, and @README.md @README.md?", &[]);
        assert_eq!(got.len(), 2);
        assert!(
            got[0].starts_with("src/main.rs:2-3 | ") && got[0].contains("````\ntwo\nthree\n````"),
            "{got:?}"
        );
        assert!(got[1].contains("# Hello"));
        assert!(all("@src", &[])[0].contains("composer/\nmain.rs\nmodel.rs"));
        // nothing that holds keys, is not there, or was not picked
        assert!(all("@.env @deploy.pem @nothing.rs @param", &[]).is_empty());
        let out = tempfile::tempdir().unwrap();
        let note = out.path().join("note.txt");
        fs::write(&note, "hi").unwrap();
        let name = note.to_str().unwrap();
        assert!(all(&format!("@{name}"), &[]).is_empty());
        assert_eq!(all(&format!("@{name}"), &[json!(name)]).len(), 1);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&note, root.join("link.txt")).unwrap();
            assert!(all("@link.txt", &[]).is_empty(), "a link leads out")
        }
    }
    #[test]
    fn a_long_file_is_cut_at_a_line() {
        let dir = project();
        fs::write(dir.path().join("long.txt"), "0123456789\n".repeat(20_000)).unwrap();
        let got = texts(expand(Some(dir.path()), dir.path(), "@long.txt", &[]));
        assert!(
            got[0].len() < ONE + 300 && got[0].contains("of 20000 lines"),
            "{}",
            got[0].len()
        );
    }
}
