//! The project of a chat goes along when its work goes on in another folder: after a click on a step there, after a
//! question of the agent, or by itself when the settings say so.
use super::*;

/// What a run works with after it.
pub(super) struct Moved {
    pub scope: policy::Scope,
    pub known: know::Known,
    pub crew: workers::Crew,
    /// what the agent is told
    pub told: String,
}
/// A step that is over and was done in another folder.
pub(super) struct Step {
    pub chat: String,
    pub step: String,
    pub to: std::path::PathBuf,
    /// it has changed something there, or the chat has no project so far
    pub works: bool,
    /// the user has said yes to this very question
    pub asked: bool,
    pub reply: tokio::sync::oneshot::Sender<Result<Option<Box<Moved>>, String>>,
}
/// Nobody is asked, about anything.
pub(super) fn skips(cfg: &V) -> bool {
    cfg["agent"]["skip"] == true
}
/// `ask`, `auto` or `off`.
pub(super) fn follows(cfg: &V) -> &str {
    match s(&cfg["agent"]["follow"]) {
        v @ ("auto" | "off") => v,
        _ if skips(cfg) => "auto",
        _ => "ask",
    }
}
impl Owner {
    /// `access {skip, follow}`: whether steps are asked for, and how the project follows the work.
    pub(super) fn access(&mut self, c: &V) -> io::Result<()> {
        let mut next = self.cfg.clone();
        let own = &mut next["agent"];
        if let Some(on) = c["skip"].as_bool() {
            own["skip"] = json!(on)
        }
        if let Some(how @ ("ask" | "auto" | "off")) = c["follow"].as_str() {
            own["follow"] = json!(how)
        }
        if next != self.cfg && self.commit(next)? {
            self.preview.invalidate()
        }
        if skips(&self.cfg) {
            // what waits for a yes has it now
            for run in self.queue.active.values_mut() {
                if let Some(w) = run.wait.take() {
                    w.go()
                }
            }
        }
        Ok(())
    }
    pub(super) fn moves(&mut self, m: Step) -> io::Result<()> {
        let chosen = self
            .queue
            .active
            .get_mut(&m.chat)
            .is_some_and(|run| run.follows.take_if(|s| *s == m.step).is_some());
        let by_itself = m.works && follows(&self.cfg) == "auto";
        if !(chosen || m.asked || by_itself) {
            let _ = m.reply.send(Ok(None));
            return Ok(());
        }
        let done = self.goes(&m.chat, &m.to);
        if done.is_ok() {
            emit(
                json!({"project":{"chat":m.chat,"root":self.chats.items[&m.chat]["project"],"moved":true}}),
            )?;
            self.chats.rows()?
        }
        let _ = m.reply.send(done.map(|m| Some(Box::new(m))));
        Ok(())
    }
    fn goes(&mut self, id: &str, to: &std::path::Path) -> Result<Moved, String> {
        let mut chat = self
            .chats
            .items
            .get(id)
            .cloned()
            .ok_or("The chat is gone")?;
        if race::runs(&chat) || race::copies(&chat) {
            return Err("This chat works in a copy of its project, and stays there".into());
        }
        let home = self.paths.home.canonicalize();
        if !whereabouts::fits(&home.unwrap_or(self.paths.home.clone()), to) {
            return Err("This folder can not be a project".into());
        }
        self.put_project(&mut chat, &to.to_string_lossy())?;
        remove(&mut chat, "once");
        self.chats
            .save(&chat)
            .map_err(|_| "Could not update chat storage")?;
        self.chats.items.insert(id.into(), chat);
        self.preview.invalidate();
        let chat = &self.chats.items[id];
        let known = self.known(chat, Self::mode(chat));
        let told = format!(
            "The project of this chat is {} now: paths of the file tools are relative to it, and run_command starts in it.{}",
            s(&chat["project"]),
            knowledge::text(&self.paths, &self.cfg, chat)
        );
        Ok(Moved {
            scope: self.scope(chat),
            crew: workers::Crew::of(self, chat, known.hidden.clone()),
            known,
            told,
        })
    }
}
