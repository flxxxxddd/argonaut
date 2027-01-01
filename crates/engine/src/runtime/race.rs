//! One question to several models. Each answers in a chat of its own, and one that may change files does it in a copy of
//! the project. The one that is taken goes on as the chat the question was asked in; the others go.
use super::{
    queue::restore,
    twin::{self, Not},
    *,
};
use crate::policy::{Mode, Scope};
use std::path::PathBuf;

const MOST: usize = 4;
pub(super) const FIRST: &str = "Take one of the answers first";
const GONE: &str = "This answer is gone";

/// Everything is ready for the models to begin.
pub(super) struct Ready {
    /// what was asked for, and the chat as it was then
    c: V,
    of: V,
    id: String,
    chats: Vec<String>,
    /// the project, when each has a copy of it
    root: Option<PathBuf>,
    mode: Mode,
    question: Result<V, String>,
}
/// Whether a chat is one of several that answer the same.
pub(super) fn runs(chat: &V) -> bool {
    chat["race"].is_object()
}
/// It has a copy of the project for itself: what it writes there is no loss.
pub(super) fn copies(chat: &V) -> bool {
    chat["race"]["tree"].is_string()
}
/// The folder its model works in: a copy, when there is one. Without that there is none, and never the project itself.
pub(super) fn place(chat: &V) -> Option<PathBuf> {
    let root = match &chat["race"]["tree"] {
        V::String(tree) => tree,
        _ => chat["project"].as_str()?,
    };
    Some(PathBuf::from(root)).filter(|p| p.is_dir())
}
/// What the model has to know of it.
pub(super) fn note(chat: &V) -> String {
    if !chat["race"]["tree"].is_string() {
        return String::new();
    }
    format!(
        "\nThis folder is a copy of {}, made for this question: change in it what you like. What Git ignores is not in it, so dependencies and build results may have to be made anew. When the user takes your answer, your changes come into the project itself. Earlier messages may name files there: here they have the same path from the project.",
        s(&chat["project"])
    )
}
/// The same text with another folder in it.
fn renamed(v: &mut V, from: &str, to: &str) {
    match v {
        V::String(t) if t.contains(from) => *t = t.replace(from, to),
        V::Array(a) => a.iter_mut().for_each(|v| renamed(v, from, to)),
        V::Object(o) => o.values_mut().for_each(|v| renamed(v, from, to)),
        _ => {}
    }
}
fn cut(chat: &V) -> Option<(usize, &V)> {
    let all = list(&chat["messages"]);
    Some((all.len(), all.last().map(|m| &m["id"]).unwrap_or(&V::Null)))
}

impl Owner {
    /// `race {act: start|take|drop|end, …}`
    pub(super) fn race(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]).to_owned();
        let done = match s(&c["act"]) {
            "start" => return self.race_start(c),
            "take" => self.race_take(&id, c["files"] != false),
            "drop" => self.race_drop(std::slice::from_ref(&id)),
            "end" => {
                let all = self.rivals(&id);
                self.race_drop(&all)
            }
            _ => Err("There is no such thing to do".into()),
        };
        match done {
            Ok(said) => {
                self.preview.invalidate();
                self.search.invalidate();
                emit(json!({"race":said}))?;
                self.chats.rows()
            }
            Err(e) => emit(json!({"race":{"chat":id,"problem":e}})),
        }
    }
    /// All chats that answer the same as this one, with it.
    fn rivals(&self, id: &str) -> Vec<String> {
        let Some(chat) = self.chats.items.get(id).filter(|c| runs(c)) else {
            return vec![];
        };
        let same = |c: &&V| c["race"]["id"] == chat["race"]["id"];
        let mut all: Vec<&V> = self.chats.items.values().filter(same).collect();
        all.sort_by_key(|c| c["race"]["at"].as_u64());
        all.iter().map(|c| s(&c["id"]).to_owned()).collect()
    }
    fn race_start(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        let models: Vec<&str> = list(&c["models"]).iter().map(s).collect();
        let of = self.chats.items.get(id).cloned().unwrap_or(V::Null);
        let known = |m: &&str| config::resolve(&self.cfg, m).is_ok();
        let twice = (1..models.len()).any(|i| models[..i].contains(&models[i]));
        let nothing = s(&c["text"]).trim().is_empty()
            && list(&c["files"]).is_empty()
            && list(&c["with"]).is_empty();
        let mode = match c["mode"].is_string() {
            true => Mode::of(&c["mode"]),
            false => Self::mode(&of),
        };
        let root = match of.is_null() {
            true if s(&c["project"]).is_empty() => Ok(None),
            true => Scope::project(&self.paths.home, s(&c["project"]).as_ref()).map(Some),
            false => Ok(self.scope(&of).root),
        };
        let why = match &root {
            _ if !self.typed => "This window can not ask several models".into(),
            _ if !(2..=MOST).contains(&models.len()) || twice => {
                format!("Choose 2 to {MOST} different models")
            }
            _ if !models.iter().all(known) => "One of these models is not there any more".into(),
            _ if nothing => "There is nothing to ask".into(),
            _ if !id.is_empty() && of.is_null() => "chat was deleted".into(),
            _ if runs(&of) => FIRST.into(),
            _ if self.busy(id) => "Wait for the current response".into(),
            Err(e) => e.clone(),
            Ok(_) => self.broke().unwrap_or_default(),
        };
        if !why.is_empty() {
            return restore(c, &why);
        }
        let mut c = self.shells(c);
        c["root"] = json!(self.root(&c));
        let chats: Vec<String> = models.iter().map(|_| token()).collect();
        let root = root.ok().flatten().filter(|_| mode.acts());
        let mut ready = Ready {
            c,
            of,
            id: token(),
            chats,
            root,
            mode,
            question: Err(String::new()),
        };
        self.sweep();
        self.races.push(ready.id.clone());
        let (paths, tx) = (self.paths.clone(), self.tx.clone());
        tokio::spawn(async move {
            let first = ready.chats[0].clone();
            let mut question = attachments::prepare(&paths, &first, &ready.c).await;
            if let (Ok(_), Some(root), Some(dir)) =
                (&question, ready.root.clone(), twin::of(&paths, &ready.id))
            {
                let n = ready.chats.len();
                let made = tokio::task::spawn_blocking(move || twin::make(&root, &dir, n)).await;
                let made = made.unwrap_or_else(|_| Err("The project could not be copied".into()));
                if let Err(e) = made {
                    let _ = std::fs::remove_dir_all(paths.state.join("files").join(&first));
                    question = Err(e)
                }
            }
            ready.question = question;
            let _ = tx.send(Event::Raced(Box::new(ready))).await;
        });
        Ok(())
    }
    /// The files that go along and the copies are there: now they all begin.
    pub(super) fn raced(&mut self, r: Ready) -> io::Result<()> {
        self.races.retain(|id| *id != r.id);
        let of = s(&r.of["id"]).to_owned();
        let question = match &r.question {
            Ok(q) => q.clone(),
            Err(e) => return restore(&r.c, e),
        };
        let here = self.chats.items.get(&of).unwrap_or(&V::Null);
        let why = if self.busy(&of) || cut(here) != cut(&r.of) {
            "This chat went on meanwhile. Ask again".into()
        } else {
            // all of them are stored before the first one begins
            self.rows_of(&r, question).err().unwrap_or_default()
        };
        if !why.is_empty() {
            for id in &r.chats {
                self.chats.delete(id)?;
                let _ = std::fs::remove_dir_all(self.paths.state.join("files").join(id));
            }
            self.forget_copies(&r.id);
            return restore(&r.c, &why);
        }
        let mut next = self.cfg.clone();
        next["agent"]["race"] = r.c["models"].clone();
        if next != self.cfg && (next["agent"].is_object()) {
            self.commit(next)?;
        }
        for id in &r.chats {
            self.begin(self.chats.items[id].clone(), false)?
        }
        emit(json!({"race":{"id":r.id,"of":of,"chats":r.chats}}))?;
        for f in list(&r.c["files"]) {
            let _ = self.chats.command(&json!({"do":"forget","path":f}));
        }
        Ok(())
    }
    fn rows_of(&mut self, r: &Ready, question: V) -> Result<(), String> {
        let (of, at) = (&r.of, list(&r.of["messages"]).len());
        let broken = |_| "The chats could not be stored".to_owned();
        let dir = r.root.as_ref().and_then(|_| twin::of(&self.paths, &r.id));
        for (i, id) in r.chats.iter().enumerate() {
            let mut chat = if at > 0 {
                export::fork_as(&self.paths, of, at - 1, id).map_err(|e| e.to_string())?
            } else {
                let mut new = json!({"id":id,"created":millis(),"updated":millis(),"pinned":false,"messages":[]});
                for k in [
                    "project", "folder", "limits", "compact", "effort", "tools", "private",
                    "workers",
                ] {
                    if let Some(v) = of.get(k) {
                        new[k] = v.clone()
                    }
                }
                if of.is_null() && !s(&r.c["project"]).is_empty() {
                    self.put_project(&mut new, s(&r.c["project"]))?
                }
                new
            };
            chat["title"] = match of.is_null() {
                true => json!(queue::first_title(&question)),
                false => of["title"].clone(),
            };
            chat["model"] = r.c["models"][i].clone();
            let mut race = json!({"id":r.id,"of":of["id"],"at":i,"n":r.chats.len(),"mode":r.mode.name(),"after":cut(of)});
            if let Some(dir) = &dir {
                race["tree"] = json!(twin::tree(dir, i));
            }
            chat["race"] = race;
            self.chats.items.insert(id.clone(), chat);
            // Behind a fence around the copy nothing has to be asked for. Without one a command reaches all that the
            // user can, so each is asked for as before, and only edits of the copy go by themselves.
            let mut mode = match r.mode {
                Mode::Free | Mode::Autonomous => Mode::Agent,
                mode => mode,
            };
            if dir.is_some() {
                if self.may_be_free(id) {
                    mode = Mode::Free;
                    self.chats.set_free(id, true).map_err(broken)?
                } else {
                    mode = Mode::Agent;
                    let trusted = of["trusted"] == true;
                    self.chats.set_trusted(id, trusted).map_err(broken)?
                }
            }
            let mut mine = vec![question.clone()];
            if i > 0 {
                export::carry(&self.paths, &r.chats[0], id, &mut mine).map_err(broken)?
            }
            queue::dress(of, &r.c, &mut mine[0]);
            mine[0]["mode"] = json!(mode.name());
            let chat = self.chats.items.get_mut(id).expect("it was put there");
            chat["messages"].as_array_mut().unwrap().append(&mut mine);
            self.chats.save(&self.chats.items[id]).map_err(broken)?
        }
        Ok(())
    }
    /// It waits for a word about its plan. That one is given in the chat it becomes.
    fn has_plan(&self, id: &str) -> bool {
        let last = self
            .chats
            .items
            .get(id)
            .and_then(|c| list(&c["messages"]).last());
        last.is_some_and(|m| {
            list(&m["parts"])
                .last()
                .is_some_and(|p| p["name"] == "propose_plan" && p["state"] == "question")
        })
    }
    fn race_take(&mut self, id: &str, files: bool) -> Result<V, String> {
        let chat = self
            .chats
            .items
            .get(id)
            .filter(|c| runs(c))
            .ok_or(GONE)?
            .clone();
        let race = chat["race"].clone();
        let last = list(&chat["messages"]).last().cloned().unwrap_or_default();
        if self.busy(id) && !(self.has_plan(id) && race["tree"].is_null()) {
            return Err("This one is not done yet".into());
        }
        if last["role"] != "assistant" || list(&last["parts"]).is_empty() {
            return Err("There is no answer to take".into());
        }
        let mut told = json!({"id":race["id"],"took":id});
        let dir = twin::of(&self.paths, s(&race["id"]));
        if let (V::String(tree), Some(dir), true) = (&race["tree"], &dir, files) {
            let root = PathBuf::from(s(&chat["project"]));
            match twin::take(&self.paths, &root, dir, tree.as_ref(), id) {
                Ok(t) => {
                    told["files"] = json!(t.files);
                    told["left"] = json!(t.left)
                }
                Err(Not::Conflicts(names)) => {
                    return Ok(json!({"id":race["id"],"chat":id,"conflicts":names}));
                }
                Err(Not::Problem(e)) => return Err(e),
            }
        }
        let others: Vec<String> = self.rivals(id).into_iter().filter(|o| o != id).collect();
        let beaten: Vec<V> = others
            .iter()
            .map(|o| {
                let c = &self.chats.items[o];
                let took = list(&c["messages"]).last().map(|m| m["took"].clone());
                json!({"model":c["model"],"took":took})
            })
            .collect();
        let of = s(&race["of"]).to_owned();
        let old = self
            .chats
            .items
            .get(&of)
            .filter(|c| !self.busy(&of) && json!(cut(c)) == race["after"]);
        // It is that chat from now on, with all that was set for it. When that one went on by itself, it is a branch.
        let mut new = chat;
        if let Some(old) = old {
            let mut all = old.clone();
            for k in ["view", "layers", "reply"] {
                remove(&mut all, k);
            }
            for k in [
                "id", "messages", "model", "updated", "view", "layers", "reply",
            ] {
                if let Some(v) = new.get_mut(k) {
                    all[k] = v.take()
                }
            }
            new = all
        } else if !of.is_empty() {
            new["title"] = json!(format!("{}{}", s(&new["title"]), export::BRANCH))
        }
        let absorbs = old.is_some();
        if let V::String(tree) = &race["tree"] {
            let project = s(&new["project"]).to_owned();
            renamed(&mut new, tree, &project)
        }
        remove(&mut new, "race");
        let trusted = absorbs && new["trusted"] == true;
        new["mode"] = race["mode"].clone();
        let messages = new["messages"].as_array_mut().ok_or(GONE)?;
        if let Some(m) = messages.iter_mut().rev().find(|m| m["role"] == "user") {
            m["mode"] = race["mode"].clone();
            m["beat"] = json!(beaten);
            // what it believes to have done is not all there
            let left: Vec<_> = list(&told["left"]).iter().map(s).collect();
            let why = match race["tree"].is_string() {
                true if !files => "The user has taken this answer without its files: the project is as it was before the question.".into(),
                true if !left.is_empty() => format!("The user has taken this answer with its files, but for these, which are not in the project: {}", left.join(", ")),
                _ => String::new(),
            };
            if !why.is_empty() {
                if !m["context"].is_array() {
                    m["context"] = json!([])
                }
                m["context"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"name":"left out","text":why}))
            }
        }
        let broken = |_| "Could not update chat storage".to_owned();
        self.chats.save(&new).map_err(broken)?;
        self.chats.items.insert(id.into(), new);
        self.chats
            .set_free(id, race["mode"] == "free" && self.may_be_free(id))
            .map_err(broken)?;
        self.chats.set_trusted(id, trusted).map_err(broken)?;
        for other in &others {
            self.part(other).map_err(broken)?
        }
        told["gone"] = json!(others);
        if absorbs {
            edits::hand_over(&self.paths, &of, id);
            self.ledger.hand_over(&of, id);
            self.control(&json!({"do":"delete","chat":of}))
                .map_err(broken)?;
            self.chats.delete(&of).map_err(broken)?;
            told["was"] = json!(of)
        }
        self.forget_copies(s(&race["id"]));
        if !self.busy(id) {
            self.title(id);
            self.tell_ahead(id)
        }
        Ok(told)
    }
    fn race_drop(&mut self, ids: &[String]) -> Result<V, String> {
        let first = ids
            .first()
            .and_then(|id| self.chats.items.get(id))
            .filter(|c| runs(c));
        let first = first.ok_or(GONE)?;
        let race = first["race"].clone();
        let asked = list(&first["messages"])
            .iter()
            .rev()
            .find(|m| m["role"] == "user");
        let text = asked.map(|m| m["text"].clone());
        for id in ids {
            self.part(id).map_err(|_| "Could not update chat storage")?
        }
        let left = self
            .chats
            .items
            .values()
            .any(|c| c["race"]["id"] == race["id"]);
        let mut told = json!({"id":race["id"],"gone":ids});
        if !left {
            self.forget_copies(s(&race["id"]));
            told["took"] = json!(s(&race["of"]));
            told["text"] = json!(text)
        }
        Ok(told)
    }
    /// One that is not taken goes, and what it works on. What it has cost stays known.
    fn part(&mut self, id: &str) -> io::Result<()> {
        self.control(&json!({"do":"delete","chat":id}))?;
        let Some(chat) = self.chats.items.get(id) else {
            return Ok(());
        };
        let race = chat["race"].clone();
        // what was said before the question is in the other chats as well
        let from = race["after"][0].as_u64().unwrap_or(0) as usize;
        let own = list(&chat["messages"]).get(from..).unwrap_or_default();
        self.ledger.keep(&json!({"id":id,"messages":own}));
        self.chats.delete(id)?;
        if let (Some(dir), V::String(tree)) = (twin::of(&self.paths, s(&race["id"])), &race["tree"])
        {
            let tree = PathBuf::from(tree);
            tokio::task::spawn_blocking(move || twin::drop(&dir, &tree));
        }
        Ok(())
    }
    /// A chat is deleted from elsewhere: its copy goes too.
    pub(super) fn race_left(&mut self, id: &str) {
        let Some(chat) = self.chats.items.get(id).filter(|c| runs(c)) else {
            return;
        };
        let (race, last) = (
            s(&chat["race"]["id"]).to_owned(),
            self.rivals(id).len() == 1,
        );
        let tree = chat["race"]["tree"].as_str().map(PathBuf::from);
        if last {
            self.forget_copies(&race)
        } else if let (Some(dir), Some(tree)) = (twin::of(&self.paths, &race), tree) {
            tokio::task::spawn_blocking(move || twin::drop(&dir, &tree));
        }
    }
    fn forget_copies(&self, race: &str) {
        if let Some(dir) = twin::of(&self.paths, race).filter(|d| d.exists()) {
            tokio::task::spawn_blocking(move || twin::clear(&dir));
        }
    }
    pub(super) fn races_gone(&self) {
        for c in self.chats.items.values().filter(|c| runs(c)) {
            self.forget_copies(s(&c["race"]["id"]))
        }
    }
    /// What is left of questions that nobody has any more, after a crash or when everything was deleted.
    pub(super) fn sweep(&self) {
        let known: Vec<String> = self
            .chats
            .items
            .values()
            .map(|c| s(&c["race"]["id"]).to_owned())
            .collect();
        for e in std::fs::read_dir(twin::home(&self.paths))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name().to_string_lossy().into_owned();
            if !known.contains(&name) && !self.races.contains(&name) {
                self.forget_copies(&name)
            }
        }
    }
    /// Others still answer the same.
    pub(super) fn race_goes(&self, id: &str) -> bool {
        self.rivals(id).iter().any(|o| o != id && self.busy(o))
    }
}
