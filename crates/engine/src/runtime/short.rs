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
    /// Work that may turn out to be for nothing is only for the quick model, not for the one that answers.
    pub(super) fn is_quick(&self, r: &Request) -> bool {
        Request::resolve(&self.cfg, "alias:fast", false).is_ok_and(|f| f.route() == r.route())
    }
    /// A name for a chat, once it is clear what it is about: a greeting says nothing, the next question may.
    pub(super) fn title(&self, id: &str) {
        let c = &self.chats.items[id];
        // only the one that is taken needs a name
        if race::runs(c) {
            return;
        }
        // what a branch has taken along is in the name of its chat already
        let own = c["branched"].as_u64().unwrap_or(0) as usize;
        let own = list(&c["messages"]).get(own..).unwrap_or(&[]);
        let asked: Vec<&V> = own
            .iter()
            .filter(|m| m["role"] == "user" && chats::by_hand(m).is_none())
            .collect();
        let Some(answer) = own.last().filter(|m| m["role"] == "assistant") else {
            return;
        };
        if c["named"] == true
            || !answer["error"].is_null()
            || asked.is_empty()
            || asked.len() > NAMED_BY
        {
            return;
        }
        let Ok(mut req) = self.quickest(s(&c["model"])) else {
            return;
        };
        let mut prompt = "<chat>\n".to_owned();
        if own.len() < list(&c["messages"]).len() {
            prompt += &format!(
                "(It goes on from another chat, \"{}\". Its own name says what is new in it.)\n\n",
                s(&c["title"]).trim_end_matches(export::BRANCH)
            )
        }
        for m in &asked {
            let mut question = s(&m["text"]).to_owned();
            if question.is_empty() {
                let files = list(&m["files"]).iter().map(|f| s(&f["name"]));
                question = files.collect::<Vec<_>>().join(", ")
            }
            let most = 1500 / asked.len();
            let question: String = question.chars().take(most).collect();
            prompt += &format!("Question: {question}\n\n")
        }
        let answer: String = list(&answer["parts"])
            .iter()
            .filter(|p| p["type"] == "text")
            .flat_map(|p| s(&p["text"]).chars())
            .take(600)
            .collect();
        prompt += &format!("Answer: {answer}\n</chat>\n\n{}", context::TITLE);
        let messages = [json!({"role":"user","content":prompt})];
        let tx = self.tx.clone();
        let client = self.http.clone();
        let id = id.to_owned();
        let first = c["messages"][0]["id"].clone();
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
            let title = named_so(&text);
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
                self.ledger.aside(&id, &entry);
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
/// After so many questions without a subject a chat keeps its first words as its name.
const NAMED_BY: usize = 4;
/// The name in the answer of a model, or nothing when it had none to give.
fn named_so(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = words.trim_matches(|c| "\"'«»“”*#. ".contains(c));
    if !name.chars().any(char::is_alphanumeric) {
        return String::new();
    }
    name.chars().take(70).collect()
}
#[cfg(test)]
mod tests {
    use super::named_so;

    #[test]
    fn a_name_or_none() {
        assert_eq!(
            named_so("\n \"Звук после  обновления.\"\n\nmore"),
            "Звук после обновления"
        );
        for none in ["-", " \"-\" ", "—", "", "\n", "..."] {
            assert_eq!(named_so(none), "", "{none:?}")
        }
    }
}
