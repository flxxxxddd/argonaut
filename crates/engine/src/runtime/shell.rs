//! What the user runs by hand: a command in a chat, and shells beside the chats. No model has a say in it. It is a
//! terminal of their own: there is no fence around it, and no mode forbids it.
use super::{queue::restore, *};
use crate::terminal::Start;
use std::path::Path;

/// So many shells are open at once, and so many commands run in one chat.
const SHELLS: usize = 12;
const HERE: usize = 4;
/// A look at what still goes on has so many rows.
const ROWS: u64 = 300;

/// A command is over.
pub(super) struct Over {
    chat: String,
    step: String,
    code: i32,
    text: String,
}
/// What the model hears of it with the next question.
fn told(command: &str, at: &str, end: &str, text: &str) -> V {
    let command = export::redact(command);
    let text = if text.is_empty() { "(no output)" } else { text };
    json!([{"name":"command","text":format!("The user has run this by hand, in {at}:\n$ {command}\n{end}\n{text}")}])
}
impl Owner {
    /// `shell {chat, command}`, `shell-open {id, at, cols, rows}`, `shell-close {id}`.
    pub(super) fn shell(&mut self, c: &V) -> io::Result<()> {
        match s(&c["do"]) {
            "shell" => self.by_hand(c),
            "shell-open" => self.beside(c),
            _ => {
                self.board.shut(s(&c["id"]));
                Ok(())
            }
        }
    }
    fn by_hand(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        let command = s(&c["command"]).trim();
        if command.is_empty() {
            return Ok(());
        }
        let back = |note| restore(&json!({"text":format!("!{command}")}), note);
        let fresh = id.is_empty();
        if !fresh && !self.chats.items.contains_key(id) {
            return back("chat was deleted");
        }
        if self.busy(id) {
            return back("wait for the current answer, or open a terminal beside it");
        }
        if !fresh && self.board.count(id) >= HERE {
            return back("so many commands run here already");
        }
        let at = millis();
        let mut chat = if fresh {
            let model = if s(&c["model"]).is_empty() {
                &self.cfg["model"]
            } else {
                &c["model"]
            };
            json!({"id":token(),"created":at,"title":chats::first_words(command, 60),"pinned":false,"model":model,"messages":[]})
        } else {
            self.chats.items[id].clone()
        };
        let folder = self.scope(&chat).root.unwrap_or(self.paths.home.clone());
        let step = token();
        chat["updated"] = json!(at);
        chat["messages"].as_array_mut().unwrap().push(json!({"id":token(),"role":"user","text":"","files":[],"context":[],"at":at,
            "parts":[{"type":"tool","id":step,"name":"","root":false,"why":"run by hand","command":command,"cwd":folder,"state":"running","terminal":true,"output":"","began":at}]}));
        if self.chats.save(&chat).is_err() {
            return back("could not save the conversation");
        }
        let id = s(&chat["id"]).to_owned();
        self.chats.items.insert(id.clone(), chat);
        if fresh {
            self.chats.dialog(&id)?
        } else {
            self.sync(&id)?
        }
        self.chats.rows()?;
        let words = [
            argonaut_platform::user::shell(),
            "-l".into(),
            "-c".into(),
            command.into(),
        ];
        let events = self.tx.clone();
        self.run(id.clone(), step.clone(), &words, &folder, true, (90, 24), {
            move |code, text| {
                tokio::spawn(async move {
                    let over = Over {
                        chat: id,
                        step,
                        code,
                        text,
                    };
                    let _ = events.send(Event::ByHand(over)).await;
                });
            }
        });
        Ok(())
    }
    fn beside(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["id"]);
        let gone = json!({"terminal":{"chat":"","step":id,"ended":true}});
        // a window that comes back finds it as it was
        if let Some(v) = self.board.show(id) {
            return emit(v);
        }
        if !chats::valid(id) || self.board.count("") >= SHELLS {
            emit(json!({"note":"So many terminals are open already"}))?;
            return emit(gone);
        }
        let at = Path::new(s(&c["at"]));
        let at = if at.is_absolute() && at.is_dir() {
            at.to_owned()
        } else {
            self.paths.home.clone()
        };
        let size = |k: &str, or: u64| c[k].as_u64().unwrap_or(or).min(400) as u16;
        let words = [argonaut_platform::user::shell(), "-l".into()];
        let events = self.tx.clone();
        self.run(
            String::new(),
            id.into(),
            &words,
            &at,
            false,
            (size("cols", 90), size("rows", 24)),
            move |_, _| {
                tokio::spawn(async move {
                    let _ = events.send(Event::Say(gone)).await;
                });
            },
        );
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn run(
        &self,
        chat: String,
        step: String,
        words: &[String],
        at: &Path,
        told: bool,
        size: (u16, u16),
        over: impl FnOnce(i32, String) + Send + 'static,
    ) {
        let (board, events, at) = (self.board.clone(), self.tx.clone(), at.to_owned());
        let words: Vec<std::ffi::OsString> = words.iter().map(Into::into).collect();
        let (tx, mut screens) = mpsc::channel(4);
        let shows = tokio::spawn(async move {
            while let Some(v) = screens.recv().await {
                let _ = events.send(Event::Say(v)).await;
            }
        });
        // one that is written in says how its commands end
        let env = match told {
            true => vec![],
            false => shellmarks::asks(&words[0].to_string_lossy(), &self.paths.state),
        };
        tokio::spawn(async move {
            let start = Start {
                chat: &chat,
                step: &step,
                words,
                at: &at,
                fenced: false,
                own: true,
                told,
                env,
                size,
            };
            let (code, text) = board
                .start(start, tx)
                .await
                .unwrap_or_else(|e| (127, e.to_string()));
            // no screen comes after the word that it is over
            let _ = shows.await;
            over(code, text)
        });
    }
    fn sync(&self, id: &str) -> io::Result<()> {
        let messages = list(&self.chats.items[id]["messages"]);
        let messages: Vec<_> = messages.iter().map(chats::preview).collect();
        emit(json!({"sync":{"chat":id,"messages":messages}}))
    }
    pub(super) fn by_hand_over(&mut self, o: Over) -> io::Result<()> {
        let Some(mut chat) = self.chats.items.get(&o.chat).cloned() else {
            return Ok(());
        };
        let messages = chat["messages"].as_array_mut().unwrap();
        let Some(i) = messages.iter().rposition(|m| {
            chats::by_hand(m)
                .is_some_and(|p| p["id"] == json!(o.step) && p["state"] == json!("running"))
        }) else {
            return Ok(());
        };
        // What was asked after it stays as it was asked.
        if i + 1 == messages.len() {
            let p = &messages[i]["parts"][0];
            let end = format!("exit code {}", o.code);
            messages[i]["context"] = told(s(&p["command"]), s(&p["cwd"]), &end, &o.text)
        }
        let p = &mut messages[i]["parts"][0];
        p["state"] = json!("done");
        p["code"] = json!(o.code);
        p["output"] = json!(o.text);
        p["took"] = json!(millis().saturating_sub(p["began"].as_u64().unwrap_or(0)) / 1000);
        if self.chats.save(&chat).is_err() {
            emit(json!({"note":"Could not update chat storage"}))?
        }
        self.chats.items.insert(o.chat.clone(), chat);
        self.sync(&o.chat)
    }
    /// A question comes while something still runs: the model gets what is there until now.
    pub(super) fn glance(&self, chat: &mut V) {
        for m in chat["messages"].as_array_mut().into_iter().flatten() {
            let Some(p) = chats::by_hand(m).filter(|p| p["state"] == "running") else {
                continue;
            };
            if list(&m["context"]).is_empty()
                && let Some(text) = self.board.text(s(&p["id"]), ROWS)
            {
                let end = "It still runs. Until now:";
                m["context"] = told(s(&p["command"]), s(&p["cwd"]), end, &text)
            }
        }
    }
    /// What the shells show that go along with a question, as `shell:ID` in `with`, or as `failed:ID` only
    /// the last command that is over.
    pub(super) fn shells(&self, c: &V) -> V {
        let mut c = c.clone();
        let mut found = json!({});
        for name in list(&c["with"]) {
            if let Some(id) = s(name).strip_prefix("shell:") {
                let text = self.board.text(id, ROWS).unwrap_or_default();
                found[s(name)] = json!(format!("The end of a terminal the user has open:\n{text}"))
            } else if let Some(id) = s(name).strip_prefix("failed:")
                && let Some((o, at, text)) = self.board.over(id, ROWS)
            {
                let end = format!("exit code {}", o.code);
                let command = if o.command.is_empty() {
                    "(as it is written below)"
                } else {
                    &o.command
                };
                found[s(name)] = told(command, &at, &end, &text)[0]["text"].take()
            }
        }
        if found.as_object().is_some_and(|f| !f.is_empty()) {
            c["shells"] = found
        }
        c
    }
}
