use super::*;
use tokio::sync::oneshot;

/// A view found while answering. The owner stores it before the request leaves.
pub(super) struct Folded {
    pub chat: String,
    pub message: V,
    pub view: V,
    pub ack: oneshot::Sender<bool>,
}
#[derive(Default)]
pub(super) struct Plan {
    generation: u64,
    offer: Option<(String, V)>,
    task: Option<tokio::task::JoinHandle<()>>,
}
/// `auto`: a quick model retells the earlier part, paid. `local`: the engine cuts it, free.
pub(super) fn mode(cfg: &V) -> &str {
    match s(&cfg["agent"]["compact"]) {
        "manual" => "manual",
        "local" => "local",
        _ => "auto",
    }
}
/// What a window has to know about the engine it talks to.
pub(super) fn engine(cfg: &V) -> V {
    let mut v = json!({"engine":1,"compact":mode(cfg),"release":env!("CARGO_PKG_VERSION")});
    if protocol::Hub::get().is_some() {
        v["detached"] = json!(true)
    }
    v
}
pub(super) fn brief(view: &V) -> V {
    let mut out = pick(
        view,
        &[
            "id", "at", "method", "model", "spent", "keep", "before", "after", "digest", "layers",
        ],
    );
    out["covered"] = json!(list(&view["covered"]).len());
    out["results"] = json!(view["results"].as_object().map(|o| o.len()).unwrap_or(0));
    out
}
fn install(chat: &mut V, mut view: V) {
    // One step back is enough: every view is built from the stored messages.
    if let Some(mut old) = remove(chat, "view") {
        remove(&mut old, "previous");
        view["previous"] = old
    }
    chat["view"] = view
}
impl Owner {
    pub(super) fn folded(&mut self, f: Folded) -> io::Result<()> {
        let Some(chat) = self.chats.items.get(&f.chat).filter(|c| {
            list(&c["messages"])
                .last()
                .is_some_and(|m| m["id"] == f.message && m.get("took").is_none())
        }) else {
            return Ok(());
        };
        let mut next = chat.clone();
        install(&mut next, f.view);
        let saved = self.chats.save(&next).is_ok();
        if saved {
            emit(json!({"compacted":{"chat":f.chat,"auto":true,"view":brief(&next["view"])}}))?;
            self.chats.items.insert(f.chat, next);
        }
        let _ = f.ack.send(saved);
        Ok(())
    }
    pub(super) fn compact(&mut self, c: &V) -> io::Result<()> {
        let op = s(&c["do"]);
        if op == "compact-mode" {
            let mode = s(&c["mode"]);
            if !matches!(mode, "auto" | "local" | "manual") {
                return emit(json!({"note":"Use auto, local or manual"}));
            }
            let mut next = self.cfg.clone();
            next["agent"]["compact"] = json!(mode);
            if self.commit(next)? {
                emit(engine(&self.cfg))?
            }
            return Ok(());
        }
        let id = s(&c["chat"]).to_owned();
        self.plan.generation += 1;
        if let Some(task) = self.plan.task.take() {
            task.abort()
        }
        let fail = |e: &str| emit(json!({"compaction":{"chat":id,"error":e}}));
        let Some(chat) = self.chats.items.get(&id) else {
            return fail("Chat no longer exists");
        };
        if self.busy(&id) {
            return fail("Wait for the current response");
        }
        if op != "compact" {
            let mut next = chat.clone();
            if op == "compact-apply" {
                let Some((_, view)) = self.plan.offer.take().filter(|(chat, view)| {
                    *chat == id
                        && view["id"] == c["id"]
                        && compact::valid(list(&next["messages"]), view)
                }) else {
                    return fail("The chat changed. Preview it again.");
                };
                install(&mut next, view)
            } else {
                let Some(mut old) = remove(&mut next, "view") else {
                    return fail("Nothing is shortened");
                };
                if let Some(previous) = remove(&mut old, "previous") {
                    next["view"] = previous
                }
            }
            if self.chats.save(&next).is_err() {
                return fail("Could not update chat storage");
            }
            let view = next.get("view").map(brief);
            self.chats.items.insert(id.clone(), next);
            self.preview.invalidate();
            return emit(json!({"compacted":{"chat":id,"auto":false,"view":view}}));
        }
        let request = generation::Request::resolve(&self.cfg, s(&chat["model"]), true);
        let Ok(request) = request else {
            return fail("Choose an available model");
        };
        let mut request = self.tuned(request, chat, &V::Null, capabilities::Role::Main);
        let messages = list(&chat["messages"]).to_vec();
        request.view = chat["view"].clone();
        request.calibrate(&messages);
        let keep = s(&c["keep"]).trim();
        let keep: String = if keep.is_empty() {
            s(&chat["view"]["keep"])
        } else {
            keep
        }
        .chars()
        .take(2000)
        .collect();
        let generation = self.plan.generation;
        let teller = (c["by"] == "model").then(|| self.quickest(s(&chat["model"])));
        let client = self.http.clone();
        let tx = self.tx.clone();
        let c = c.clone();
        self.plan.task = Some(tokio::spawn(async move {
            let platform = tokio::task::spawn_blocking(xvii::installed)
                .await
                .unwrap_or(false);
            // Asked for by hand: fold everything but the last turn, however small.
            let (result, entry) = match teller {
                None => (
                    compact::plan(&mut request, &messages, &[], platform, &keep, 0, true).await,
                    None,
                ),
                Some(Err(e)) => (Err(e), None),
                Some(Ok(mut t)) => {
                    // A new telling from the start: what was told before may be what is wrong.
                    request.view = V::Null;
                    let mut result = compact::retold(
                        &mut request,
                        &mut t,
                        &client,
                        &messages,
                        &[],
                        platform,
                        &keep,
                        0,
                    )
                    .await;
                    let entry = t.settle();
                    if let (Ok(Some(view)), Some(e)) = (&mut result, &entry) {
                        view["spent"] = accounting::single(e)
                    }
                    (result, entry)
                }
            };
            let _ = tx.send(Event::Planned(generation, c, result, entry)).await;
        }));
        Ok(())
    }
    pub(super) fn planned(
        &mut self,
        generation: u64,
        c: V,
        result: Result<Option<V>, String>,
        entry: Option<accounting::Entry>,
    ) -> io::Result<()> {
        // Paid is paid, whether the offer is taken or not.
        if let Some(e) = entry
            && let Some(mut chat) = self.chats.items.get(s(&c["chat"])).cloned()
        {
            self.ledger.aside(s(&c["chat"]), &e);
            accounting::aside(&mut chat["service"], e);
            self.chats.save(&chat)?;
            self.chats.items.insert(s(&c["chat"]).into(), chat);
        }
        if generation != self.plan.generation {
            return Ok(());
        }
        let id = s(&c["chat"]);
        let data = match result {
            Err(e) => json!({"chat":id,"error":e}),
            Ok(None) => json!({"chat":id,"error":"Nothing to shorten here"}),
            Ok(Some(view)) => {
                let mut data = brief(&view);
                data["chat"] = json!(id);
                data["paid"] = json!(view["method"] == "model");
                self.plan.offer = Some((id.into(), view));
                data
            }
        };
        emit(json!({"compaction":data}))
    }
}
