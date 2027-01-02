mod bring;
mod care;
mod checks;
mod decide;
mod effort;
mod film;
mod git;
mod ideas;
mod inspect;
mod keep;
mod know;
mod link;
mod moves;
mod named;
mod pieces;
mod purse;
mod queue;
mod race;
mod run;
mod screens;
pub(crate) use run::GO_ON;
mod search;
mod servers;
mod shell;
mod short;
mod traces;
mod turn;
mod twin;
mod view;
mod watch;
mod workers;
mod worktree;
use crate::{
    protocol::emit,
    providers::{self, Checked},
    storage::Paths,
    *,
};
use std::{collections::HashMap, io, sync::Arc, time::Duration};
use tokio::sync::mpsc;
struct Reply {
    seq: u64,
    id: String,
    fetch: bool,
    original: V,
    url: String,
    result: Result<Checked, String>,
}
enum Event {
    Say(V),
    Notice(V),
    Folded(view::Folded),
    Told(pieces::Told),
    Pieces(String, bool, tokio::sync::oneshot::Sender<V>),
    Aside(String, accounting::Entry),
    Planned(u64, V, Result<Option<V>, String>, Option<accounting::Entry>),
    Inspected(u64, V),
    Found(u64, V),
    Quick(u64, V),
    Spent(Option<accounting::Entry>),
    Hooked(Vec<V>),
    Verified(checks::Verified),
    Title(String, V, String, Option<accounting::Entry>),
    Turn(turn::Update),
    ByHand(shell::Over),
    Prepared(V, String, u64, Result<V, String>),
    Pasted(V),
    Account(V, xvii::Update, bool),
    Watch,
    Command(V),
    Joined(u64),
    Left(u64),
    Tick,
    End,
    Checked(Reply),
    Link(link::Joined),
    Ideas(u64, Box<crate::ideas::Facts>),
    Named(u64, V, Option<crate::mentions::Listing>),
    /// said to one window only
    Answer(u64, V),
    Brought(u64, bring::Brought),
    Raced(Box<race::Ready>),
    Moves(moves::Step),
}
struct Owner {
    /// The client can take the changed end of a message instead of all of it.
    deltas: bool,
    typed: bool,
    preview: inspect::Preview,
    plan: view::Plan,
    /// Chats of which a piece is being told, and who waits for it.
    telling: HashMap<String, Vec<tokio::sync::oneshot::Sender<V>>>,
    checks_log: checks::Checks,
    board: terminal::Board,
    eyes: crate::screens::Screens,
    watch: watch::Watch,
    mcp: mcp::Pool,
    /// Which window waits for the next preview, search and quick answer.
    asked: [u64; 3],
    search: search::Search,
    compatibility: generation::Compatibility,
    // Quick actions belong to no chat; this counts since the agent started.
    spent: V,
    short_id: u64,
    short: Option<tokio::task::JoinHandle<()>>,
    queue: queue::Queue,
    link: link::Link,
    ideas: ideas::Ideas,
    ledger: spending::Ledger,
    /// the files of the project that was asked about last; while they are read, who waits for them
    listing: Option<crate::mentions::Listing>,
    lists: Option<Option<V>>,
    /// questions to several models that are still being prepared
    races: Vec<String>,
    /// steps in a repository go one after another
    git: Arc<std::sync::Mutex<()>>,
    chats: chats::Chats,
    refreshing: bool,
    add_pending: bool,
    timer: Option<tokio::task::JoinHandle<()>>,
    paths: Paths,
    cfg: V,
    tx: mpsc::Sender<Event>,
    http: reqwest::Client,
    seq: u64,
    checks: HashMap<(String, bool), tokio::task::JoinHandle<()>>,
    versions: HashMap<(String, bool), u64>,
}
impl Owner {
    fn refresh(&mut self, add: bool) {
        if self.refreshing {
            self.add_pending |= add;
            return;
        }
        self.refreshing = true;
        let tx = self.tx.clone();
        let paths = self.paths.clone();
        let cfg = self.cfg.clone();
        let http = self.http.clone();
        tokio::spawn(async move {
            let result = xvii::refresh(paths, &cfg, &http, add).await;
            let _ = tx.send(Event::Account(cfg, result, add)).await;
        });
    }
    fn account(&mut self, original: V, update: xvii::Update, add: bool) -> io::Result<()> {
        self.refreshing = false;
        let stale = config::provider(&original, "xvii") != config::provider(&self.cfg, "xvii")
            || original["xvii"] != self.cfg["xvii"];
        let key = matches!(&update, xvii::Update::Key(_));
        let mut next = self.cfg.clone();
        if stale {
            if let xvii::Update::Key(v) = update {
                next["xvii_made"] = v
            }
        } else if let Some(note) = xvii::apply(&mut next, update, add) {
            emit(json!({"note":note}))?
        }
        if next != self.cfg && !self.commit(next)? {
            return Ok(());
        }
        if self.add_pending || key && !stale {
            let pending = std::mem::take(&mut self.add_pending);
            self.refresh(pending)
        } else {
            let tx = self.tx.clone();
            let delay =
                if self.cfg["xvii"].get("off").is_some() && self.cfg["xvii"].get("why").is_none() {
                    300
                } else {
                    20
                };
            self.timer = Some(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(delay)).await;
                let _ = tx.send(Event::Watch).await;
            }))
        }
        Ok(())
    }
    fn commit(&mut self, next: V) -> io::Result<bool> {
        if storage::store(&self.paths.config, &next).is_err() {
            emit(json!({"note":"Could not save settings"}))?;
            return Ok(false);
        }
        if next["providers"] != self.cfg["providers"] {
            self.compatibility = generation::Compatibility::default()
        }
        if next["providers"] != self.cfg["providers"]
            || next["aliases"] != self.cfg["aliases"]
            || (next["xvii"] != self.cfg["xvii"] && self.preview.xvii)
        {
            self.preview.invalidate();
        }
        self.cfg = next;
        emit(json!({"config":config::shown(&self.cfg)}))?;
        Ok(true)
    }
    fn check(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["id"]).to_owned();
        let fetch = c["do"] == "fetch";
        let original = config::provider(&self.cfg, &id)
            .cloned()
            .unwrap_or_default();
        let p = if fetch {
            original.clone()
        } else {
            let url = config::tidy(s(&c["url"]));
            let key = if !s(&c["key"]).is_empty() {
                s(&c["key"])
            } else if original["url"] == url {
                s(&original["key"])
            } else {
                ""
            };
            json!({"type":c["type"],"key":key,"url":url})
        };
        let url = s(&p["url"]).to_owned();
        let tag = (id.clone(), fetch);
        if let Some(job) = self.checks.remove(&tag) {
            job.abort()
        }
        if self.checks.len() >= 16 {
            return emit(
                json!({"checked":{"id":id,"ok":false,"text":"Too many pending checks","url":url}}),
            );
        }
        self.seq += 1;
        let seq = self.seq;
        self.versions.insert(tag.clone(), seq);
        let tx = self.tx.clone();
        let client = self.http.clone();
        self.checks.insert(
            tag,
            tokio::spawn(async move {
                let result =
                    tokio::time::timeout(Duration::from_secs(30), providers::check(&client, p))
                        .await
                        .unwrap_or_else(|_| Err("the server did not answer in time".into()));
                let _ = tx
                    .send(Event::Checked(Reply {
                        seq,
                        id,
                        fetch,
                        original,
                        url,
                        result,
                    }))
                    .await;
            }),
        );
        Ok(())
    }
    fn checked(&mut self, r: Reply) -> io::Result<()> {
        let tag = (r.id.clone(), r.fetch);
        if self.versions.get(&tag) != Some(&r.seq) {
            return Ok(());
        }
        self.versions.remove(&tag);
        self.checks.remove(&tag);
        let mut data = json!({"id":r.id,"url":r.url,"ok":false});
        if r.fetch {
            data["fetched"] = json!(true)
        }
        if config::provider(&self.cfg, &r.id) != (!r.original.is_null()).then_some(&r.original) {
            data["text"] = json!("Server settings changed. Check again.")
        } else {
            match r.result {
                Err(e) => data["text"] = json!(e),
                Ok(got) => {
                    data["ok"] = json!(true);
                    data["text"] = json!(got.text);
                    data["url"] = json!(got.url);
                    if r.fetch {
                        let mut next = self.cfg.clone();
                        if let Some(p) = next["providers"]
                            .as_array_mut()
                            .and_then(|a| a.iter_mut().find(|p| p["id"] == r.id))
                        {
                            if p["url"] != got.url {
                                config::invalidate_limits(p);
                            }
                            p["url"] = json!(got.url);
                            if !got.models.is_empty() {
                                providers::put_models(p, got.models)
                            } else if let Some(models) = p["models"].as_array_mut() {
                                for model in models {
                                    remove(model, "pricing");
                                    remove(model, "reasoning");
                                }
                            }
                            if !self.commit(next)? {
                                data["ok"] = json!(false);
                                data["text"] = json!("Could not save settings")
                            }
                        }
                    }
                }
            }
        }
        emit(json!({"checked":data}))
    }
    /// Everything a new window needs before it asks for a chat.
    fn greet(&self) -> io::Result<()> {
        emit(json!({"config":config::shown(&self.cfg)}))?;
        if protocol::Hub::get().is_some() || std::env::var("ARGONAUT_CONTEXT").as_deref() == Ok("1")
        {
            emit(view::engine(&self.cfg))?;
        }
        self.chats.rows()?;
        emit(
            json!({"draft":storage::read(self.paths.state.join("draft.json")).unwrap_or_else(|_|json!({"text":"","files":[]}))}),
        )
    }
    fn command(&mut self, c: V) -> io::Result<()> {
        if c["do"] == "context-limit" {
            return self.set_limit(&c);
        }
        if matches!(
            s(&c["do"]),
            "compact" | "compact-apply" | "compact-undo" | "compact-mode"
        ) {
            return self.compact(&c);
        }
        if matches!(s(&c["do"]), "capabilities" | "effort" | "cache") {
            return self.tune(&c);
        }
        if matches!(s(&c["do"]), "doctor" | "handoff" | "handoff-create") {
            return self.care(&c);
        }
        if c["do"] == "hello" {
            self.deltas = c["deltas"] == true;
            self.typed = c["tools"] == true;
            let mut hello = json!({"deltas":self.deltas,"tools":self.typed,"shells":true,"ideas":true,"recipes":true,"git":true,"bring":true,"race":true,"film":true,"screens":true});
            if let Some(hub) = protocol::Hub::get() {
                // One old window decides for all: everyone understands whole messages.
                self.deltas = hub.deltas(protocol::asker(), self.deltas);
                self.typed = true;
                hello["v"] = json!(1);
                hello["at"] = hub.since(
                    protocol::asker(),
                    s(&c["epoch"]),
                    c["since"].as_u64().unwrap_or(u64::MAX),
                );
            }
            return emit(json!({"hello":hello}));
        }
        let waits = self.chats.items.get(s(&c["chat"])).is_some_and(race::runs);
        match s(&c["do"]) {
            "send" if waits => return queue::restore(&c, race::FIRST),
            "edit" | "fork" | "project" | "model" | "plan" | "handoff-create" if waits => {
                return emit(json!({"note":race::FIRST}));
            }
            "race" => return self.race(&c),
            "answer" | "plan" | "reply-draft" => return self.decide(&c),
            "project" => return self.project(&c),
            "mode" => return self.choose(&c),
            "watch" => {
                self.looks(&c);
                return Ok(());
            }
            "mcp" => return self.servers(&c),
            "workers" => return self.crew(&c),
            "helper" => return self.helper(&c),
            "web" => return self.online(&c),
            "fence" => return self.fence(&c),
            "access" => return self.access(&c),
            "link" => return self.linked(&c),
            "ideas" => return self.ideas(&c),
            "spending" => return self.spending(&c),
            "paths" => return self.nameable(&c),
            "recipes" => return self.recipes(&c),
            "git" => return self.git(&c),
            "film" => return self.film(&c),
            "screens" => return self.screens(&c),
            "screen" => return self.screen(&c),
            "bring" => return self.bring(&c),
            "tiles" => {
                let of = |id: &V| self.chats.items.get(s(id)).map(tiles::tile);
                let tiles: Vec<_> = list(&c["chats"]).iter().take(60).filter_map(of).collect();
                return emit(json!({"tiles":tiles}));
            }
            "schedules" => return self.schedules(&c),
            "mute" => {
                if let Some(mut chat) = self.chats.items.get(s(&c["chat"])).cloned() {
                    chat["mute"] = json!(c["on"] == true);
                    self.chats.save(&chat)?;
                    self.chats.items.insert(s(&c["chat"]).into(), chat);
                    return emit(json!({"mute":{"chat":c["chat"],"on":c["on"]==true}}));
                }
                return Ok(());
            }
            "notify" => {
                let mut next = self.cfg.clone();
                next["agent"]["notify"] = json!(c["on"] == true);
                self.commit(next)?;
                return Ok(());
            }
            "terminal" | "terminal-input" | "terminal-size" => {
                let step = s(&c["step"]);
                let shown = match s(&c["do"]) {
                    "terminal-input" => {
                        return match self.board.input(step, s(&c["data"])) {
                            Ok(()) => Ok(()),
                            Err(e) => emit(json!({"note":e})),
                        };
                    }
                    "terminal-size" => self.board.size(
                        step,
                        c["cols"].as_u64().unwrap_or(90),
                        c["rows"].as_u64().unwrap_or(24),
                    ),
                    _ => self.board.viewport(step, c["top"].as_u64()),
                };
                // a shell beside the chats may be on its way, and says itself when it ends
                if shown.is_none() && s(&c["chat"]).is_empty() {
                    return Ok(());
                }
                return emit(shown.unwrap_or_else(
                    || json!({"terminal":{"chat":c["chat"],"step":step,"ended":true}}),
                ));
            }
            "shell" | "shell-open" | "shell-close" => return self.shell(&c),
            "verify" => return self.verify(&c),
            "hooks" => return self.hooks(&c),
            "instructions" | "skills" | "memory" | "profiles" | "profile-save" | "profile-drop" => {
                return self.know(&c);
            }
            "copies" => {
                if let Some(max) = c.get("limitBytes") {
                    if !(max.is_null() || max.is_u64())
                        || c.get("days").is_some()
                        || !(self.cfg["agent"].is_null() || self.cfg["agent"].is_object())
                    {
                        return emit(
                            json!({"note":"Set a non-negative checkpoint limit or clear it separately from deletion"}),
                        );
                    }
                    let Ok(_lock) = edits::checkpoint_lock(&self.paths.state) else {
                        return emit(json!({"note":"Cannot lock checkpoint storage"}));
                    };
                    let mut next = self.cfg.clone();
                    next["agent"]["checkpointBytes"] = max.clone();
                    if !self.commit(next)? {
                        return emit(json!({"note":"Could not save the checkpoint limit"}));
                    }
                }
                // Never by itself, and never what is younger than a day.
                let before = c["days"]
                    .as_u64()
                    .filter(|d| *d > 0)
                    .map(|d| millis().saturating_sub(d.saturating_mul(86_400_000)));
                let copies = edits::copies(&self.paths, &|id| self.busy(id), before);
                return emit(json!({"copies":copies}));
            }
            "changes" | "undo" => return self.changes(&c),
            "fork" | "export" => return self.copy(&c),
            _ => {}
        }
        if matches!(s(&c["do"]), "pause" | "resume" | "limits") {
            return self.drive(&c);
        }
        if let Some(i) = ["inspect", "find", "quick"]
            .iter()
            .position(|k| c["do"] == *k)
        {
            self.asked[i] = protocol::asker()
        }
        if c["do"] == "inspect" {
            return self.inspect(&c);
        }
        if matches!(
            s(&c["do"]),
            "send" | "retry" | "edit" | "wipe" | "delete" | "open" | "model"
        ) {
            self.preview.invalidate()
        }
        if c["do"] == "usage" {
            let report = self.chats.items.get(s(&c["chat"])).map(|chat| {
                let mut report = accounting::report(chat);
                report["quick"] = accounting::summary(&self.spent);
                report
            });
            return emit(json!({"usage":report}));
        }
        if c["do"] == "find" {
            self.search.submit(s(&c["q"]), &self.chats);
            return Ok(());
        }
        if matches!(s(&c["do"]), "wipe" | "delete" | "edit" | "retry") {
            self.search.invalidate();
            // what goes was paid all the same
            for (id, chat) in &self.chats.items {
                if c["do"] == "wipe" || *id == s(&c["chat"]) {
                    self.ledger.keep(chat)
                }
            }
        }
        if matches!(s(&c["do"]), "quick" | "quick-stop") {
            self.quick(&c);
            return Ok(());
        }
        if self.control(&c)? {
            return Ok(());
        }
        if c["do"] == "paste" {
            let paths = self.paths.clone();
            let tx = self.tx.clone();
            tokio::spawn(async move {
                let _ = tx
                    .send(Event::Pasted(attachments::paste(&paths).await))
                    .await;
            });
            return Ok(());
        }
        match s(&c["do"]) {
            "delete" => {
                self.race_left(s(&c["chat"]));
                let (eyes, id) = (self.eyes.clone(), s(&c["chat"]).to_owned());
                tokio::spawn(async move { eyes.close_of(&id).await });
            }
            "wipe" => {
                self.races_gone();
                let eyes = self.eyes.clone();
                tokio::spawn(async move { eyes.close_all().await });
            }
            _ => {}
        }
        match self.chats.command(&c) {
            Ok(true) => return Ok(()),
            Err(_) => return emit(json!({"note":"Could not update chat storage"})),
            _ => {}
        }
        if c["do"] == "xvii" {
            if let Some(timer) = self.timer.take() {
                timer.abort()
            }
            self.refresh(c["add"] == true);
            return Ok(());
        }
        if matches!(s(&c["do"]), "check" | "fetch") {
            return self.check(&c);
        }
        let mut next = self.cfg.clone();
        let Ok(saved) = config::change(&mut next, &c) else {
            return emit(json!({"note":"Unknown or invalid command"}));
        };
        if self.commit(next)?
            && let Some(id) = saved
        {
            emit(json!({"saved":id}))?
        }
        Ok(())
    }
}
pub fn serve(paths: Paths, detached: bool) -> io::Result<()> {
    storage::private(&paths.state)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(paths.state.join(".writer"))?;
    lock.try_lock()
        .map_err(|_| io::Error::other("chat store is already open"))?;
    let cfg = config::load(&paths)?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let _guard = rt.enter();
    let (tx, mut rx) = mpsc::channel(64);
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let end = tx.clone();
    tokio::spawn(async move {
        term.recv().await;
        let _ = end.send(Event::End).await;
    });
    let mut owner = Owner {
        deltas: false,
        typed: false,
        preview: inspect::Preview::default(),
        plan: view::Plan::default(),
        checks_log: checks::Checks::default(),
        board: terminal::Board::default(),
        eyes: crate::screens::Screens::new(&paths),
        watch: watch::Watch::default(),
        mcp: mcp::Pool::default(),
        asked: [0; 3],
        search: search::Search::start(tx.clone()),
        compatibility: generation::Compatibility::default(),
        telling: HashMap::new(),
        spent: json!({}),
        short_id: 0,
        short: None,
        queue: queue::Queue::default(),
        link: link::Link::default(),
        ideas: ideas::Ideas::default(),
        ledger: spending::Ledger::load(&paths.state),
        listing: None,
        git: Arc::default(),
        lists: None,
        races: vec![],
        chats: chats::Chats::load(&paths.state)?,
        refreshing: false,
        add_pending: false,
        timer: None,
        paths,
        cfg,
        tx: tx.clone(),
        http: providers::client().map_err(io::Error::other)?,
        seq: 0,
        checks: HashMap::new(),
        versions: HashMap::new(),
    };
    if detached {
        owner.watch.detached();
        owner.typed = true;
        owner.deltas = true;
        let listener = daemon::listen()?;
        daemon::accept(listener, {
            let tx = tx.clone();
            move |call| {
                tx.blocking_send(match call {
                    daemon::Call::Joined(id) => Event::Joined(id),
                    daemon::Call::Said(c) => Event::Command(c),
                    daemon::Call::Left(id) => Event::Left(id),
                })
                .is_ok()
            }
        });
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(20));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                if tx.send(Event::Tick).await.is_err() {
                    break;
                }
            }
        });
    } else {
        owner.greet()?;
        std::thread::spawn(move || {
            protocol::input(|v| tx.blocking_send(Event::Command(v)).is_ok());
            let _ = tx.blocking_send(Event::End);
        });
    }
    owner.refresh(false);
    owner.sweep();
    owner.link_start();
    while let Some(event) = rx.blocking_recv() {
        protocol::asked_by(match &event {
            Event::Command(c) | Event::Prepared(c, ..) | Event::Planned(_, c, ..) => {
                c["_window"].as_u64().unwrap_or(0)
            }
            Event::Joined(id)
            | Event::Ideas(id, _)
            | Event::Named(id, ..)
            | Event::Brought(id, _)
            | Event::Answer(id, _) => *id,
            Event::Inspected(..) => owner.asked[0],
            Event::Found(..) => owner.asked[1],
            Event::Quick(..) => owner.asked[2],
            _ => 0,
        });
        match event {
            Event::Joined(_) => owner.greet()?,
            Event::Left(id) => {
                owner.watch.left(id);
                owner.eyes.left(id);
                // The rest may understand deltas now.
                if let Some(hub) = protocol::Hub::get() {
                    owner.deltas = hub.deltas(id, true)
                }
            }
            Event::Tick => {
                let (eyes, busy) = (owner.eyes.clone(), owner.working());
                tokio::spawn(async move { eyes.sweep(|id| busy.iter().any(|b| b == id)).await });
                owner.tick()?
            }
            Event::Inspected(n, data) => {
                if n == owner.preview.generation {
                    emit(json!({"inspection":data}))?
                }
            }
            Event::Found(n, data) => {
                if owner.search.current(n) {
                    emit(json!({"found":data}))?
                }
            }
            Event::Quick(seq, data) => {
                if owner.short_id == seq {
                    emit(json!({"quick":data}))?
                }
            }
            Event::Say(v) | Event::Answer(_, v) => emit(v)?,
            Event::Brought(_, b) => owner.brought(b)?,
            Event::Notice(t) => owner.open_notice(t)?,
            Event::Hooked(rows) => owner.hooked(rows)?,
            Event::Verified(done) => owner.verified(done)?,
            Event::Folded(f) => owner.folded(f)?,
            Event::Told(t) => owner.told(t)?,
            Event::Pieces(id, wait, reply) => owner.pieces(&id, wait, reply),
            Event::Aside(id, entry) => owner.aside(&id, entry)?,
            Event::Planned(n, c, result, entry) => owner.planned(n, c, result, entry)?,
            Event::Spent(entry) => {
                if let Some(entry) = entry {
                    owner.ledger.aside("", &entry);
                    accounting::record(&mut owner.spent, entry)
                }
            }
            Event::Title(id, first, title, entry) => owner.named(id, first, title, entry)?,
            Event::Turn(u) => owner.update(u)?,
            Event::ByHand(o) => owner.by_hand_over(o)?,
            Event::Prepared(c, id, generation, result) => {
                owner.prepared(c, id, generation, result)?
            }
            Event::Pasted(files) => emit(json!({"pasted":files}))?,
            Event::Watch => owner.refresh(false),
            Event::Account(original, update, add) => owner.account(original, update, add)?,
            Event::End => {
                owner.shutdown();
                // browsers, servers and phones that were started here do not outlive it
                let eyes = owner.eyes.clone();
                let most = Duration::from_secs(4);
                let _ = rt.block_on(async { tokio::time::timeout(most, eyes.close_all()).await });
                break;
            }
            Event::Command(mut c) => {
                let req = remove(&mut c, "req");
                let window = c["_window"].as_u64();
                if let (Some(hub), Some(id), Some(req)) =
                    (protocol::Hub::get(), window, req.as_ref())
                    && !hub.first(id, req)
                {
                    emit(json!({"ack":req,"ignored":true}))?;
                    continue;
                }
                owner.command(c)?;
                if let (Some(req), Some(_)) = (req, window) {
                    emit(json!({"ack":req}))?
                }
            }
            Event::Checked(r) => owner.checked(r)?,
            Event::Link(j) => owner.link_news(j)?,
            Event::Ideas(_, facts) => owner.thought(*facts)?,
            Event::Named(_, answer, l) => owner.listed(answer, l)?,
            Event::Raced(ready) => owner.raced(*ready)?,
            Event::Moves(m) => owner.moves(m)?,
        }
        owner.link_step();
    }
    Ok(())
}
