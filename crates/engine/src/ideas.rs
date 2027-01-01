//! What could be asked now. It is looked up on this computer: no model is asked, and nothing of it leaves the computer
//! before one of them is clicked.
use crate::{attachments::out, *};
use argonaut_platform::{health, tools};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

/// So many are shown.
pub const MOST: usize = 6;
const DAY: u64 = 86_400_000;

/// What the clipboard holds. Its words are looked at here and never shown: they can be a password.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Clip {
    #[default]
    Nothing,
    Picture,
    Error,
    Link,
    Code,
    Foreign,
    Words,
}
#[derive(Clone, Debug, Default)]
pub struct Repo {
    pub root: String,
    pub branch: String,
    pub changed: u64,
    pub clash: u64,
    pub ahead: u64,
    pub behind: u64,
}
/// A question that came more than once.
#[derive(Clone, Debug)]
pub struct Again {
    pub text: String,
    pub times: u64,
}
/// A chat that wants something of the user.
#[derive(Clone, Debug)]
pub struct Waits {
    pub id: String,
    pub title: String,
    /// it waits for an answer, and did not only stop early
    pub asks: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub now: u64,
    pub hour: i8,
    /// 1 is Monday
    pub weekday: i8,
    pub day: i8,
    pub failed: Vec<String>,
    pub updates: u64,
    /// of a hundred, and the bytes that are left
    pub disk: Option<(u64, u64)>,
    pub memory: Option<u64>,
    pub load: Option<u64>,
    pub clip: Clip,
    /// a number for what is in it, to see whether it is another thing
    pub held: u64,
    /// it holds the same for longer than a few minutes
    pub old_clip: bool,
    /// the one that was worked in last is the first
    pub repos: Vec<Repo>,
    pub again: Vec<Again>,
    pub waits: Vec<Waits>,
}

/// One kind of them does not fill the whole page.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Chat,
    System,
    Clipboard,
    Project,
    Own,
    Any,
}
impl Kind {
    fn most(self) -> usize {
        match self {
            Kind::Chat | Kind::System | Kind::Project | Kind::Own => 2,
            Kind::Clipboard => 1,
            Kind::Any => MOST,
        }
    }
}
struct Idea {
    weight: i64,
    kind: Kind,
    v: V,
}
fn idea(weight: i64, kind: Kind, id: &str, icon: &str, title: &str, text: &str) -> Idea {
    let v = json!({"id":id,"icon":icon,"title":title,"detail":"","text":text,"with":[]});
    Idea { weight, kind, v }
}
impl Idea {
    fn says(mut self, detail: impl Into<String>) -> Self {
        self.v["detail"] = json!(detail.into());
        self
    }
    fn with(mut self, what: &str) -> Self {
        self.v["with"] = json!([what]);
        self
    }
    fn at(mut self, root: &str) -> Self {
        self.v["project"] = json!(root);
        self
    }
}
fn many(n: u64, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
fn size(bytes: u64) -> String {
    match bytes >> 30 {
        0 => format!("{} MB", bytes >> 20),
        n => format!("{n} GB"),
    }
}
fn name(root: &str) -> &str {
    root.rsplit('/').find(|p| !p.is_empty()).unwrap_or(root)
}

fn of_chats(f: &Facts, to: &mut Vec<Idea>) {
    for w in &f.waits {
        let (weight, icon, detail) = if w.asks {
            (100, "bell", "it waits for your answer")
        } else {
            (58, "player-play", "the answer was cut off")
        };
        let id = format!("chat-{}", w.id);
        let mut i = idea(weight, Kind::Chat, &id, icon, &w.title, "").says(detail);
        i.v["chat"] = json!(w.id);
        to.push(i)
    }
    for a in &f.again {
        let mut hash = DefaultHasher::new();
        a.text.hash(&mut hash);
        let id = format!("own-{:x}", hash.finish());
        let title = chats::first_words(&a.text, 30);
        let weight = 44 + 3 * a.times.min(8) as i64;
        to.push(
            idea(weight, Kind::Own, &id, "history", &title, &a.text)
                .says(format!("you have asked it {} times", a.times)),
        )
    }
}
fn of_system(f: &Facts, to: &mut Vec<Idea>) {
    if !f.failed.is_empty() {
        let text = format!(
            "These services have failed: {}. Look at their logs and say briefly why, and what would help. Do not change anything.",
            f.failed.join(", ")
        );
        let what = match &f.failed[..] {
            [one] => format!("{} has failed", one.trim_end_matches(".service")),
            all => format!("{} services have failed", all.len()),
        };
        to.push(
            idea(
                86,
                Kind::System,
                "failed",
                "heartbeat",
                "find the problem",
                &text,
            )
            .says(what),
        )
    } else {
        to.push(
            idea(
                18,
                Kind::System,
                "problems",
                "heartbeat",
                "find problems",
                "Check failed services and recent errors in the system log. Say briefly what matters and what can be ignored. Do not change anything.",
            )
            .says("failed services and errors"),
        )
    }
    if let Some((share, left)) = f.disk {
        let text = "Find what takes the most room on this disk, above all in my home folder and in caches. Show a short list with sizes, and say what can go without harm. Do not delete anything.";
        let weight = match share {
            95.. => 90,
            88.. => 62,
            _ => 12,
        };
        to.push(
            idea(
                weight,
                Kind::System,
                "disk",
                "database",
                "make room on the disk",
                text,
            )
            .says(format!("{} left, {share}% full", size(left))),
        )
    }
    let (hot, full) = (f.load.unwrap_or(0), f.memory.unwrap_or(0));
    let (weight, detail) = match () {
        _ if full >= 92 => (72, format!("the memory is {full}% full")),
        _ if hot >= 90 => (66, format!("the processor is {hot}% busy")),
        _ => (17, "processes, memory, heat".into()),
    };
    to.push(
        idea(
            weight,
            Kind::System,
            "slow",
            "cpu",
            "what slows it down",
            "Look at what loads this computer right now (cpu, memory, temperature) and say briefly what stands out.",
        )
        .says(detail),
    );
    if f.updates > 0 {
        to.push(
            idea(
                26 + (f.updates / 3).min(34) as i64,
                Kind::System,
                "updates",
                "package",
                "review updates",
                "Which of these pending updates could break something or need a reboot? Short list.",
            )
            .says(format!("{}, what can break", many(f.updates, "package")))
            .with("updates"),
        )
    }
}
fn of_clipboard(f: &Facts, to: &mut Vec<Idea>) {
    let (weight, id, icon, title, detail, text) = match f.clip {
        Clip::Nothing => return,
        Clip::Picture => (
            60,
            "clip-picture",
            "photo",
            "look at the picture",
            "it is in the clipboard",
            "Say briefly what this picture shows. If it is mostly text, write it out.",
        ),
        Clip::Error => (
            74,
            "clip-error",
            "alert-triangle",
            "explain this error",
            "it is in the clipboard",
            "Explain the error in the clipboard: what it means, the likely cause, and how to fix it.",
        ),
        Clip::Link => (
            52,
            "clip-link",
            "link",
            "sum up this page",
            "its link is in the clipboard",
            "Open the link in the clipboard and sum up what is there in a few sentences.",
        ),
        Clip::Code => (
            56,
            "clip-code",
            "code",
            "explain this code",
            "it is in the clipboard",
            "Explain briefly what the code in the clipboard does, and point out mistakes if there are any.",
        ),
        Clip::Foreign => (
            58,
            "clip-translate",
            "language",
            "translate clipboard",
            "russian or english",
            "Translate the clipboard text: into Russian if it is not Russian, otherwise into English. Reply with the translation only.",
        ),
        Clip::Words => (
            40,
            "clip-words",
            "clipboard",
            "explain clipboard",
            "what the text is or means",
            "Explain briefly what the clipboard text is or means.",
        ),
    };
    let weight = if f.old_clip { weight - 28 } else { weight };
    to.push(
        idea(weight, Kind::Clipboard, id, icon, title, text)
            .says(detail)
            .with("clipboard"),
    )
}
fn of_projects(f: &Facts, to: &mut Vec<Idea>) {
    for (i, r) in f.repos.iter().enumerate() {
        // what was worked in lately counts for more
        let less = 9 * i as i64;
        let at = name(&r.root);
        let mut put =
            |weight: i64, id: &str, icon: &str, title: &str, detail: String, text: &str| {
                let id = format!("{id}-{}", r.root);
                to.push(
                    idea(weight - less, Kind::Project, &id, icon, title, text)
                        .says(detail)
                        .at(&r.root),
                )
            };
        if r.clash > 0 {
            put(
                94,
                "clash",
                "alert-triangle",
                "solve the conflict",
                format!("{} in {at}", many(r.clash, "file")),
                "This repository has files with merge conflicts. Look at both sides, explain briefly what each wants, and propose how to solve them.",
            )
        } else if r.changed > 0 {
            let text = "Review my uncommitted changes in this repository: mistakes first, then what could be simpler. Short, with file and line.";
            put(
                62 + r.changed.min(8) as i64,
                "review",
                "eye",
                "review my changes",
                format!("{} in {at}", many(r.changed, "file")),
                text,
            );
            if f.hour >= 17 {
                put(
                    55,
                    "commit",
                    "check",
                    "what to commit",
                    format!("{at}, {}", r.branch),
                    "Look at my uncommitted changes, say how to split them into commits, and write a message for each in the style of this repository. Do not commit.",
                )
            }
        }
        if r.ahead > 0 {
            put(
                46,
                "ahead",
                "upload",
                "check before a push",
                format!("{} ahead in {at}", many(r.ahead, "commit")),
                "Look through the commits that are not pushed yet: anything that should not go out, like keys, leftovers or broken tests?",
            )
        }
        if r.behind > 0 {
            put(
                45,
                "behind",
                "download",
                "what has come in",
                format!("{at} is {} behind", many(r.behind, "commit")),
                "Which commits of the upstream are missing here, and do they touch what I work on? Short list.",
            )
        }
        if (5..12).contains(&f.hour) {
            put(
                if f.weekday == 1 { 54 } else { 50 },
                "yesterday",
                "history",
                "where was I?",
                format!("the last days in {at}"),
                "From the last commits and the uncommitted changes: what was I working on here in the last days, and what would be the next step?",
            )
        }
        if f.hour >= 18 || f.weekday == 5 && f.hour >= 15 {
            put(
                if f.weekday == 5 { 52 } else { 42 },
                "sum",
                "writing",
                if f.weekday == 5 {
                    "sum up the week"
                } else {
                    "sum up the day"
                },
                format!("from the commits in {at}"),
                if f.weekday == 5 {
                    "Sum up what was done in this repository this week, from its commits, as a few lines I could send to somebody."
                } else {
                    "Sum up what was done in this repository today, from its commits and changes, as a few lines I could send to somebody."
                },
            )
        }
        put(
            20,
            "todo",
            "list-check",
            "what was left undone",
            format!("TODO and FIXME in {at}"),
            "Find TODO, FIXME and the like in this repository, and say which three are worth doing first and why.",
        );
        put(
            19,
            "test",
            "shield-check",
            "what is not tested",
            format!("in {at}"),
            "Which important part of this repository has no tests? Name the three that matter most, and what each test would check.",
        );
        put(
            16,
            "explain",
            "folder",
            "how is it built?",
            format!("the parts of {at}"),
            "Explain how this project is built: its main parts, how they talk to each other, and where I would begin to change something.",
        )
    }
}
/// What is always possible. They take turns.
fn of_any(f: &Facts, to: &mut Vec<Idea>) {
    let linux = !cfg!(target_os = "macos");
    for (id, icon, title, detail, text) in [
        (
            "shot",
            "text-recognition",
            "read screenshot",
            "text from the image",
            "Write out all the text visible in this screenshot.",
        ),
        (
            "screen",
            "device-desktop",
            "what is on my screen?",
            "it explains what it sees",
            "Explain what this screen shows, and what I could do next there. If there is an error, start with it.",
        ),
    ] {
        to.push(
            idea(14, Kind::Any, id, icon, title, text)
                .says(detail)
                .with("screenshot"),
        )
    }
    for (when, id, icon, title, detail, text) in [
        (
            true,
            "script",
            "terminal-2",
            "write a small script",
            "for something you do by hand",
            "I want a small script. Ask me first what it should do, one question at a time, then write it.",
        ),
        (
            true,
            "letter",
            "writing",
            "write a message",
            "a mail, a post, an answer",
            "Help me write a message. Ask me to whom and what about, then give me two versions: a short one and a warm one.",
        ),
        (
            true,
            "learn",
            "bulb",
            "explain it simply",
            "anything you wonder about",
            "I want to understand something. Ask me what, then explain it in a few plain sentences with one example, and offer to go deeper.",
        ),
        (
            true,
            "choose",
            "route",
            "help me decide",
            "questions first, then advice",
            "Help me decide between options. Ask me what they are and what matters to me, one question at a time, then advise one.",
        ),
        (
            f.hour < 12 && f.hour >= 5,
            "plan",
            "target",
            "plan the day",
            "three things, in order",
            "Help me plan the day. Ask me what is waiting, then put the three most important things in order with a time for each.",
        ),
        (
            f.day <= 3,
            "downloads",
            "archive",
            "tidy the downloads",
            "a new month",
            "Look at my downloads folder: what is old, large or there twice? Propose what to delete and where to move the rest. Do not change anything.",
        ),
        (
            linux && f.weekday >= 6,
            "backup",
            "device-floppy",
            "is there a backup?",
            "what would be lost",
            "Is there a backup of this computer? Look for the usual tools and when they ran last, and say what would be lost if the disk died today. Do not change anything.",
        ),
        (
            true,
            "boot",
            "rocket",
            "how fast does it start?",
            "what delays the login",
            "How long does this computer take to start, and what takes the most time of it? Short list, and what could go. Do not change anything.",
        ),
        (
            true,
            "net",
            "world",
            "who is online here?",
            "programs that talk to the net",
            "Which programs of this computer have open connections to the internet, and is anything listening that should not be? Short list. Do not change anything.",
        ),
    ] {
        if when {
            to.push(idea(13, Kind::Any, id, icon, title, text).says(detail))
        }
    }
}
/// A number that stays the same for some hours, so a page does not change while it is looked at.
fn turn(id: &str, now: u64) -> i64 {
    let mut hash = DefaultHasher::new();
    (id, now / (3 * 3_600_000)).hash(&mut hash);
    (hash.finish() % 14) as i64
}
/// What is clicked often comes sooner, and what has not been for weeks is forgotten.
fn habit(used: &V, now: u64) -> i64 {
    let n = used["n"].as_u64().unwrap_or(0).min(6) as i64;
    let days = now.saturating_sub(used["at"].as_u64().unwrap_or(0)) / DAY;
    (n * 4 * (30 - days.min(30) as i64)) / 30
}
/// One project is like another for what one does in it.
fn kind_of(id: &str) -> &str {
    id.split_once("-/").map_or(id, |(kind, _)| kind)
}
pub fn rank(f: &Facts, used: &V) -> Vec<V> {
    let mut all = vec![];
    of_chats(f, &mut all);
    of_system(f, &mut all);
    of_clipboard(f, &mut all);
    of_projects(f, &mut all);
    of_any(f, &mut all);
    for i in &mut all {
        let id = s(&i.v["id"]);
        // what is urgent does not wait for its turn
        if i.weight < 60 {
            i.weight += habit(&used[kind_of(id)], f.now) + turn(id, f.now)
        }
    }
    all.sort_by_key(|i| std::cmp::Reverse(i.weight));
    let mut taken = HashMap::<Kind, usize>::new();
    let mut titles = HashSet::new();
    all.into_iter()
        .filter(|i| {
            let n = taken.entry(i.kind).or_default();
            let fits = *n < i.kind.most() && titles.insert(s(&i.v["title"]).to_owned());
            *n += fits as usize;
            fits
        })
        .take(MOST)
        .map(|i| i.v)
        .collect()
}
/// One more click on it.
pub fn count(used: &mut V, id: &str, now: u64) {
    let id = kind_of(id);
    // a question of the user has a count of its own, and a chat is opened once
    if id.is_empty() || id.len() > 40 || id.starts_with("own-") || id.starts_with("chat-") {
        return;
    }
    let n = used[id]["n"].as_u64().unwrap_or(0);
    used[id] = json!({"n":n + 1,"at":now})
}

// ── how things are ──
/// What can be told from the chats: questions that came again, and those that wait.
pub fn told<'a>(chats: impl Iterator<Item = &'a V>, now: u64) -> Facts {
    let mut asked = HashMap::<String, (String, u64)>::new();
    let (mut waits, mut roots) = (vec![], vec![]);
    for c in chats {
        let updated = c["updated"].as_u64().unwrap_or(0);
        let age = now.saturating_sub(updated) / DAY;
        let msgs = list(&c["messages"]);
        if let Some(root) = c["project"].as_str().filter(|_| age < 45) {
            roots.push((updated, root.to_owned()))
        }
        // one that runs by a plan is not asked by the user
        if let Some(text) = msgs
            .first()
            .filter(|_| age < 60 && c["schedule"].is_null() && c["private"] != true)
        {
            let text = s(&text["text"]).trim();
            let key = text.to_lowercase();
            if (8..=300).contains(&text.chars().count()) && !text.contains('\n') {
                asked.entry(key).or_insert((text.to_owned(), 0)).1 += 1
            }
        }
        let Some(last) = msgs.last().filter(|m| m["role"] == "assistant") else {
            continue;
        };
        let asks = list(&last["parts"])
            .iter()
            .any(|p| matches!(s(&p["state"]), "ask" | "question"));
        let cut = last.get("took").is_some()
            && (last["cut"] == true || !s(&last["error"]).is_empty())
            && age < 2;
        if asks || cut {
            waits.push((
                updated,
                Waits {
                    id: s(&c["id"]).to_owned(),
                    title: chats::first_words(s(&c["title"]), 34),
                    asks,
                },
            ))
        }
    }
    let ours = {
        let mut all = vec![];
        of_any(&Facts::default(), &mut all);
        of_system(&Facts::default(), &mut all);
        all.into_iter()
            .map(|i| s(&i.v["text"]).to_lowercase())
            .collect::<HashSet<_>>()
    };
    let mut again: Vec<_> = asked
        .into_iter()
        .filter(|(key, (_, n))| *n >= 3 && !ours.contains(key))
        .map(|(_, (text, times))| Again { text, times })
        .collect();
    again.sort_by(|a, b| b.times.cmp(&a.times).then(a.text.cmp(&b.text)));
    again.truncate(3);
    waits.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    roots.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let mut seen = HashSet::new();
    Facts {
        now,
        again,
        waits: waits.into_iter().map(|w| w.1).take(3).collect(),
        repos: roots
            .into_iter()
            .filter(|(_, r)| seen.insert(r.clone()))
            .take(3)
            .map(|(_, root)| Repo {
                root,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}
pub fn clip(kinds: &str, text: &str) -> Clip {
    // a keyring says so when it puts a password there
    if kinds.to_lowercase().contains("password") {
        return Clip::Nothing;
    }
    if text.trim().is_empty() {
        return if kinds.lines().any(|k| k.starts_with("image/")) {
            Clip::Picture
        } else {
            Clip::Nothing
        };
    }
    let text = text.trim();
    let low = text.to_lowercase();
    let one = !text.contains(char::is_whitespace);
    if one && (low.starts_with("http://") || low.starts_with("https://")) {
        return Clip::Link;
    }
    // a single word can be a secret, and there is nothing to explain about it
    if one {
        return Clip::Nothing;
    }
    let wrong = [
        "error:",
        "error[",
        "exception",
        "traceback",
        "panicked at",
        "fatal:",
        "segmentation fault",
        "command not found",
        "ошибка",
        "failed to",
    ];
    if wrong.iter().any(|w| low.contains(w)) {
        return Clip::Error;
    }
    let ends = |l: &&str| {
        let l = l.trim_end();
        l.ends_with(['{', '}', ';']) || l.ends_with("):") || l.ends_with("=>")
    };
    let lines = text.lines().filter(|l| !l.trim().is_empty());
    if lines.clone().count() >= 2 && lines.clone().filter(ends).count() * 3 >= lines.count() {
        return Clip::Code;
    }
    if text.chars().count() >= 24 {
        Clip::Foreign
    } else {
        Clip::Words
    }
}
fn git(root: &str) -> Command {
    let mut cmd = Command::new("git");
    // A repository can name programs in its own config. None of them may start here.
    cmd.args(["--no-optional-locks", "--no-pager"])
        .args([
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(["-C", root, "status", "--porcelain=v2", "--branch"])
        .args(["--untracked-files=normal", "--ignore-submodules=all"])
        .env("GIT_TERMINAL_PROMPT", "0");
    cmd
}
/// What `git status --porcelain=v2 --branch` says. Without a branch it is no repository.
fn read(root: String, said: &str) -> Option<Repo> {
    let mut r = Repo {
        root,
        ..Default::default()
    };
    for l in said.lines() {
        let words: Vec<_> = l.split(' ').collect();
        match &words[..] {
            ["#", "branch.head", name] => r.branch = name.to_string(),
            ["#", "branch.ab", ahead, behind] => {
                r.ahead = ahead[1..].parse().unwrap_or(0);
                r.behind = behind[1..].parse().unwrap_or(0)
            }
            ["u", ..] => r.clash += 1,
            ["1" | "2" | "?", ..] => r.changed += 1,
            _ => {}
        }
    }
    (!r.branch.is_empty()).then_some(r)
}
/// Looks at the computer. It takes as long as the slowest program, and no longer than some seconds.
pub async fn look(mut f: Facts, home: PathBuf, state: PathBuf) -> Facts {
    let services = async {
        let mut all = vec![];
        for cmd in health::failed() {
            let said = out(cmd, 3, 4000).await;
            all.extend(
                said.lines()
                    .filter_map(|l| l.split_whitespace().next())
                    .filter(|n| n.contains('.'))
                    .map(str::to_owned),
            )
        }
        all.truncate(8);
        all
    };
    let clipboard = async {
        let kinds = out(tools::clip_kinds(), 2, 4000).await;
        // a Mac tells the user about every program that reads the words
        let text = if cfg!(target_os = "macos") || !kinds.contains("text") {
            String::new()
        } else {
            out(tools::clip_text(), 2, 4000).await
        };
        let mut held = DefaultHasher::new();
        (&kinds, &text).hash(&mut held);
        (clip(&kinds, &text), held.finish())
    };
    let repos = std::mem::take(&mut f.repos);
    let projects = async {
        let mut all = vec![];
        for r in repos {
            if Path::new(&r.root).is_dir()
                && let Some(r) = read(r.root.clone(), &out(git(&r.root), 3, 400_000).await)
            {
                all.push(r)
            }
        }
        all
    };
    (f.failed, (f.clip, f.held), f.repos) = tokio::join!(services, clipboard, projects);
    f.updates = state
        .parent()
        .and_then(|p| storage::read(p.join("qs-updates.json")).ok())
        .map_or(0, |v| list(&v["repo"]).len() + list(&v["aur"]).len()) as u64;
    f.disk = health::disk(&home);
    f.memory = health::memory();
    f.load = health::load();
    let t = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::system());
    (f.hour, f.day) = (t.hour(), t.day());
    f.weekday = t.weekday().to_monday_one_offset();
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            now: 40 * DAY,
            hour: 14,
            weekday: 3,
            day: 14,
            disk: Some((40, 90 << 30)),
            ..Default::default()
        }
    }
    fn ids(f: &Facts, used: &V) -> Vec<String> {
        let id = |v: &V| s(&v["id"]).to_owned();
        rank(f, used).iter().map(id).collect()
    }
    #[test]
    fn what_burns_comes_first_and_one_kind_does_not_fill_the_page() {
        let calm = facts();
        assert_eq!(rank(&calm, &V::Null).len(), MOST);
        let mut f = facts();
        f.failed = vec!["a.service".into(), "b.service".into()];
        f.disk = Some((97, 3 << 30));
        f.memory = Some(96);
        f.updates = 90;
        f.repos = vec![Repo {
            root: "/home/u/app".into(),
            branch: "main".into(),
            clash: 1,
            ..Default::default()
        }];
        f.waits = vec![Waits {
            id: "aa".into(),
            title: "deploy".into(),
            asks: true,
        }];
        let all = ids(&f, &V::Null);
        assert_eq!(all[..4], ["chat-aa", "clash-/home/u/app", "disk", "failed"]);
        assert!(
            !all.iter().any(|i| i == "slow" || i == "updates"),
            "{all:?}"
        );
    }
    #[test]
    fn they_take_turns_and_stay_for_a_while() {
        let mut f = facts();
        let first = ids(&f, &V::Null);
        f.now += 1_800_000;
        assert_eq!(ids(&f, &V::Null), first);
        let later: HashSet<_> = (1..12u64)
            .map(|n| {
                f.now = 40 * DAY + n * 3 * 3_600_000;
                ids(&f, &V::Null)
            })
            .collect();
        assert!(later.len() > 6, "{}", later.len())
    }
    #[test]
    fn what_is_clicked_often_comes_sooner() {
        let f = facts();
        let mut used = json!({});
        for _ in 0..6 {
            count(&mut used, "net", f.now)
        }
        assert_eq!(ids(&f, &used)[0], "net");
        // and is forgotten again
        let mut later = facts();
        later.now += 31 * DAY;
        assert_eq!(habit(&used["net"], later.now), 0);
        // one project is like another
        count(&mut used, "review-/home/u/a", f.now);
        count(&mut used, "own-12", f.now);
        assert_eq!(used["review"]["n"], 1);
        assert!(used["own-12"].is_null());
    }
    #[test]
    fn a_clipboard_says_its_kind_and_keeps_its_words() {
        for (kinds, text, is) in [
            ("image/png", "", Clip::Picture),
            ("text/plain", "https://example.org/a", Clip::Link),
            ("text/plain", "hunter2-Xy7!", Clip::Nothing),
            (
                "text/plain\nx-kde-passwordManagerHint",
                "two words",
                Clip::Nothing,
            ),
            ("text/plain", "error: no such file", Clip::Error),
            ("text/plain", "fn a() {\n  b();\n}", Clip::Code),
            (
                "text/plain",
                "a longer sentence in one language",
                Clip::Foreign,
            ),
            ("text/plain", "two words", Clip::Words),
        ] {
            assert_eq!(clip(kinds, text), is, "{text}")
        }
        let mut f = facts();
        f.clip = Clip::Error;
        assert_eq!(ids(&f, &V::Null)[0], "clip-error");
        f.old_clip = true;
        assert!(ids(&f, &V::Null).iter().any(|i| i == "clip-error"));
    }
    #[test]
    fn a_repository_tells_how_it_is() {
        let said = "# branch.oid 1\n# branch.head main\n# branch.ab +2 -1\n1 .M N... a b c d e f\n? new\nu UU N... x";
        let r = read("/a".into(), said).unwrap();
        assert_eq!((r.changed, r.clash, r.ahead, r.behind), (2, 1, 2, 1));
        assert_eq!(r.branch, "main");
        assert!(read("/a".into(), "").is_none());
    }
    #[test]
    fn chats_tell_what_is_asked_again_and_what_waits() {
        let now = 100 * DAY;
        let chat = |id: &str, text: &str, last: V| json!({"id":id,"title":id,"updated":now - DAY,"project":"/p","messages":[{"role":"user","text":text},last]});
        let done = json!({"role":"assistant","took":1,"parts":[]});
        let all = [
            chat("a", "what is the weather today", done.clone()),
            chat("b", "What is the weather today", done.clone()),
            chat("c", "what is the weather today", done),
            chat(
                "d",
                "x",
                json!({"role":"assistant","parts":[{"state":"ask"}]}),
            ),
            chat("e", "y", json!({"role":"assistant","took":1,"cut":true})),
        ];
        let f = told(all.iter(), now);
        assert_eq!((f.again.len(), f.again[0].times), (1, 3));
        assert_eq!(f.waits.len(), 2);
        assert_eq!(f.repos.len(), 1);
    }
}
