//! Chats of other agents on this computer: which there are, and a copy of one as a chat of ours.
use super::*;
use crate::import;

/// So many are taken at once.
const AT_ONCE: usize = 200;

/// A chat of ours that was taken before.
struct Known {
    chat: String,
    /// of the file, when it was taken
    size: u64,
    /// Nothing was said in it here.
    same: bool,
}
pub(super) struct Brought {
    id: String,
    chat: Result<V, String>,
    left: usize,
}

impl Owner {
    /// The chats that were taken, by what they are called there. Of several the last one counts.
    fn taken(&self) -> HashMap<String, Known> {
        let mut out = HashMap::<String, Known>::new();
        for c in self.chats.items.values() {
            let (o, id) = (&c["origin"], s(&c["id"]));
            let size = o["size"].as_u64().unwrap_or_default();
            let known = out.get(s(&o["id"]));
            if o.is_object() && known.is_none_or(|k| k.size <= size) {
                let k = Known {
                    chat: id.into(),
                    size,
                    same: self.untouched(c),
                };
                out.insert(s(&o["id"]).into(), k);
            }
        }
        out
    }
    fn untouched(&self, c: &V) -> bool {
        !self.busy(s(&c["id"])) && c["origin"]["count"] == list(&c["messages"]).len()
    }
    /// `bring {}` tells what there is, `bring {act: "take", ids}` takes some of it.
    pub(super) fn bring(&mut self, c: &V) -> io::Result<()> {
        let (to, tx, paths, known) = (
            protocol::asker(),
            self.tx.clone(),
            self.paths.clone(),
            self.taken(),
        );
        if c["act"] != "take" {
            tokio::task::spawn_blocking(move || {
                let mut rows = import::list_all(&paths.home);
                for r in &mut rows {
                    if let Some(k) = known.get(s(&r["id"])) {
                        r["here"] = json!(k.chat);
                        r["grown"] = json!(r["size"].as_u64() > Some(k.size))
                    }
                }
                let _ = tx.blocking_send(Event::Answer(to, json!({"bring":{"rows":rows}})));
            });
            return Ok(());
        }
        let ids: Vec<String> = list(&c["ids"])
            .iter()
            .take(AT_ONCE)
            .map(|i| s(i).into())
            .collect();
        tokio::task::spawn_blocking(move || {
            for (i, id) in ids.iter().enumerate() {
                let left = ids.len() - i - 1;
                let k = known.get(id);
                let here = match k {
                    // one that has gone on in both places stays, and the other one comes beside it
                    Some(k) if k.same => k.chat.clone(),
                    _ => token(),
                };
                let chat = match k {
                    Some(k) if import::size(&paths, id).is_none_or(|n| n <= k.size) => {
                        Ok(json!({"id":k.chat}))
                    }
                    _ => import::take(&paths, id, &here),
                };
                let b = Brought {
                    id: id.clone(),
                    chat,
                    left,
                };
                if tx.blocking_send(Event::Brought(to, b)).is_err() {
                    return;
                }
            }
        });
        Ok(())
    }
    pub(super) fn brought(&mut self, b: Brought) -> io::Result<()> {
        let mut said = json!({"id":b.id,"left":b.left});
        let done = b.chat.and_then(|chat| match chat.get("messages") {
            Some(_) => self.settle(chat),
            None => Ok(s(&chat["id"]).to_owned()),
        });
        match done {
            Ok(id) => said["chat"] = json!(id),
            Err(e) => said["problem"] = json!(e),
        }
        emit(json!({"brought":said}))
    }
    fn settle(&mut self, mut chat: V) -> Result<String, String> {
        let id = s(&chat["id"]).to_owned();
        let model = self.model_of(s(&chat["model"]));
        let (title, cwd) = (chat["title"].clone(), s(&chat["folder"]).to_owned());
        if let Some(old) = self.chats.items.get(&id) {
            if !self.untouched(old) {
                return Err("This chat goes on here just now".into());
            }
            // what was set for it here stays
            let mut all = old.clone();
            for k in ["layers", "view"] {
                remove(&mut all, k);
            }
            for k in ["messages", "updated", "origin", "view"] {
                if let Some(v) = chat.get_mut(k) {
                    all[k] = v.take()
                }
            }
            chat = all
        } else {
            chat["model"] = json!(model);
            chat["title"] = title;
            if cwd.is_empty() || self.put_project(&mut chat, &cwd).is_err() {
                remove(&mut chat, "folder");
            }
        }
        let stored = self.chats.save(&chat);
        stored.map_err(|_| "Could not update chat storage")?;
        let shown: Vec<_> = list(&chat["messages"]).iter().map(chats::preview).collect();
        let mode = chat["mode"].clone();
        let fresh = self.chats.items.insert(id.clone(), chat).is_none();
        self.preview.invalidate();
        self.search.invalidate();
        let told = match fresh {
            true => Ok(()),
            // where it is open it changes, and it opens nowhere
            false => emit(json!({"sync":{"chat":id,"messages":shown,"mode":mode}})),
        };
        told.and_then(|()| self.chats.rows())
            .map_err(|e| e.to_string())?;
        Ok(id)
    }
    /// The same model at a server of ours, or the one that is set.
    fn model_of(&self, name: &str) -> String {
        let of = |p: &V| {
            let mut known = list(&p["models"]).iter().map(|m| s(&m["id"]));
            let found = known.find(|m| !name.is_empty() && m.rsplit('/').next() == Some(name));
            found.map(|m| format!("{}/{m}", s(&p["id"])))
        };
        let usual = s(&self.cfg["model"]);
        let (at, _) = usual.split_once('/').unwrap_or_default();
        let servers = list(&self.cfg["providers"]).iter();
        // the server that is used anyway comes first
        let (first, rest): (Vec<&V>, Vec<&V>) = servers.partition(|p| p["id"] == at);
        first
            .into_iter()
            .chain(rest)
            .find_map(of)
            .unwrap_or(usual.into())
    }
}
