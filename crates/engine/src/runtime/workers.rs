//! Helpers of one run: they read a part of the project each and report back.
use super::*;
use crate::{generation::Request, policy::Mode, stream::Error};
use std::sync::{Arc, Mutex};

use std::path::PathBuf;
const EDITS: [&str; 3] = ["write_file", "edit_file", "apply_patch"];
const READS: [&str; 8] = [
    "read_file",
    "list_directory",
    "search_files",
    "grep",
    "git_status",
    "git_diff",
    "search_web",
    "read_page",
];
/// The way of one helper to the web, and what it has read there.
struct Net {
    web: web::Web,
    finder: Option<Request>,
    read: Vec<String>,
}
const RULES: &str = "\n\nYou are a helper of another agent and work on one part of its task. You can only read. You cannot ask the user, change anything or start helpers. End with a short report: what you found, the files and lines that show it, and what stays open.";
#[derive(Clone)]
pub(super) struct Crew {
    cfg: V,
    parent: String,
    pub ask: bool,
    pub isolate: bool,
    pub share: u64,
    pub spent: u64,
    parallel: usize,
    hidden: Vec<String>,
    paths: Paths,
    chat: String,
    http: reqwest::Client,
    scope: policy::Scope,
    extra: String,
    web: web::Web,
    finder: Option<Request>,
    pub steps: u64,
    pub minutes: u64,
}
pub(super) fn mode<'a>(cfg: &'a V, chat: &'a V) -> &'a str {
    let settings = &cfg["agent"]["workers"];
    if settings["on"] == false {
        return "off";
    }
    chat["workers"]
        .as_str()
        .or(settings["mode"].as_str())
        .unwrap_or("auto")
}
#[derive(Clone)]
pub(super) struct Task {
    title: String,
    task: String,
    role: String,
    reference: String,
    pub files: Vec<String>,
    pub tree: Option<PathBuf>,
}
impl Crew {
    pub fn of(owner: &Owner, chat: &V, hidden: Vec<String>) -> Self {
        let own = &owner.cfg["agent"]["workers"];
        Self {
            cfg: owner.cfg.clone(),
            parent: s(&chat["model"]).into(),
            http: owner.http.clone(),
            scope: owner.scope(chat),
            extra: RULES.into(),
            web: web::Web::of(&owner.cfg),
            finder: owner.quickest(s(&chat["model"])).ok(),
            steps: own["steps"].as_u64().unwrap_or(16).clamp(1, 60),
            minutes: own["minutes"].as_u64().unwrap_or(6).clamp(1, 30),
            parallel: own["parallel"].as_u64().unwrap_or(2).clamp(1, 4) as usize,
            share: own["share"].as_u64().unwrap_or(100).clamp(1, 100),
            spent: 0,
            ask: mode(&owner.cfg, chat) == "ask",
            isolate: own["isolate"] == true && Owner::mode(chat).acts(),
            paths: owner.paths.clone(),
            chat: s(&chat["id"]).into(),
            hidden,
        }
    }
    // Resolve aliases at dispatch, but never let a retargeted alias cross accounts.
    fn reference(&self, role: &str) -> String {
        let own = &self.cfg["agent"]["workers"];
        let Ok((parent, _)) = config::resolve(&self.cfg, &self.parent) else {
            return self.parent.clone();
        };
        for r in [&own["roles"][role], &own["model"]] {
            if let Ok((p, m)) = config::resolve(&self.cfg, s(r))
                && p["id"] == parent["id"]
                && list(&p["models"]).iter().any(|row| row["id"] == m)
            {
                return format!("{}/{}", s(&p["id"]), m);
            }
        }
        self.parent.clone()
    }
    pub fn rows(&self, tasks: &[Task]) -> Vec<V> {
        tasks.iter().map(|t|{
            let model=config::resolve(&self.cfg,&t.reference).map(|(p,m)|format!("{}/{}",s(&p["id"]),m)).unwrap_or_default();
            json!({"title":t.title,"task":t.task,"role":t.role,"model":model,"state":"waits","steps":0,"files":t.files,"tree":t.tree})
        }).collect()
    }
    pub fn tasks(&self, args: &V) -> Result<Vec<Task>, String> {
        let rows = list(&args["tasks"]);
        if !(1..=4).contains(&rows.len()) {
            return Err("Refused: 1 to 4 tasks.".into());
        }
        rows.iter()
            .map(|t| {
                let (title, task) = (s(&t["title"]).trim(), s(&t["task"]).trim());
                if title.is_empty()
                    || title.chars().count() > 80
                    || task.is_empty()
                    || task.len() > 8000
                {
                    return Err(
                        "Refused: each task needs a short title and up to 8000 bytes of text."
                            .into(),
                    );
                }
                let role = t["role"].as_str().unwrap_or("explore");
                let mut files = vec![];
                let mut tree = None;
                match role {
                    "explore" | "review" => {}
                    "implement" if self.isolate => {
                        files = super::worktree::files(&t["files"])?;
                        tree = Some(
                            self.paths
                                .state
                                .with_file_name("argonaut-worktrees")
                                .join(token()),
                        );
                    }
                    _ => {
                        return Err(
                            "Refused: this role is not available. Continue in the main chat."
                                .into(),
                        );
                    }
                }
                Ok(Task {
                    title: title.into(),
                    task: task.into(),
                    role: role.into(),
                    reference: self.reference(role),
                    files,
                    tree,
                })
            })
            .collect()
    }
}
pub(super) enum News {
    Doing(usize, u64, String),
    Spent(usize, accounting::Entry),
    Done(usize, V),
}
/// `room`: tokens the whole run may still use. Shared, so helpers cannot stretch it.
pub(super) fn start(
    crew: &Crew,
    tasks: Vec<Task>,
    room: Option<u64>,
    tx: mpsc::Sender<News>,
) -> tokio::task::JoinSet<()> {
    let gate = Arc::new(tokio::sync::Semaphore::new(if room.is_some() {
        1
    } else {
        crew.parallel
    }));
    let room = Arc::new(Mutex::new(room));
    let mut set = tokio::task::JoinSet::new();
    for (i, task) in tasks.into_iter().enumerate() {
        let (crew, gate, room, tx) = (crew.clone(), gate.clone(), room.clone(), tx.clone());
        set.spawn(async move {
            let Ok(_turn) = gate.acquire().await else {
                return;
            };
            let time = Duration::from_secs(crew.minutes * 60);
            let done = tokio::time::timeout(time, work(&crew, i, &task, &room, &tx))
                .await
                .unwrap_or_else(|_| json!({"state":"stopped","report":"The time limit was reached before a report."}));
            let _ = tx.send(News::Done(i, done)).await;
        });
    }
    set
}
fn spend(room: &Mutex<Option<u64>>, used: u64) {
    let mut left = room.lock().unwrap();
    *left = left.map(|n| n.saturating_sub(used))
}
async fn work(
    crew: &Crew,
    i: usize,
    task: &Task,
    room: &Mutex<Option<u64>>,
    tx: &mpsc::Sender<News>,
) -> V {
    let mut r = match Request::resolve(&crew.cfg, &task.reference, true) {
        Ok(r) => r,
        Err(e) => return json!({"state":"failed","report":e}),
    };
    r.typed = true;
    if task.tree.is_some() {
        r.mode = Mode::Agent;
        r.extra = format!(
            "\nYou work in a detached worktree. Only edit these files: {:?}. They are your own copy. All others you read as they are in the project. No commands, other tools or delegation. Report changes and remaining checks. Use relative paths.",
            task.files
        );
    } else {
        r.mode = Mode::Ask;
        r.extra = crew.extra.clone();
        if task.role == "review" {
            r.extra.push_str(
                " Review for correctness and regressions, with evidence and file references.",
            );
        }
    }
    if let Some(root) = &crew.scope.root {
        r.extra += &format!(
            "\nThe project is {}. Paths are relative to it.",
            root.display()
        );
    }
    r.hidden = policy::TOOLS
        .iter()
        .filter(|t| {
            !(READS.contains(t) || task.tree.is_some() && EDITS.contains(t))
                || crew.hidden.iter().any(|h| h == **t)
        })
        .map(|t| t.to_string())
        .collect();
    let route = r.route();
    r.effort = capabilities::resolve(
        &crew.cfg,
        &V::Null,
        &V::Null,
        &route,
        capabilities::Role::Worker,
        &r.reasoning(),
    );
    let before = [json!({"role":"user","text":task.task,"files":[],"context":[]})];
    let mut added: Vec<V> = vec![];
    let mut text = String::new();
    let mut net = Net {
        web: crew.web.clone(),
        finder: crew.finder.clone(),
        read: vec![task.task.clone()],
    };
    for step in 0..crew.steps {
        let _ = tx.send(News::Doing(i, step, "thinking".into())).await;
        let mut attempt = 0;
        let answer = loop {
            if *room.lock().unwrap() == Some(0) {
                return json!({"state":"stopped","report":format!("The token limit of the run was reached.\n{text}")});
            }
            let mut said = String::new();
            let result = r
                .ask(&crew.http, &before, &added, |kind, t, _| {
                    if kind == "text" {
                        said += t
                    }
                })
                .await;
            if let Some(e) = r.settle() {
                let used = ["input", "output"]
                    .iter()
                    .filter_map(|k| e.usage[k].as_u64())
                    .sum::<u64>();
                spend(
                    room,
                    if e.usage["input"].is_u64() && e.usage["output"].is_u64() {
                        used
                    } else {
                        u64::MAX
                    },
                );
                let _ = tx.send(News::Spent(i, e)).await;
            }
            match result {
                Ok(a) => {
                    if !said.trim().is_empty() {
                        text = said
                    }
                    break a;
                }
                Err(e) => {
                    // A helper is worth a few tries. The run itself waits longer.
                    let pause = e.delay(attempt).filter(|_| attempt < 2);
                    let Some(pause) = pause else {
                        let why = match &e {
                            Error::Http(f) => format!("the server refused: {}", f.status),
                            _ => e.message(),
                        };
                        return json!({"state":"failed","report":format!("{why}\n{text}").trim()});
                    };
                    attempt += 1;
                    tokio::time::sleep(Duration::from_secs(pause.min(20))).await
                }
            }
        };
        if answer.calls.is_empty() {
            break;
        }
        added.push(answer.said);
        let mut done = vec![];
        for call in answer.calls {
            let _ = tx.send(News::Doing(i, step, call.name.clone())).await;
            let id = call.id.clone();
            let (out, bad) = one(crew, task, call, step, &mut net).await;
            if let Some(e) = net.finder.as_mut().and_then(|r| r.settle()) {
                let used = ["input", "output"]
                    .iter()
                    .filter_map(|k| e.usage[k].as_u64())
                    .sum();
                spend(room, used);
                let _ = tx.send(News::Spent(i, e)).await;
            }
            done.push((id, out, bad))
        }
        added.extend(r.api().results(&done));
        if step + 1 == crew.steps {
            return json!({"state":"stopped","report":format!("The step limit was reached before a report.\n{text}")});
        }
    }
    let report: String = text.trim().chars().take(12_000).collect();
    json!({"state":if report.is_empty(){"failed"}else{"done"},"report":if report.is_empty(){"There was no report."}else{&report}})
}
/// The project has two addresses for a helper with a copy: its own and that of the copy.
/// Whichever it uses, its files are those of the copy, and all others those of the project.
fn at(crew: &Crew, task: &Task, name: &str, raw: &str) -> (String, bool) {
    let Some(tree) = &task.tree else {
        return (raw.into(), false);
    };
    let path = match raw.strip_prefix("~/") {
        Some(rest) => crew.scope.home.join(rest),
        None => PathBuf::from(raw),
    };
    let short = [Some(tree), crew.scope.root.as_ref()]
        .into_iter()
        .flatten()
        .find_map(|root| path.strip_prefix(root).ok())
        .unwrap_or(&path);
    let short = short.strip_prefix(".").unwrap_or(short);
    if let Some(own) = task.files.iter().find(|f| std::path::Path::new(f) == short) {
        return (own.clone(), true);
    }
    // What git says is about the changes of the helper, so it is asked in the copy.
    (short.display().to_string(), name.starts_with("git_"))
}
async fn one(
    crew: &Crew,
    task: &Task,
    mut call: crate::stream::Call,
    step: u64,
    net: &mut Net,
) -> tools::Outcome {
    let mut scope = crew.scope.clone();
    let (raw, copy) = at(crew, task, &call.name, s(&call.args["path"]));
    if copy {
        scope.root = task.tree.clone();
    }
    if call.args["path"].is_string() {
        call.args["path"] = json!(raw);
    }
    if crew.hidden.contains(&call.name) {
        return ("Refused by the parent profile.".into(), true);
    }
    if let Some(tree) = &task.tree
        && EDITS.contains(&call.name.as_str())
    {
        if !copy
            || !scope
                .place(&raw)
                .is_ok_and(|p| p.inside && p.path == tree.join(&raw))
        {
            return ("Refused: not an approved path.".into(), true);
        }
        let (paths, chat, path, tool, args) = (
            crew.paths.clone(),
            crew.chat.clone(),
            tree.join(&raw),
            call.name.clone(),
            call.args.clone(),
        );
        return match tokio::task::spawn_blocking(move || {
            let edit = edits::Edit::plan(&tool, &args, &path)?;
            edit.apply(&paths, &chat, &token())
        })
        .await
        {
            Ok(Ok(())) => (
                "Written in the isolated worktree. The main project has not changed.".into(),
                false,
            ),
            Ok(Err(e)) => (e, true),
            Err(_) => ("Could not apply this edit.".into(), true),
        };
    }
    if !READS.contains(&call.name.as_str()) {
        return (format!("Refused: helpers do not have {}.", call.name), true);
    }
    if matches!(call.name.as_str(), "search_web" | "read_page") {
        let result = if call.name == "search_web" {
            net.web
                .search(&crew.http, net.finder.as_mut(), s(&call.args["query"]))
                .await
                .map(|f| f.text)
        } else {
            page(&call, &net.read).await
        };
        return match result {
            Ok(t) => {
                net.read.push(t.clone());
                (t, false)
            }
            Err(e) => (e, true),
        };
    }
    let job = match typed::Job::plan(&call, step, &scope) {
        Ok(j) => j,
        Err(out) => return out,
    };
    // What the user would be asked about is nothing for a helper.
    if !job.free {
        return ("Refused: this is outside the project or may hold keys. Name it in the report, the main agent can ask the user.".into(), true);
    }
    let typed::Act::Read(path) = job.act else {
        return ("Refused: helpers only read.".into(), true);
    };
    let (name, args) = (call.name.clone(), call.args.clone());
    match tokio::task::spawn_blocking(move || typed::read(&name, &args, &path)).await {
        Ok(Ok(mut t)) => {
            if call.name == "grep" && task.tree.is_some() && !copy {
                t.push_str("\n(Your own files are shown here as they were before your changes.)");
            }
            (t, false)
        }
        Ok(Err(t)) => (t, true),
        Err(_) => ("The tool broke.".into(), true),
    }
}

/// A helper cannot ask, so it opens only what it was given or has found.
async fn page(call: &crate::stream::Call, read: &[String]) -> Result<String, String> {
    let url = web::address(s(&call.args["url"]))?;
    if !web::seen(&url, read.iter().cloned()) || web::inside(&url).await? {
        return Err("Refused: helpers only open public addresses that stood in the task or in what they found. Name it in the report.".into());
    }
    let page = web::open(&url, false).await?;
    let from = call.args["offset"].as_u64().unwrap_or(0) as usize;
    Ok(web::piece(&page, from))
}
