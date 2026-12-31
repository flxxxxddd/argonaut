use super::*;

impl Owner {
    pub(super) fn care(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        match s(&c["do"]) {
            "doctor" => {
                emit(
                    json!({"doctor":{"rows":doctor::local(&self.paths, &self.cfg),"done":c["network"]!=true}}),
                )?;
                if c["network"] == true {
                    let targets: Vec<_> = list(&self.cfg["providers"])
                        .iter()
                        .filter(|p| s(&c["id"]).is_empty() || p["id"] == c["id"])
                        .cloned()
                        .collect();
                    let tx = self.tx.clone();
                    let http = self.http.clone();
                    tokio::spawn(async move {
                        let mut rows = vec![];
                        for p in targets {
                            rows.push(doctor::network(&http, &p).await)
                        }
                        let _ = tx
                            .send(Event::Say(
                                json!({"doctor":{"rows":rows,"network":true,"done":true}}),
                            ))
                            .await;
                    });
                }
            }
            "handoff" => {
                let Some(chat) = self.chats.items.get(id) else {
                    return emit(json!({"handoff":{"chat":id,"error":"Chat no longer exists"}}));
                };
                let text = handoff::draft(chat);
                emit(
                    json!({"handoff":{"chat":id,"text":text,"tokens":text.len().div_ceil(3),"model":chat["model"],"at":millis(),"active":self.busy(id)}}),
                )?
            }
            _ => {
                let text = s(&c["text"]).trim();
                if text.is_empty() || text.len() > 400_000 {
                    return emit(
                        json!({"handoff":{"chat":id,"error":"The text is empty or too long"}}),
                    );
                }
                // Text only: no trust, no waiting approval, no process comes along.
                let new = token();
                let from = self
                    .chats
                    .items
                    .get(id)
                    .map(|c| s(&c["title"]))
                    .unwrap_or_default();
                let title: String = format!("{from}, continued")
                    .trim_start_matches(", ")
                    .chars()
                    .take(120)
                    .collect();
                let model = if s(&c["model"]).is_empty() {
                    &self.cfg["model"]
                } else {
                    &c["model"]
                };
                let chat = json!({"id":new,"created":millis(),"updated":millis(),"title":title,"named":true,"pinned":false,"model":model,"messages":[],"handoff":{"text":text,"from":id}});
                if self.chats.save(&chat).is_err() {
                    return emit(
                        json!({"handoff":{"chat":id,"error":"Could not update chat storage"}}),
                    );
                }
                self.chats.items.insert(new.clone(), chat);
                self.chats.dialog(&new)?;
                self.chats.rows()?;
                emit(json!({"handoff":{"chat":new,"created":true,"text":text}}))?
            }
        }
        Ok(())
    }
}
