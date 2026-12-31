//! `/verify` and hooks: lists of the owner, run on request or by events.
use super::*;

#[derive(Default)]
pub(super) struct Checks {
    /// Running checks by project.
    jobs: HashMap<String, (V, tokio::task::JoinHandle<()>)>,
    log: std::collections::VecDeque<V>,
}
pub(super) struct Verified {
    chat: String,
    root: String,
    result: Option<(V, V)>,
    next: Option<V>,
}
impl Owner {
    pub(super) fn hooked(&mut self, rows: Vec<V>) -> io::Result<()> {
        for r in rows {
            emit(json!({"hooked":r}))?;
            self.checks_log.log.push_back(r);
            if self.checks_log.log.len() > 100 {
                self.checks_log.log.pop_front();
            }
        }
        Ok(())
    }
    /// Advisory events of the owner loop: nobody waits for them.
    pub(super) fn after_run(&self, id: &str, failed: bool) {
        let chat = &self.chats.items[id];
        if !Self::mode(chat).acts() {
            return;
        }
        let hooks: Vec<V> = list(&self.cfg["agent"]["hooks"]).to_vec();
        if hooks.is_empty() {
            return;
        }
        let event = if failed {
            "run_failed"
        } else {
            "run_completed"
        };
        let (paths, tx) = (self.paths.clone(), self.tx.clone());
        let facts = json!({"chat":id,"mode":Self::mode(chat).name()});
        tokio::spawn(async move {
            let fired = hooks::fire(&paths, &hooks, event, facts).await;
            if !fired.log.is_empty() {
                let _ = tx.send(Event::Hooked(fired.log)).await;
            }
        });
    }
    pub(super) fn hooks(&mut self, c: &V) -> io::Result<()> {
        let mut own = list(&self.cfg["agent"]["hooks"]).to_vec();
        let at = own.iter().position(|h| h["id"] == c["id"]);
        match (s(&c["act"]), at) {
            ("", _) => {}
            ("save", _) => {
                let mut h = match hooks::checked(&c["hook"]) {
                    Ok(h) => h,
                    Err(e) => return emit(json!({"note":e})),
                };
                // Written down is not switched on.
                h["on"] = json!(false);
                match own.iter().position(|o| o["id"] == h["id"]) {
                    Some(i) => own[i] = h,
                    None if own.len() < 30 => own.push(h),
                    None => return emit(json!({"note":"There are 30 hooks already"})),
                }
            }
            ("drop", Some(i)) => {
                own.remove(i);
            }
            ("on", Some(i)) => {
                if c["seal"] != hooks::seal(&own[i]) {
                    return emit(json!({"note":"The hook has changed. Look at it again"}));
                }
                own[i]["approved"] = c["seal"].clone();
                own[i]["on"] = json!(true)
            }
            ("off", Some(i)) => own[i]["on"] = json!(false),
            ("test", Some(i)) => {
                let (h, paths, tx) = (own[i].clone(), self.paths.clone(), self.tx.clone());
                if c["seal"] != hooks::seal(&h) {
                    return emit(json!({"note":"The hook has changed. Look at it again"}));
                }
                tokio::spawn(async move {
                    let data = json!({"event":h["event"],"id":token(),"test":true});
                    let row = hooks::one(&paths, &h, &data).await;
                    let _ = tx.send(Event::Hooked(vec![row])).await;
                });
                return Ok(());
            }
            _ => return emit(json!({"note":"There is no such hook"})),
        }
        if own != list(&self.cfg["agent"]["hooks"]) {
            let mut next = self.cfg.clone();
            next["agent"]["hooks"] = json!(own);
            self.commit(next)?;
        }
        let mut rows = hooks::all(&self.cfg);
        for r in &mut rows {
            r["seal"] = json!(hooks::seal(r))
        }
        emit(json!({"hooks":{"rows":rows,"events":hooks::EVENTS,"log":self.checks_log.log}}))
    }
    fn shown_checks(&self, root: &str) -> io::Result<()> {
        let mut v = verify::load(&self.paths, root);
        let path = std::path::PathBuf::from(root);
        let running = self.checks_log.jobs.get(root).map(|(id, _)| id.clone());
        let offers = verify::offers(&path, list(&v["recipes"]));
        let tx = self.tx.clone();
        let root = root.to_owned();
        tokio::task::spawn_blocking(move || {
            let now = verify::revision(&path);
            let results = remove(&mut v, "results").unwrap_or_default();
            for r in v["recipes"].as_array_mut().into_iter().flatten() {
                let mut last = results[s(&r["id"])].clone();
                if last.is_object() {
                    // Another state of the project, or another command: the old word counts no more.
                    if last["revision"] != json!(now) || last["seal"] != json!(compact::hash(r)) {
                        last["stale"] = json!(true)
                    }
                    r["last"] = last
                }
                r["running"] = json!(running.as_ref() == Some(&r["id"]))
            }
            let _ = tx.blocking_send(Event::Say(
                json!({"verify":{"root":root,"rows":v["recipes"],"offers":offers,"revision":now}}),
            ));
        });
        Ok(())
    }
    pub(super) fn verify(&mut self, c: &V) -> io::Result<()> {
        let chat = self
            .chats
            .items
            .get(s(&c["chat"]))
            .cloned()
            .unwrap_or(V::Null);
        let Some(root) = chat["project"].as_str().map(str::to_owned) else {
            return emit(json!({"note":"Choose the project of this chat first"}));
        };
        let mut v = verify::load(&self.paths, &root);
        match s(&c["act"]) {
            "" => {}
            "save" => {
                let r = match verify::checked(&c["check"], std::path::Path::new(&root)) {
                    Ok(r) => r,
                    Err(e) => return emit(json!({"note":e})),
                };
                let rows = v["recipes"].as_array_mut().unwrap();
                match rows.iter().position(|o| o["id"] == r["id"]) {
                    Some(i) => rows[i] = r,
                    None if rows.len() < 40 => rows.push(r),
                    None => return emit(json!({"note":"There are 40 checks already"})),
                }
                if let Err(e) = verify::save(&self.paths, &root, &v) {
                    return emit(json!({"note":e}));
                }
            }
            "drop" => {
                v["recipes"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|r| r["id"] != c["id"]);
                if let Err(e) = verify::save(&self.paths, &root, &v) {
                    return emit(json!({"note":e}));
                }
            }
            "run" => {
                if policy::Mode::of(&chat["mode"]) == policy::Mode::Plan
                    || Self::mode(&chat) == policy::Mode::Plan && self.busy(s(&c["chat"]))
                {
                    return emit(json!({"note":"Checks do not run in plan mode"}));
                }
                if self.checks_log.jobs.contains_key(&root) {
                    return emit(json!({"note":"Checks of this project are running"}));
                }
                let ids = list(&c["ids"]);
                let rows: Vec<V> = list(&v["recipes"])
                    .iter()
                    .filter(|r| ids.contains(&r["id"]))
                    .cloned()
                    .collect();
                if rows.is_empty() {
                    return emit(json!({"note":"Choose a check"}));
                }
                let (paths, tx) = (self.paths.clone(), self.tx.clone());
                let first = rows[0]["id"].clone();
                let source = if chat["private"] == true {
                    String::new()
                } else {
                    s(&chat["id"]).to_owned()
                };
                let place = root.clone();
                let job = tokio::spawn(async move {
                    for (i, r) in rows.iter().enumerate() {
                        let path = std::path::PathBuf::from(&place);
                        let look = |p: std::path::PathBuf| async move {
                            tokio::task::spawn_blocking(move || verify::revision(&p))
                                .await
                                .ok()
                                .flatten()
                        };
                        let before = look(path.clone()).await;
                        // Revalidate the canonical directory at dispatch (a checkout can change it).
                        let done = match verify::checked(r, &path).and_then(|current| {
                            if current["dir"] == r["dir"] {
                                jobs::argv(&r["argv"])
                            } else {
                                Err("The check directory changed".into())
                            }
                        }) {
                            Ok(argv) => {
                                jobs::run(
                                    &paths,
                                    &argv,
                                    &path.join(s(&r["dir"])),
                                    r["timeout"].as_u64().unwrap_or(600),
                                    "",
                                )
                                .await
                            }
                            Err(e) => jobs::Done {
                                code: None,
                                output: e,
                                seconds: 0.,
                            },
                        };
                        let after = look(path).await;
                        let mut result = json!({"state":match done.code { Some(0) => "passed", Some(_) => "failed", None => "broken" },"code":done.code,"seconds":(done.seconds*10.).round()/10.,"at":millis(),"output":done.output,"seal":compact::hash(r),"revision":after});
                        if before != after {
                            // Someone wrote meanwhile: what was tested is not what is there.
                            result["changed"] = json!(true);
                            if r["edits"] != true {
                                result["revision"] = json!("mixed")
                            }
                        }
                        let _ = tx
                            .send(Event::Verified(Verified {
                                chat: source.clone(),
                                root: place.clone(),
                                result: Some((r["id"].clone(), result)),
                                next: rows.get(i + 1).map(|r| r["id"].clone()),
                            }))
                            .await;
                    }
                });
                self.checks_log.jobs.insert(root.clone(), (first, job));
            }
            "stop" => {
                if let Some((id, job)) = self.checks_log.jobs.remove(&root) {
                    job.abort();
                    return self.verified(Verified {
                        chat: String::new(),
                        root,
                        result: Some((
                            id,
                            json!({"state":"stopped","code":null,"at":millis(),"output":""}),
                        )),
                        next: None,
                    });
                }
            }
            _ => return emit(json!({"note":"Unknown or invalid command"})),
        }
        self.shown_checks(&root)
    }
    pub(super) fn verified(&mut self, d: Verified) -> io::Result<()> {
        if let Some((id, result)) = d.result {
            let mut v = verify::load(&self.paths, &d.root);
            v["results"][s(&id)] = result;
            if let Err(e) = verify::save(&self.paths, &d.root, &v) {
                emit(json!({"note":e}))?
            } else if let Some(chat) = self.chats.items.get(&d.chat)
                && chat["private"] != true
                && chat["project"] == d.root
                && let Some(recipe) = list(&v["recipes"]).iter().find(|r| r["id"] == id)
                && let Some(fact) = memory::checked(
                    &self.paths,
                    &self.cfg,
                    &d.root,
                    recipe,
                    &v["results"][s(&id)],
                )
            {
                self.preview.invalidate();
                emit(json!({"learned":{"chat":d.chat,"root":d.root,"fact":fact}}))?;
            }
        }
        match d.next {
            Some(next) => {
                if let Some(job) = self.checks_log.jobs.get_mut(&d.root) {
                    job.0 = next
                }
            }
            None => {
                self.checks_log.jobs.remove(&d.root);
            }
        }
        self.shown_checks(&d.root)
    }
}
