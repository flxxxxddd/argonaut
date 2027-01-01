//! Notices for chats nobody looks at, and planned questions.
use super::*;

const GRACE: u64 = 10 * 60_000;
#[derive(Default)]
pub(super) struct Watch {
    /// What each window shows. Empty: it never said, so it is an old one.
    seen: HashMap<u64, (Vec<String>, bool)>,
    said: HashMap<(String, &'static str), u64>,
    detached: bool,
    /// The window that was looked at last. 0 is none of them.
    last: u64,
    quiet: std::collections::HashSet<u64>,
}
impl Watch {
    pub fn detached(&mut self) {
        self.detached = true
    }
    pub fn left(&mut self, window: u64) {
        self.seen.remove(&window);
        self.quiet.remove(&window);
        if self.last == window {
            self.last = self.seen.keys().max().copied().unwrap_or_default()
        }
    }
}
impl Owner {
    pub(super) fn looks(&mut self, c: &V) {
        if c["quiet"] == true {
            self.watch.quiet.insert(protocol::asker());
        } else {
            self.watch.quiet.remove(&protocol::asker());
        }
        if c["visible"] == true || self.watch.last == 0 {
            self.watch.last = protocol::asker()
        }
        self.watch.seen.insert(
            protocol::asker(),
            (
                // Several chats may stand side by side.
                match c["chats"].as_array() {
                    Some(all) => all.iter().map(|c| s(c).to_owned()).collect(),
                    None => vec![s(&c["chat"]).to_owned()],
                },
                c["visible"] == true,
            ),
        );
    }
    /// General words only: no title, no question, no command. It may be on a locked screen.
    pub(super) fn notice(&mut self, id: &str, kind: &'static str) {
        let looked = self
            .watch
            .seen
            .values()
            .any(|(all, on)| *on && all.iter().any(|c| c == id));
        let known = self.watch.detached || !self.watch.seen.is_empty();
        if looked
            || !known
            || !self.watch.quiet.is_empty()
            || self.cfg["agent"]["notify"] == false
            || self.chats.items.get(id).is_none_or(|c| c["mute"] == true)
        {
            return;
        }
        let now = millis();
        let last = self.watch.said.insert((id.into(), kind), now);
        if last.is_some_and(|t| now.saturating_sub(t) < 10_000) {
            return;
        }
        self.watch
            .said
            .retain(|_, t| now.saturating_sub(*t) < 60_000);
        let text = match kind {
            "failed" => "A run has stopped with an error",
            "limit" => "A run has stopped at its limit",
            "waits" => "Something waits for your decision",
            _ => "An answer is ready",
        };
        let Some(last) = list(&self.chats.items[id]["messages"]).last() else {
            return;
        };
        let pending = list(&last["parts"]).last();
        let target = json!({"chat":id,"message":last["id"],"step":pending.map(|p|&p["id"]),"revision":pending.map(|p|&p["args"]["revision"]),"review":kind=="waits"});
        let tx = self.tx.clone();
        let waits = kind == "waits";
        tokio::spawn(async move {
            // It may open the chat. It never answers or approves anything.
            let out = tokio::time::timeout(
                Duration::from_secs(600),
                tokio::process::Command::from(argonaut_platform::notice::show(
                    "Argonaut",
                    text,
                    if waits { "Review" } else { "Open chat" },
                ))
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .output(),
            )
            .await;
            if let Ok(Ok(out)) = out
                && argonaut_platform::notice::pressed(&out)
            {
                let _ = tx.send(Event::Notice(target)).await;
            }
        });
    }
    pub(super) fn open_notice(&self, t: V) -> io::Result<()> {
        let Some(chat) = self.chats.items.get(s(&t["chat"])) else {
            return Ok(());
        };
        let Some(last) = list(&chat["messages"]).last() else {
            return Ok(());
        };
        if last["id"] != t["message"] || chat["mute"] == true {
            return Ok(());
        }
        if t["review"] == true
            && !list(&last["parts"]).iter().any(|p| {
                p["id"] == t["step"]
                    && p["args"]["revision"] == t["revision"]
                    && matches!(s(&p["state"]), "ask" | "question")
            })
        {
            return Ok(());
        }
        // two windows with the same chats must not both jump forward
        protocol::asked_by(self.watch.last);
        emit(json!({"show":t}))
    }
    /// After a run: the notice, and the result of a planned question.
    pub(super) fn ended(&mut self, id: &str, stopped: bool) {
        let m = list(&self.chats.items[id]["messages"]).last().unwrap();
        let kind = if !m["error"].is_null() {
            "failed"
        } else if !m["halt"].is_null() {
            "limit"
        } else {
            "ready"
        };
        let mut all = self.jobs();
        if let Some(j) = all
            .iter_mut()
            .find(|j| j["last"]["chat"] == id && j["last"]["state"] == "running")
        {
            j["last"]["state"] = json!(if stopped { "stopped" } else { kind });
            let _ = self.keep_jobs(&all);
        }
        // of several that answer the same the last one says so
        if !stopped && !self.race_goes(id) {
            self.notice(id, kind)
        }
    }
    fn jobs(&self) -> Vec<V> {
        list(&storage::read(self.paths.state.join("schedules.json")).unwrap_or_default()).to_vec()
    }
    fn keep_jobs(&self, all: &[V]) -> io::Result<()> {
        storage::store(&self.paths.state.join("schedules.json"), &json!(all))
    }
    // Pin the account and the reviewed profile. An alias retarget or changed key must not
    // send a scheduled question to a different destination, even after a restart.
    fn job_binding(&self, job: &V) -> Result<(String, String, V), String> {
        let mut profile = V::Null;
        if let Some(id) = job["profile"].as_str() {
            profile = profiles::all(&self.cfg)
                .into_iter()
                .find(|p| p["id"] == id && p["mode"] == "ask")
                .ok_or("Choose a read-only profile")?;
        }
        if let Some(dir) = job["project"].as_str() {
            let root = std::path::Path::new(dir);
            if !root.is_dir() || root.canonicalize().ok().as_deref() != Some(root) {
                return Err("Choose the project again".into());
            }
        }
        let reference = profile["model"]
            .as_str()
            .or(job["model"].as_str())
            .unwrap_or(s(&self.cfg["model"]));
        let (p, m) = config::resolve(&self.cfg, reference)?;
        let binding =
            capabilities::catalog_route(p, &m).ok_or("Check the provider of this schedule")?;
        let snapshot = compact::hash(&json!([binding, profile]));
        Ok((snapshot, format!("{}/{}", s(&p["id"]), m), profile))
    }
    pub(super) fn tick(&mut self) -> io::Result<()> {
        let now = millis();
        let mut all = self.jobs();
        let mut due = vec![];
        for j in &mut all {
            let Some(at) = j["next"].as_u64().filter(|_| j["on"] == true) else {
                continue;
            };
            if j["approved"] != schedule::seal(j)
                || j["expires"].as_u64().is_some_and(|e| e <= now)
                || !self
                    .job_binding(j)
                    .is_ok_and(|(key, _, _)| j["binding"] == key)
            {
                j["on"] = json!(false);
                continue;
            }
            if at > now {
                // The clock was set back: never wait longer than the plan says.
                if let Ok(Some(n)) = schedule::next(j, now)
                    && n < at
                    && j["skip"] != true
                    && list(&j["seen"]).iter().all(|t| *t != n)
                {
                    j["next"] = json!(n)
                }
                continue;
            }
            let mut seen = list(&j["seen"]).to_vec();
            let again = seen.iter().any(|t| *t == at);
            seen.push(json!(at));
            if seen.len() > 50 {
                seen.remove(0);
            }
            j["seen"] = json!(seen);
            j["next"] = json!(schedule::next(j, now.max(at)).ok().flatten());
            if j["next"].is_null() {
                j["on"] = json!(false)
            }
            let busy = self.busy(s(&j["last"]["chat"]));
            let why = if again {
                continue;
            } else if remove(j, "skip").is_some_and(|v| v == true) {
                "skipped"
            } else if now - at > GRACE {
                "missed"
            } else if busy {
                "still running"
            } else {
                due.push(j["id"].clone());
                continue;
            };
            j["last"] = json!({"at":at,"state":why,"chat":j["last"]["chat"]})
        }
        if all != self.jobs() {
            // On the disk before it runs: a crash may lose one run, never repeat it.
            if self.keep_jobs(&all).is_err() {
                return emit(json!({"note":"Could not save the plan, nothing was started"}));
            }
        }
        for id in due {
            self.start_job(&id)?
        }
        Ok(())
    }
    fn start_job(&mut self, id: &V) -> io::Result<()> {
        let mut all = self.jobs();
        let Some(j) = all.iter_mut().find(|j| j["id"] == *id) else {
            return Ok(());
        };
        if let Some(why) = self.broke() {
            return emit(json!({"note":why}));
        }
        let new = token();
        let at = millis();
        let Ok((key, model, profile)) = self.job_binding(j) else {
            return emit(json!({"note":"Review the model and project first"}));
        };
        if j["approved"] != schedule::seal(j)
            || j["binding"] != key
            || j["expires"].as_u64().is_some_and(|e| e <= at)
        {
            return emit(
                json!({"note":"Schedule expired or changed. Save it and approve it again"}),
            );
        }
        // Reading only, whatever was trusted elsewhere, and always with an end.
        let mut chat = json!({"id":new,"created":at,"updated":at,"title":j["title"],"named":true,"pinned":false,"model":model,"limits":j["limits"],"mode":"ask","schedule":j["id"],
            "messages":[{"id":token(),"role":"user","text":j["prompt"],"files":[],"context":[],"at":at,"mode":"ask"}]});
        if profile.is_object() {
            profiles::apply(&self.cfg, &mut chat, &profile);
        }
        chat["model"] = json!(model);
        chat["tools"] = json!(
            list(&j["tools"])
                .iter()
                .filter(|t| profile["tools"].as_array().is_none_or(|a| a.contains(*t)))
                .collect::<Vec<_>>()
        );
        chat["private"] = json!(true);
        if !j["project"].is_null() {
            chat["project"] = j["project"].clone()
        }
        j["last"] = json!({"at":at,"state":"running","chat":new});
        self.keep_jobs(&all)?;
        self.begin(chat, false)
    }
    pub(super) fn schedules(&mut self, c: &V) -> io::Result<()> {
        let mut all = self.jobs();
        let at = all.iter().position(|j| j["id"] == c["id"]);
        match (s(&c["act"]), at) {
            ("", _) => {}
            ("save", _) => {
                let mut j = match schedule::checked(&c["job"], &self.paths.home) {
                    Ok(j) => j,
                    Err(e) => return emit(json!({"note":e})),
                };
                let (binding, resolved, _) = match self.job_binding(&j) {
                    Ok(v) => v,
                    Err(e) => return emit(json!({"note":e})),
                };
                j["binding"] = json!(binding);
                j["resolved"] = json!(resolved);
                // A changed plan is a new one: it waits for a new yes.
                match all.iter().position(|o| o["id"] == j["id"]) {
                    Some(i) => {
                        let mut j = j;
                        j["last"] = all[i]["last"].clone();
                        j["seen"] = all[i]["seen"].clone();
                        all[i] = j
                    }
                    None if all.len() < 50 => all.push(j),
                    None => return emit(json!({"note":"There are 50 plans already"})),
                }
            }
            ("on", Some(i)) => {
                if c["seal"] != schedule::seal(&all[i])
                    || !self
                        .job_binding(&all[i])
                        .is_ok_and(|(key, _, _)| all[i]["binding"] == key)
                {
                    return emit(json!({"note":"The plan has changed. Look at it again"}));
                }
                all[i]["approved"] = c["seal"].clone();
                all[i]["when"]["from"] = json!(millis());
                match schedule::next(&all[i], millis()) {
                    Ok(Some(n)) => {
                        all[i]["next"] = json!(n);
                        all[i]["on"] = json!(true)
                    }
                    Ok(None) => return emit(json!({"note":"This time is over"})),
                    Err(e) => return emit(json!({"note":e})),
                }
            }
            ("off", Some(i)) => all[i]["on"] = json!(false),
            ("skip", Some(i)) => all[i]["skip"] = json!(c["on"] != false),
            ("drop", Some(i)) => {
                all.remove(i);
            }
            ("run", Some(i)) => {
                if !self.watch.detached
                    || all[i]["on"] != true
                    || c["seal"] != all[i]["approved"]
                    || all[i]["approved"] != schedule::seal(&all[i])
                {
                    return emit(json!({"note":"Look at the plan and switch it on first"}));
                }
                if self.busy(s(&all[i]["last"]["chat"])) {
                    return emit(json!({"note":"It is running already"}));
                }
                self.start_job(&c["id"])?;
                all = self.jobs()
            }
            _ => return emit(json!({"note":"There is no such plan"})),
        }
        self.keep_jobs(&all)?;
        for j in &mut all {
            j["seal"] = json!(schedule::seal(j));
            j["preview"] = json!(schedule::next(j, millis()).ok().flatten());
            remove(j, "seen");
            remove(j, "binding");
        }
        let profiles: Vec<_> = profiles::all(&self.cfg)
            .iter()
            .filter(|p| p["mode"] == "ask")
            .map(|p| pick(p, &["id", "name"]))
            .collect();
        emit(json!({"schedules":{"rows":all,"works":self.watch.detached,"profiles":profiles}}))
    }
}
