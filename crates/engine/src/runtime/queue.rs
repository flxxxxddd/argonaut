use super::turn::{Point, Update};
use super::*;
use std::collections::VecDeque;
use tokio::sync::oneshot;
pub(super) const FENCELESS: &str =
    "Free mode needs a project and a fence that works here: see settings, agent";
/// A step that waits for a yes.
pub(super) struct Wait {
    step: String,
    /// a trusted chat does it without one
    plain: bool,
    /// free mode does
    within: bool,
    ack: oneshot::Sender<bool>,
}
impl Wait {
    pub(super) fn go(self) {
        let _ = self.ack.send(true);
    }
}
pub(super) struct Active {
    task: tokio::task::JoinHandle<()>,
    pub(super) wait: Option<Wait>,
    pub(super) pause: bool,
    pub(super) question: Option<(String, oneshot::Sender<V>)>,
    pub(super) shown: V,
    /// the step after which the project of the chat is the folder that one worked in
    pub(super) follows: Option<String>,
}
pub(super) enum End {
    Done,
    Stopped,
    Paused,
}
#[derive(Default)]
pub(super) struct Queue {
    pub(super) active: HashMap<String, Active>,
    generations: HashMap<String, u64>,
    waiting: VecDeque<(V, u64)>,
    preparing: bool,
}
/// What a question takes along beside its words.
pub(super) fn dress(chat: &V, c: &V, m: &mut V) {
    // An approved handoff goes along with the first question, once.
    if let Some(h) = chat
        .get("handoff")
        .filter(|_| list(&chat["messages"]).is_empty())
    {
        let text = format!(
            "Handed over from an earlier chat, approved by the user:\n{}",
            s(&h["text"])
        );
        if m["context"].is_null() {
            m["context"] = json!([])
        }
        m["context"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"name":"handoff","text":text}))
    }
    if c["mode"].is_string() {
        m["mode"] = json!(policy::Mode::of(&c["mode"]).name())
    }
    if !s(&c["effort"]).is_empty() {
        m["effort"] = c["effort"].clone()
    }
}
/// What a chat is called until a model finds a name for it.
pub(super) fn first_title(question: &V) -> String {
    [s(&question["text"]), s(&question["files"][0]["name"])]
        .into_iter()
        .find_map(|v| v.lines().find(|l| !l.trim().is_empty()))
        .map_or("new chat".into(), |l| chats::first_words(l, 60))
}
fn last(c: &mut V) -> &mut V {
    c["messages"].as_array_mut().unwrap().last_mut().unwrap()
}
pub(super) fn restore(c: &V, note: &str) -> io::Result<()> {
    let mut back =
        json!({"text":s(&c["text"]).trim(),"files":list(&c["files"]),"with":list(&c["with"])});
    for k in ["effort", "pointed"] {
        if c.get(k).is_some() {
            back[k] = c[k].clone()
        }
    }
    emit(json!({"back":back,"note":note}))
}
impl Owner {
    fn prepare_next(&mut self) {
        if self.queue.preparing {
            return;
        }
        let Some((c, generation)) = self.queue.waiting.pop_front() else {
            return;
        };
        self.queue.preparing = true;
        let tx = self.tx.clone();
        let paths = self.paths.clone();
        tokio::spawn(async move {
            let id = if s(&c["chat"]).is_empty() {
                token()
            } else {
                s(&c["chat"]).to_owned()
            };
            let result = attachments::prepare(&paths, &id, &c).await;
            let _ = tx.send(Event::Prepared(c, id, generation, result)).await;
        });
    }
    pub(super) fn prepared(
        &mut self,
        c: V,
        id: String,
        generation: u64,
        result: Result<V, String>,
    ) -> io::Result<()> {
        self.queue.preparing = false;
        self.prepare_next();
        let user = match result {
            Ok(mut m) => {
                let chat = self.chats.items.get(&id).unwrap_or(&V::Null);
                dress(chat, &c, &mut m);
                // what was opened before the first question is known under another name
                let own = match s(&c["chat"]) {
                    "" => s(&c["draft"]),
                    _ => &id,
                };
                if let Some(open) = self.eyes.words(own).filter(|_| self.typed) {
                    m["screens"] = json!(open)
                }
                // a follow-up waits for an answer that is not over yet
                let back = film::put_back(&self.paths, chat).filter(|_| !self.busy(&id));
                if let (Some(back), Some(all)) = (back, m["context"].as_array_mut()) {
                    all.push(back)
                }
                m
            }
            Err(e) => return restore(&c, &e),
        };
        let follow = c["followup"] == true;
        let fresh = s(&c["chat"]).is_empty();
        let discard = || {
            let dir = self.paths.state.join("files").join(&id);
            for f in list(&user["files"]) {
                let path = std::path::Path::new(s(&f["path"]));
                if f["kind"] != "other" && path.parent() == Some(&dir) {
                    let _ = std::fs::remove_file(path);
                }
            }
            if fresh {
                let _ = std::fs::remove_dir(dir);
            }
        };
        if self
            .queue
            .generations
            .get(s(&c["chat"]))
            .copied()
            .unwrap_or(0)
            != generation
        {
            discard();
            return restore(&c, "queued message cancelled");
        }
        let mut chat = if fresh {
            let title = first_title(&user);
            let model = if s(&c["model"]).is_empty() {
                &self.cfg["model"]
            } else {
                &c["model"]
            };
            let mut chat = json!({"id":id,"created":millis(),"updated":millis(),"title":title,"pinned":false,"model":model,"messages":[]});
            // one that begins in a project works there from the first question on
            if !s(&c["project"]).is_empty()
                && let Err(e) = self.put_project(&mut chat, s(&c["project"]))
            {
                discard();
                return restore(&c, &e);
            }
            chat
        } else if let Some(chat) = self.chats.items.get(&id) {
            chat.clone()
        } else {
            discard();
            return restore(&c, "chat was deleted");
        };
        if self.queue.active.contains_key(&id) {
            let m = last(&mut chat);
            if m.get("queued").is_none() {
                m["queued"] = json!([])
            }
            m["queued"].as_array_mut().unwrap().push(user);
            run::advance(m);
            if self.chats.save(&chat).is_err() {
                return restore(&c, "could not save the conversation");
            }
            let view = chats::preview(last(&mut chat));
            if let Some(run) = self.queue.active.get_mut(&id) {
                run.shown = view.clone();
            }
            emit(json!({"live":{"chat":id,"message":view}}))?;
            self.chats.items.insert(id.clone(), chat);
        } else {
            chat["messages"].as_array_mut().unwrap().push(user);
            if self.begin(chat, !follow).is_err() {
                return restore(&c, "could not save the conversation");
            }
        }
        if fresh && !s(&c["draft"]).is_empty() {
            self.eyes.adopt(s(&c["draft"]), &id)
        }
        for f in list(&c["files"]) {
            let _ = self.chats.command(&json!({"do":"forget","path":f}));
        }
        Ok(())
    }
    fn may_run_alone(&self, id: &str) -> bool {
        let chat = self.chats.items.get(id).unwrap_or(&V::Null);
        let l = run::Limits::of(&self.cfg, chat);
        chat["trusted"] == true && (l.minutes.is_some() || l.tokens.is_some())
    }
    /// Nobody will look at what it does, so there has to be a fence around it.
    pub(super) fn may_be_free(&self, id: &str) -> bool {
        self.typed
            && self.chats.items.get(id).is_some_and(|c| {
                self.scope(c).root.is_some()
                    && fence::Fence::of(&self.cfg).on
                    && fence::missing().is_none()
            })
    }
    /// The step that waits goes on when free mode would not have asked for it.
    pub(super) fn let_go(&mut self, id: &str) {
        if let Some(run) = self.queue.active.get_mut(id)
            && let Some(w) = run.wait.take_if(|w| w.within)
        {
            let _ = w.ack.send(true);
        }
    }
    pub(super) fn working(&self) -> Vec<String> {
        self.queue.active.keys().cloned().collect()
    }
    pub(super) fn busy(&self, id: &str) -> bool {
        self.queue.active.contains_key(id)
    }
    pub(super) fn begin(&mut self, mut chat: V, open: bool) -> io::Result<()> {
        // An edit or a retry can take away what the shortened view stands on.
        if chat.get("view").is_some() && !compact::valid(list(&chat["messages"]), &chat["view"]) {
            remove(&mut chat, "view");
        }
        remove(&mut chat, "reply");
        self.glance(&mut chat);
        if chat.get("link").is_some() {
            remove(&mut chat["link"], "from");
        }
        let id = s(&chat["id"]).to_owned();
        let at = millis();
        let turn = list(&chat["messages"])
            .iter()
            .rev()
            .find(|m| m["role"] == "user")
            .map(|m| m["id"].clone())
            .unwrap_or_default();
        let message = json!({"id":token(),"role":"assistant","parts":[],"at":at,"model":chat["model"],
            "run":{"id":token(),"turn":turn,"seq":0,"updated":at,"steps":0,"iterations":0,"calls":0,"retries":0,"continuations":0,"limits":run::Limits::of(&self.cfg,&chat).show()}});
        chat["messages"].as_array_mut().unwrap().push(message);
        chat["updated"] = json!(at);
        self.chats.save(&chat)?;
        self.chats.items.insert(id.clone(), chat);
        if open {
            self.chats.dialog(&id)?
        } else {
            let msgs: Vec<_> = list(&self.chats.items[&id]["messages"])
                .iter()
                .map(chats::preview)
                .collect();
            emit(json!({"sync":{"chat":id,"messages":msgs}}))?
        }
        self.chats.rows()?;
        let task = turn::spawn(self, &id);
        self.queue.active.insert(
            id,
            Active {
                task,
                wait: None,
                pause: false,
                question: None,
                shown: V::Null,
                follows: None,
            },
        );
        Ok(())
    }
    pub(super) fn update(&mut self, mut u: Update) -> io::Result<()> {
        let id = &u.chat;
        let Some(run) = self.queue.active.get_mut(id) else {
            return Ok(());
        };
        let chat = self.chats.items.get_mut(id).unwrap();
        if list(&chat["messages"])
            .last()
            .is_none_or(|m| m["id"] != u.message["id"])
        {
            return Ok(());
        }
        if chat.get("reply").is_some()
            && !list(&u.message["parts"])
                .iter()
                .any(|p| p["state"] == "question" && p["id"] == chat["reply"]["step"])
        {
            remove(chat, "reply");
        }
        let (trusted, free) = (chat["trusted"] == true, chats::Chats::free(chat));
        // Its commands have no fence around them: then they read any file, and so may the tools for reading.
        let open = s(&chat["project"]).is_empty() || !fence::Fence::of(&self.cfg).on;
        let copy = super::race::copies(chat);
        let current = last(chat);
        if let Some(q) = remove(current, "queued") {
            u.message["queued"] = q
        }
        u.message["run"]["seq"] = current["run"]["seq"].clone();
        *current = u.message;
        run::advance(current);
        if matches!(u.point, Point::Done) {
            let end = Self::end_of(run, current);
            return self.finish(id, end);
        }
        let asks = matches!(u.point, Point::Ask(_));
        // A diff inside the project is as ordinary as a command. The rest is not. Behind the fence
        // a command is ordinary, outside of it each one is asked for. Files with keys are always asked for.
        let (mut eligible, mut spare) = (false, false);
        if let Some(p) = current["parts"].as_array_mut().and_then(|p| p.last_mut()) {
            let edit = p["change"].is_object() && p["change"]["outside"] == false;
            let read = p["reach"] == "outside" && open;
            eligible = p["root"] != true
                && p["place"] != "outside"
                && (p.get("args").is_none() || edit || read || p["serves"] == true);
            spare = copy && edit && eligible;
            // Only there a window offers to trust the chat, so the button never does nothing.
            if asks && eligible {
                p["plain"] = json!(true)
            }
        }
        let queued = !list(&current["queued"]).is_empty();
        let view = chats::preview(current);
        if !matches!(u.point, Point::Live) && self.chats.save(&self.chats.items[id]).is_err() {
            run.task.abort();
            return self.finish(id, End::Stopped);
        }
        let within = matches!(u.point, Point::Ask(true));
        let skips = super::moves::skips(&self.cfg);
        let passes =
            asks && u.ack.is_some() && (skips || trusted && eligible || free && within || spare);
        // What goes by itself does not flash its buttons first.
        if !(passes && self.typed) {
            run::show(id, &view, &mut run.shown, self.deltas)?;
        }
        // Nor does it count as one that waits, when another chat has the list sent meanwhile.
        if passes
            && let Some(p) = last(self.chats.items.get_mut(id).unwrap())["parts"]
                .as_array_mut()
                .and_then(|p| p.last_mut())
        {
            p["state"] = json!("running")
        }
        if let Some(reply) = u.reply {
            let p = list(&view["parts"]).last().unwrap();
            run.question = Some((s(&p["id"]).into(), reply));
            let id = id.clone();
            self.notice(&id, "waits");
            return self.chats.rows();
        }
        if let Some(ack) = u.ack {
            if asks && !passes {
                self.chats.rows()?;
                let p = list(&view["parts"]).last().unwrap();
                run.wait = Some(Wait {
                    step: s(&p["id"]).into(),
                    plain: eligible,
                    within,
                    ack,
                });
                let id = id.clone();
                self.notice(&id, "waits");
                return Ok(());
            }
            let _ = ack.send(!matches!(u.point, Point::Boundary) || !(queued || run.pause));
        }
        if matches!(u.point, Point::Save) {
            self.chats.rows()?
        }
        Ok(())
    }
    pub(super) fn finish(&mut self, id: &str, end: End) -> io::Result<()> {
        let stopped = !matches!(end, End::Done);
        let paused = matches!(end, End::Paused);
        let Some(run) = self.queue.active.remove(id) else {
            return Ok(());
        };
        if stopped {
            run.task.abort()
        }
        let chat = self.chats.items.get_mut(id).unwrap();
        let at = millis();
        chat["updated"] = json!(at);
        remove(chat, "reply");
        let m = last(chat);
        run::advance(m);
        m["run"]["ended"] = json!(at);
        remove(m, "busy");
        remove(m, "wait");
        remove(m, "retrying");
        if m["halt"] == "boundary" {
            remove(m, "halt");
        }
        for part in m["parts"].as_array_mut().unwrap() {
            remove(part, "since");
            if part["state"] == "running" {
                part["told"] = json!(
                    "The user stopped this while it ran: it may have done a part of its work."
                )
            }
            if matches!(s(&part["state"]), "ask" | "running" | "question") {
                part["state"] = json!("stopped")
            }
        }
        m["took"] =
            json!((at.saturating_sub(m["at"].as_u64().unwrap_or(at)) as f64 / 100.).round() / 10.);
        let paid = spending::row(id, m);
        self.paid(paid)?;
        let chat = self.chats.items.get_mut(id).unwrap();
        let m = last(chat);
        let pending = remove(m, "queued").unwrap_or_default();
        if stopped {
            m["note"] = json!(if paused { "paused" } else { "stopped" });
            if paused {
                m["halt"] = json!("paused")
            } else {
                m["usage"]["stopped"] = json!(true)
            }
            if !list(&pending).is_empty() {
                m["unsent"] = pending
            }
        } else if !m["plan_end"].is_null() {
            if !list(&pending).is_empty() {
                m["unsent"] = pending
            }
            return self.after_plan(id).map(|_| ());
        } else if !list(&pending).is_empty() {
            chat["messages"]
                .as_array_mut()
                .unwrap()
                .extend_from_slice(list(&pending));
            let next = chat.clone();
            return self.begin(next, false);
        }
        let view = chats::preview(m);
        self.chats.save(&self.chats.items[id])?;
        emit(json!({"message":{"chat":id,"message":view}}))?;
        self.ended(id, stopped);
        if !stopped {
            let failed = !self.chats.items[id]["messages"]
                .as_array()
                .and_then(|m| m.last())
                .is_none_or(|m| m["error"].is_null());
            self.after_run(id, failed);
            self.title(id)
        }
        self.tell_ahead(id);
        self.chats.rows()?;
        Ok(())
    }
    pub(super) fn control(&mut self, c: &V) -> io::Result<bool> {
        let id = s(&c["chat"]);
        let op = s(&c["do"]);
        match op {
            "send" => {
                if !id.is_empty() && !self.chats.items.contains_key(id) {
                    restore(c, "chat was deleted")?
                } else if self.queue.waiting.len() >= 64 {
                    restore(c, "attachment queue is full")?
                } else if let Some(why) = self.broke() {
                    restore(c, &why)?
                } else if c["mode"] == "autonomous" && !self.may_run_alone(id) {
                    restore(
                        c,
                        "Autonomous mode needs a trusted chat and a limit of time or tokens",
                    )?
                } else if c["mode"] == "free" && !self.may_be_free(id) {
                    restore(c, FENCELESS)?
                } else {
                    // The last message says how the chat works: another mode ends the free one.
                    if c["mode"].is_string() {
                        self.chats.set_free(id, c["mode"] == "free")?
                    }
                    let generation = self.queue.generations.get(id).copied().unwrap_or_default();
                    let mut c = self.shells(c);
                    c["root"] = json!(self.root(&c));
                    self.queue.waiting.push_back((c, generation));
                    self.prepare_next()
                }
            }
            "edit" | "retry" => {
                if self.queue.active.contains_key(id) {
                    return Ok(true);
                }
                if let Some(why) = self.broke() {
                    return emit(json!({"note":why})).map(|_| true);
                }
                if let Some(mut chat) = self.chats.items.get(id).cloned() {
                    let msgs = chat["messages"].as_array_mut().unwrap();
                    let at = msgs.iter().position(|m| m["id"] == c["id"]);
                    if let Some(i) = at.filter(|i| chats::by_hand(&msgs[*i]).is_none()) {
                        if op == "edit" && msgs[i]["role"] == "user" {
                            msgs.truncate(i + 1);
                            msgs[i]["id"] = json!(token());
                            msgs[i]["text"] = json!(s(&c["text"]).trim());
                            msgs[i]["at"] = json!(millis());
                            let mut m = msgs[i].take();
                            self.name_again(&chat, &mut m);
                            chat["messages"][i] = m
                        } else if op == "retry" && msgs[i]["role"] == "assistant" {
                            msgs.truncate(i)
                        } else {
                            return Ok(true);
                        }
                        self.begin(chat, true)?
                    }
                }
            }
            "trust" | "allow" => {
                if op == "trust" {
                    self.chats.command(c)?;
                }
                if let Some(run) = self.queue.active.get_mut(id)
                    && let Some(w) = run.wait.take_if(|w| {
                        op == "allow" && c["step"] == w.step
                            || op == "trust" && c["on"] == true && w.plain
                    })
                {
                    // An ordinary command only: root keeps the password window of the system.
                    let shell = list(&last(self.chats.items.get_mut(id).unwrap())["parts"])
                        .last()
                        .is_some_and(|p| p.get("args").is_none() && p["root"] != true);
                    if op == "allow" && c["terminal"] == true && w.plain && shell {
                        self.board.want(&w.step)
                    }
                    if op == "allow" && c["allow"] == true && c["follow"] == true {
                        run.follows = Some(w.step.clone())
                    }
                    let _ = w.ack.send(op == "trust" || c["allow"] == true);
                }
            }
            "stop" | "delete" => {
                *self.queue.generations.entry(id.into()).or_default() += 1;
                if op == "delete" {
                    self.board.leave(id)
                }
                self.finish(id, End::Stopped)?;
                return Ok(op == "stop");
            }
            "wipe" => {
                *self.queue.generations.entry(String::new()).or_default() += 1;
                for id in self.queue.active.keys().cloned().collect::<Vec<_>>() {
                    self.finish(&id, End::Stopped)?
                }
                return Ok(false);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
    pub(super) fn shutdown(&self) {
        for id in self.queue.active.keys() {
            let _ = self.chats.save(&self.chats.items[id]);
        }
    }
}
