//! Long runs: limits, pause at a safe boundary, and going on from there.
use super::queue::End;
use super::*;

pub const REPEAT_WARN: u32 = 3;
pub const REPEAT_STOP: u32 = 5;
pub(crate) const GO_ON: &str = "Go on from where this stopped. Look first at what is done already, and do not repeat a command whose effect is unknown.";

/// Null means no limit. A limit set for a chat wins over the general one.
#[derive(Clone, Default)]
pub(super) struct Limits {
    pub steps: Option<u64>,
    pub minutes: Option<u64>,
    pub tokens: Option<u64>,
}
impl Limits {
    pub fn of(cfg: &V, chat: &V) -> Self {
        let get = |k: &str| {
            let own = &chat["limits"];
            let explicit = if own.get(k).is_some() {
                &own[k]
            } else {
                &cfg["agent"]["limits"][k]
            }
            .as_u64();
            // Profiles add ceilings. They never erase or relax the owner's existing limit.
            explicit
                .into_iter()
                .chain(chat["profileLimits"][k].as_u64())
                .min()
        };
        Self {
            steps: get("steps"),
            minutes: get("minutes"),
            tokens: get("tokens"),
        }
    }
    pub fn show(&self) -> V {
        json!({"steps":self.steps,"minutes":self.minutes,"tokens":self.tokens})
    }
}
/// Only the owner assigns versions, including when a follow-up arrives during streaming.
pub(super) fn advance(message: &mut V) {
    let run = &mut message["run"];
    if run["id"].is_string() {
        run["seq"] = json!(run["seq"].as_u64().unwrap_or_default().saturating_add(1));
        run["updated"] = json!(millis());
    }
}
/// Send only the parts that differ from the last event of the same message.
pub(super) fn show(chat: &str, view: &V, shown: &mut V, deltas: bool) -> io::Result<()> {
    if !deltas {
        return emit(json!({"live":{"chat":chat,"message":view}}));
    }
    let (new, old) = (list(&view["parts"]), list(&shown["parts"]));
    let from = if shown["id"] == view["id"] {
        new.iter().zip(old).take_while(|(a, b)| a == b).count()
    } else {
        0
    };
    // All but the parts. A long run has thousands of them, and nearly all are as they were.
    let mut head: serde_json::Map<String, V> = view
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| *k != "parts")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    emit(
        json!({"delta":{"chat":chat,"from":from,"previous":shown["run"]["seq"],"parts":new[from..],"message":head}}),
    )?;
    let mut parts = match remove(shown, "parts") {
        Some(V::Array(old)) => old,
        _ => vec![],
    };
    parts.truncate(from);
    parts.extend_from_slice(&new[from..]);
    if view.get("parts").is_some() {
        head.insert("parts".into(), V::Array(parts));
    }
    *shown = V::Object(head);
    Ok(())
}
impl Owner {
    pub(super) fn drive(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]).to_owned();
        match s(&c["do"]) {
            "pause" => {
                let Some(run) = self.queue.active.get_mut(&id) else {
                    return emit(json!({"note":"Nothing runs in this chat"}));
                };
                run.pause = true;
                let m = list(&self.chats.items[&id]["messages"]).last().unwrap();
                // Between two attempts no command runs and no answer arrives.
                if m["retrying"] == true {
                    return self.finish(&id, End::Paused);
                }
                let running = list(&m["parts"]).iter().find(|p| p["state"] == "running");
                emit(
                    json!({"pausing":{"chat":id,"waits":if let Some(p) = running {
                        json!(p["command"])
                    } else if run.wait.is_some() {
                        json!("your decision")
                    } else {
                        json!("the answer of the model")
                    }}}),
                )
            }
            "limits" => {
                let mut limits = json!({});
                for k in ["steps", "minutes", "tokens"] {
                    match c.get(k) {
                        None => {}
                        Some(v) if v.is_null() || v.as_u64().is_some_and(|n| n > 0) => {
                            limits[k] = v.clone()
                        }
                        _ => {
                            return emit(
                                json!({"note":"A limit is a positive number, or nothing for no limit"}),
                            );
                        }
                    }
                }
                let merge = |target: &mut V| {
                    for (k, v) in limits.as_object().into_iter().flatten() {
                        target[k] = v.clone()
                    }
                };
                if let Some(mut chat) = self.chats.items.get(&id).cloned() {
                    if c["reset"] == true {
                        remove(&mut chat, "limits");
                    } else {
                        merge(&mut chat["limits"])
                    }
                    if self.chats.save(&chat).is_err() {
                        return emit(json!({"note":"Could not update chat storage"}));
                    }
                    self.chats.items.insert(id.clone(), chat);
                } else if !limits.as_object().is_some_and(|o| o.is_empty()) {
                    let mut next = self.cfg.clone();
                    merge(&mut next["agent"]["limits"]);
                    self.commit(next)?;
                }
                let chat = self.chats.items.get(&id).unwrap_or(&V::Null);
                emit(
                    json!({"limits":{"chat":id,"now":Limits::of(&self.cfg, chat).show(),"own":chat["limits"]}}),
                )
            }
            _ => self.resume(&id),
        }
    }
    fn resume(&mut self, id: &str) -> io::Result<()> {
        if self.busy(id) {
            return Ok(());
        }
        let Some(mut chat) = self.chats.items.get(id).cloned() else {
            return Ok(());
        };
        let messages = chat["messages"].as_array_mut().unwrap();
        if messages.last().is_some_and(|m| m["halt"] == "scope") {
            return emit(json!({"note":"Request a revised plan first"}));
        }
        let resumable = messages.last().is_some_and(|m| {
            m["role"] == "assistant"
                && (!m["halt"].is_null()
                    || m["cut"] == true
                    || m["note"] == "stopped"
                    || !m["error"].is_null())
        });
        if !resumable {
            return emit(json!({"note":"There is nothing to go on with"}));
        }
        if let Some(why) = self.broke() {
            return emit(json!({"note":why}));
        }
        let last = messages.last_mut().unwrap();
        // Gone on once: the same place is not offered again.
        remove(last, "halt");
        let held = remove(last, "unsent").unwrap_or_default();
        let parts = list(&last["parts"]);
        let results = parts.last().is_some_and(|p| p["type"] == "tool");
        if parts.is_empty() {
            messages.pop();
        }
        messages.extend_from_slice(list(&held));
        // After results the model speaks next by itself; after text it needs a word.
        if messages.last().is_none_or(|m| m["role"] == "assistant") && !results {
            messages.push(json!({"id":token(),"role":"user","text":GO_ON,"files":[],"context":[],"at":millis(),"auto":true}))
        }
        if self.begin(chat, true).is_err() {
            return emit(json!({"note":"Could not update chat storage"}));
        }
        Ok(())
    }
}
