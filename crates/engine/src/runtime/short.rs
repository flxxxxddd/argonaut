use super::*;
use crate::generation::Request;
use std::time::Instant;
impl Owner {
    pub(super) fn quick(&mut self, c: &V) {
        if let Some(task) = self.short.take() {
            task.abort()
        }
        self.short_id += 1;
        if c["do"] == "quick-stop" {
            return;
        }
        let seq = self.short_id;
        let selected = s(&c["model"]);
        let request = Request::resolve(
            &self.cfg,
            if selected.is_empty() {
                "alias:fast"
            } else {
                selected
            },
            false,
        )
        .or_else(|_| Request::resolve(&self.cfg, s(&self.cfg["model"]), false));
        let request =
            request.map(|r| self.tuned(r, &V::Null, &V::Null, capabilities::Role::Service));
        let client = self.http.clone();
        let tx = self.tx.clone();
        let id = c["id"].clone();
        let messages = [json!({"role":"user","content":generation::quick(c)})];
        self.short = Some(tokio::spawn(async move {
            let mut text = String::new();
            let mut drawn: Option<Instant> = None;
            let result = match request {
                Ok(mut req) => {
                    let result = req
                        .ask(&client, &[], &messages, |kind, bit, _| {
                            if kind == "text" {
                                text += bit;
                                if drawn.is_none_or(|v| v.elapsed() >= Duration::from_millis(70)) {
                                    drawn = Some(Instant::now());
                                    let _ = tx
                                        .try_send(Event::Quick(seq, json!({"id":id,"text":text})));
                                }
                            }
                        })
                        .await;
                    let _ = tx.send(Event::Spent(req.settle())).await;
                    result.map_err(|e| e.message())
                }
                Err(e) => Err(e),
            };
            let mut data = json!({"id":id,"text":text.trim(),"done":true});
            if let Err(e) = result {
                data["error"] = json!(e)
            }
            let _ = tx.send(Event::Quick(seq, data)).await;
        }))
    }
    /// The quick model, if it lives on the same server: the chat goes nowhere else.
    pub(super) fn quickest(&self, model: &str) -> Result<Request, String> {
        let own = Request::resolve(&self.cfg, model, false)?;
        let r = match Request::resolve(&self.cfg, "alias:fast", false) {
            Ok(fast) if fast.provider["id"] == own.provider["id"] => fast,
            _ => own,
        };
        Ok(self.tuned(r, &V::Null, &V::Null, capabilities::Role::Service))
    }
    pub(super) fn title(&self, id: &str) {
        let c = &self.chats.items[id];
        let msgs = list(&c["messages"]);
        if msgs.len() != 2 || c["named"] == true || msgs[1].get("error").is_some() {
            return;
        }
        let Ok(mut req) = self.quickest(s(&c["model"])) else {
            return;
        };
        let mut question = s(&msgs[0]["text"]).to_owned();
        if question.is_empty() {
            question = list(&msgs[0]["files"])
                .iter()
                .map(|f| s(&f["name"]))
                .collect::<Vec<_>>()
                .join(", ")
        }
        let answer: String = list(&msgs[1]["parts"])
            .iter()
            .filter(|p| p["type"] == "text")
            .flat_map(|p| s(&p["text"]).chars())
            .take(600)
            .collect();
        let prompt = format!(
            "{}Question: {}\n\nAnswer: {answer}",
            context::TITLE,
            question.chars().take(1500).collect::<String>()
        );
        let messages = [json!({"role":"user","content":prompt})];
        let tx = self.tx.clone();
        let client = self.http.clone();
        let id = id.to_owned();
        let first = msgs[0]["id"].clone();
        tokio::spawn(async move {
            let mut text = String::new();
            let result = req
                .ask(&client, &[], &messages, |kind, bit, _| {
                    if kind == "text" {
                        text += bit
                    }
                })
                .await;
            let entry = req.settle();
            if result.is_err() {
                text.clear()
            }
            let title: String = text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .trim_matches(|c| "\"'«»“”*#. ".contains(c))
                .chars()
                .take(70)
                .collect();
            let _ = tx.send(Event::Title(id, first, title, entry)).await;
        });
    }
    pub(super) fn named(
        &mut self,
        id: String,
        first: V,
        title: String,
        entry: Option<accounting::Entry>,
    ) -> io::Result<()> {
        if let Some(mut chat) = self.chats.items.get(&id).cloned() {
            if let Some(entry) = entry {
                accounting::record(&mut chat["service"], entry)
            }
            if chat["named"] != true && chat["messages"][0]["id"] == first && !title.is_empty() {
                chat["named"] = json!(true);
                chat["title"] = json!(title);
            }
            self.chats.save(&chat)?;
            self.chats.items.insert(id, chat);
            self.chats.rows()?
        }
        Ok(())
    }
}
