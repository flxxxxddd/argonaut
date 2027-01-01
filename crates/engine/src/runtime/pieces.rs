//! Earlier turns are told in pieces while nobody waits, so that there is something to fold when
//! room gets short. The chat itself never changes, see `layers`.
use super::*;
use std::ops::Range;
use tokio::sync::oneshot;

/// A piece came back, or the reason why not.
pub(super) struct Told {
    pub chat: String,
    messages: Vec<V>,
    result: Result<V, String>,
    spent: Option<accounting::Entry>,
}
/// So many failures in a row, and this chat is left alone.
const TRIES: u64 = 3;

impl Owner {
    /// An answer is done: tell what is old enough and large enough, one piece after another.
    pub(super) fn tell_ahead(&mut self, id: &str) {
        let Some(chat) = self.chats.items.get_mut(id) else {
            return;
        };
        let mode = chat["compact"].as_str();
        if mode.unwrap_or(view::mode(&self.cfg)) != "auto" || self.telling.contains_key(id) {
            return;
        }
        // The last answer knows how much fits and how many bytes make a token.
        let last = list(&chat["messages"])
            .iter()
            .rfind(|m| m["role"] == "assistant" && m["usage"]["last"]["context"].is_object())
            .map(|m| m["usage"]["last"].clone());
        let Some(last) = last else { return };
        if chat["layers"]["failed"].as_u64().unwrap_or(0) >= TRIES {
            return;
        }
        layers::settle(chat);
        let Some(Range { start, end }) = layers::due(chat, &last) else {
            return;
        };
        let chat = &self.chats.items[id];
        let teller = self.quickest(s(&chat["model"])).ok();
        let Some(mut teller) = teller.filter(|t| self.is_quick(t)) else {
            return;
        };
        let messages = list(&chat["messages"])[start..end].to_vec();
        let earlier = list(&chat["layers"]["pieces"])
            .iter()
            .map(|p| format!("- {}: {}", s(&p["title"]), s(&p["line"])))
            .collect::<Vec<_>>()
            .join("\n");
        let (tx, client, id) = (self.tx.clone(), self.http.clone(), id.to_owned());
        self.telling.insert(id.clone(), vec![]);
        tokio::spawn(async move {
            let told = retell::piece(&mut teller, &client, &messages, &earlier).await;
            let result = told.map(|t| t.piece(&messages, &teller.model));
            let told = Told {
                chat: id,
                messages,
                result,
                spent: teller.settle(),
            };
            let _ = tx.send(Event::Told(told)).await;
        });
    }
    pub(super) fn told(&mut self, t: Told) -> io::Result<()> {
        let waiting = self.telling.remove(&t.chat).unwrap_or_default();
        // Deleted meanwhile: there is nothing left to note it in.
        let Some(chat) = self.chats.items.get_mut(&t.chat) else {
            return Ok(());
        };
        if let Some(e) = t.spent {
            self.ledger.aside(&t.chat, &e);
            accounting::aside(&mut chat["service"], e)
        }
        layers::settle(chat);
        let more = match t.result {
            Ok(piece) => {
                let at = list(&chat["layers"]["pieces"])
                    .iter()
                    .map(|p| list(&p["covered"]).len())
                    .sum::<usize>();
                let same = list(&chat["messages"])
                    .get(at..at + t.messages.len())
                    .is_some_and(|now| {
                        now.iter().zip(&t.messages).all(|(a, b)| a["id"] == b["id"])
                    });
                if same {
                    if chat["layers"]["pieces"].is_null() {
                        chat["layers"] = json!({"pieces":[]})
                    }
                    chat["layers"]["pieces"].as_array_mut().unwrap().push(piece);
                    for k in ["failed", "why"] {
                        remove(&mut chat["layers"], k);
                    }
                }
                same
            }
            Err(why) => {
                chat["layers"]["why"] = json!(why);
                let n = chat["layers"]["failed"].as_u64().unwrap_or(0);
                chat["layers"]["failed"] = json!(n + 1);
                false
            }
        };
        self.chats.save(&self.chats.items[&t.chat])?;
        if more {
            self.tell_ahead(&t.chat)
        }
        if !self.telling.contains_key(&t.chat) {
            for reply in waiting {
                self.pieces(&t.chat, false, reply)
            }
        } else if let Some(all) = self.telling.get_mut(&t.chat) {
            *all = waiting
        }
        Ok(())
    }
    /// What an answer that runs may fold by now. `wait`: with the piece that is being told.
    pub(super) fn pieces(&mut self, id: &str, wait: bool, reply: oneshot::Sender<V>) {
        if wait && let Some(waiting) = self.telling.get_mut(id) {
            waiting.push(reply);
            return;
        }
        let chat = self.chats.items.get(id);
        let _ = reply.send(chat.map_or(V::Null, |c| c["layers"].clone()));
    }
    /// The price of work beside an answer, which may be over before the work is.
    pub(super) fn aside(&mut self, id: &str, e: accounting::Entry) -> io::Result<()> {
        let Some(chat) = self.chats.items.get_mut(id) else {
            return Ok(());
        };
        self.ledger.aside(id, &e);
        accounting::aside(&mut chat["service"], e);
        self.chats.save(&self.chats.items[id])
    }
}
