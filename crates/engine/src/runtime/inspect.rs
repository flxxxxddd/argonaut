use super::*;
use crate::mentions::Gives;

#[derive(Default)]
pub(super) struct Preview {
    pub generation: u64,
    pub xvii: bool,
    route: Option<(String, String, String)>,
    task: Option<tokio::task::JoinHandle<()>>,
}
impl Preview {
    pub fn invalidate(&mut self) {
        self.route = None;
        self.generation = self.generation.wrapping_add(1);
        if let Some(task) = self.task.take() {
            task.abort()
        }
    }
}
async fn stamped(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
// Names and sizes only: content is shown by the chat itself.
async fn history(messages: &[V], view: &V) -> Vec<V> {
    let mut out = vec![];
    let valid = compact::valid(messages, view);
    let covered = if valid {
        list(&view["covered"]).len()
    } else {
        0
    };
    for (i, m) in messages.iter().enumerate() {
        if i < covered {
            for f in list(&m["files"]).iter().chain(list(&m["context"])) {
                let mut row = pick(f, &["name", "kind", "size"]);
                row["status"] = json!("omitted");
                row["reason"] = json!("in the shortened part of the chat");
                row["message"] = m["id"].clone();
                out.push(row)
            }
            continue;
        }
        for f in list(&m["files"]) {
            let mut row = pick(f, &["name", "kind", "size"]);
            let (status, reason) = if stamped(std::path::Path::new(s(&f["path"]))).await.is_none() {
                ("omitted", "the file is gone")
            } else if f["kind"] == "other" {
                ("local", "only its path is sent")
            } else {
                ("included", "")
            };
            row["status"] = json!(status);
            row["reason"] = json!(reason);
            row["message"] = m["id"].clone();
            out.push(row)
        }
        for c in list(&m["context"]) {
            out.push(json!({"name":c["name"],"kind":"context","size":s(&c["text"]).len(),"status":"included","reason":"","message":m["id"]}))
        }
        for p in list(&m["parts"]).iter().filter(|p| p["type"] == "tool") {
            if valid && let Some(text) = view["results"].get(s(&p["id"])) {
                out.push(json!({"name":export::redact(s(&p["command"])).chars().take(80).collect::<String>(),"kind":"result","size":s(text).len(),"status":"truncated","reason":"shortened to save room","message":m["id"],"step":p["id"]}));
                continue;
            }
            let (told, output) = (s(&p["told"]).len(), s(&p["output"]).len());
            // The user sees the output; the model gets what was told to it.
            if told > 4000 || told + 200 < output {
                out.push(json!({"name":export::redact(s(&p["command"])).chars().take(80).collect::<String>(),"kind":"result","size":told,"status":if s(&p["told"]).contains("the middle is left out") {"truncated"} else {"included"},"reason":"","message":m["id"],"step":p["id"]}))
            }
        }
    }
    out
}
impl Owner {
    pub(super) fn inspect(&mut self, c: &V) -> io::Result<()> {
        self.preview.invalidate();
        let generation = self.preview.generation;
        let id = s(&c["chat"]);
        let mut response = json!({"seq":c["seq"].as_u64(),"chat":id});
        let fail =
            |msg: &str| emit(json!({"inspection":{"seq":response["seq"],"chat":id,"error":msg}}));
        let chat = self.chats.items.get(id).unwrap_or(&V::Null);
        if !id.is_empty() && chat.is_null() {
            return fail("Chat no longer exists");
        }
        if list(&chat["messages"])
            .last()
            .is_some_and(|m| m["role"] == "assistant" && m.get("took").is_none())
        {
            return fail("Wait for the current response");
        }
        let model = c["model"].as_str().unwrap_or_else(|| s(&chat["model"]));
        let Ok(request) = generation::Request::resolve(&self.cfg, model, true) else {
            return fail("Choose an available model");
        };
        self.preview.xvii = request.provider["id"] == "xvii";
        if !request.metadata().is_null() {
            let nonce = token();
            response["route"] = json!(nonce);
            self.preview.route = Some((
                nonce,
                s(&request.provider["id"]).into(),
                request.model.clone(),
            ));
        }
        let mode = if c["mode"].is_string() {
            policy::Mode::of(&c["mode"])
        } else {
            Self::mode(chat)
        };
        let mut request =
            self.tuned_for(request, chat, &c["effort"], capabilities::Role::Main, mode);
        response["trusted"] = json!(chat["trusted"] == true && mode.acts());
        let url = config::fill(s(&request.provider["url"]))
            .ok()
            .and_then(|v| reqwest::Url::parse(&v).ok());
        response["destination"] = json!(
            url.filter(|u| matches!(u.scheme(), "http" | "https"))
                .map(|u| u.origin().ascii_serialization())
        );
        let mut evidence = vec![];
        if self.typed {
            for row in knowledge::instructions(&self.paths, chat)
                .into_iter()
                .chain(knowledge::skills(&self.paths, &self.cfg, chat))
            {
                if let Some(path) = row["path"].as_str() {
                    evidence.push(std::path::PathBuf::from(path));
                }
            }
        }
        response["mode"] = json!(request.mode.name());
        response["effort"] = request.effort.clone();
        request.view = chat["view"].clone();
        request.calibrate(list(&chat["messages"]));
        response["view"] = json!(
            compact::valid(list(&chat["messages"]), &request.view)
                .then(|| view::brief(&request.view))
        );
        let told = layers::sound(list(&chat["messages"]), &chat["layers"]).len();
        response["ready"] = json!(told.saturating_sub(list(&response["view"]["layers"]).len()));
        let mut before = list(&chat["messages"]).to_vec();
        let text = s(&c["text"]).trim().to_owned();
        let files = list(&c["files"]).to_vec();
        let with = list(&c["with"]).to_vec();
        let mut names = pick(c, &["text", "named"]);
        names["root"] = json!(self.root(c));
        let drafted = !text.is_empty() || !files.is_empty() || !with.is_empty();
        response["draft"] = json!(drafted);
        response["usage"] = accounting::report(chat);
        response["usage"]["quick"] = accounting::summary(&self.spent);
        let paths = self.paths.clone();
        let tx = self.tx.clone();
        // Only when asked for: the draft leaves this computer before it is sent.
        let exact = (c["exact"] == true).then(|| self.http.clone());
        self.preview.task = Some(tokio::spawn(async move {
            let platform = tokio::task::spawn_blocking(xvii::installed)
                .await
                .unwrap_or(false);
            // Remember the files before reading them: a later change is then seen.
            let mut stamps: Vec<_> = before
                .iter()
                .flat_map(|m| list(&m["files"]))
                .filter(|f| f["kind"] != "other")
                .map(|f| &f["path"])
                .chain(&files)
                .map(|p| (std::path::PathBuf::from(s(p)), None))
                .collect();
            stamps.extend(evidence.into_iter().map(|p| (p, None)));
            for (path, stamp) in &mut stamps {
                *stamp = stamped(path).await
            }
            let mut sources = history(&before, &request.view).await;
            if drafted {
                let mut kept = vec![];
                for (index, f) in files.iter().enumerate() {
                    let path = std::path::Path::new(s(f));
                    let (info, status, reason) = match attachments::peek(&paths, path).await {
                        Err(e) => (
                            json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"kind":"file"}),
                            "blocked",
                            e,
                        ),
                        Ok(v) if v["kind"] == "convert" => (
                            v,
                            "omitted",
                            "converted to a smaller picture when sent".into(),
                        ),
                        Ok(v) if v["kind"] == "other" => {
                            (v, "local", "only its path is sent".into())
                        }
                        Ok(v) => (v, "included", String::new()),
                    };
                    let mut row = pick(&info, &["name", "kind", "size"]);
                    row["status"] = json!(status);
                    row["reason"] = json!(reason);
                    row["draft"] = json!(true);
                    row["index"] = json!(index);
                    sources.push(row);
                    if matches!(status, "included" | "local") {
                        kept.push(info)
                    }
                }
                for name in &with {
                    let shell = s(name).starts_with("shell:") || s(name).starts_with("failed:");
                    let name = if shell { "terminal" } else { s(name) };
                    sources.push(json!({"name":name,"kind":"capture","status":"omitted","reason":"captured only when sent","draft":true}))
                }
                let mut extra = vec![];
                for one in attachments::named(&paths, &names).await {
                    match one {
                        Gives::Text(v) => {
                            sources.push(json!({"name":v["name"],"kind":"context","size":s(&v["text"]).len(),"status":"included","reason":"","draft":true}));
                            extra.push(v)
                        }
                        Gives::File(path) => {
                            if let Ok(info) = attachments::peek(&paths, &path).await
                                && !matches!(s(&info["kind"]), "convert" | "other")
                            {
                                let mut row = pick(&info, &["name", "kind", "size"]);
                                row["status"] = json!("included");
                                row["reason"] = json!("");
                                row["draft"] = json!(true);
                                sources.push(row);
                                kept.push(info)
                            }
                        }
                    }
                }
                before.push(json!({"role":"user","text":text,"files":kept,"context":extra}))
            }
            // Known pieces are missing from the number, so it is a lower bound.
            let partial = sources
                .iter()
                .any(|v| v["draft"] == true && matches!(s(&v["status"]), "omitted" | "blocked"));
            match request
                .snapshot(&before, &[], request.max(), platform)
                .await
            {
                Ok(snapshot) => {
                    // Derive the preview from the final wire definitions, not a second tool list.
                    let tools: Vec<_> = list(&snapshot.body["tools"])
                        .iter()
                        .map(|t| {
                            let (tool, key) = if t["function"].is_object() {
                                (&t["function"], "parameters")
                            } else {
                                (t, "input_schema")
                            };
                            let properties: Vec<_> = tool[key]["properties"]
                                .as_object()
                                .into_iter()
                                .flat_map(|o| o.keys())
                                .take(32)
                                .collect();
                            json!({"name":tool["name"],"fields":properties})
                        })
                        .collect();
                    response["tools"] = json!(tools);
                    if snapshot.body.get("system").is_some()
                        || snapshot.body["messages"][0]["role"] == "system"
                    {
                        let mut extra = request.extra.clone();
                        if let Ok(key) = config::fill(s(&request.provider["key"]))
                            && !key.is_empty()
                        {
                            extra = extra.replace(&key, "(hidden)");
                        }
                        let filtered = export::redact(&extra);
                        response["guidance"] =
                            json!(filtered.chars().take(4000).collect::<String>());
                        response["clipped"] = json!(filtered.chars().count() > 4000);
                    }
                    response["context"] = snapshot.report;
                    if partial {
                        remove(&mut response["context"], "estimatedInputCost");
                    }
                    response["partial"] = json!(partial);
                    response["sources"] = json!(sources)
                }
                Err(_) => response["error"] = json!("Could not read conversation attachments"),
            }
            if let Some(client) = exact.filter(|_| response["context"].is_object()) {
                if tx
                    .send(Event::Inspected(generation, response.clone()))
                    .await
                    .is_err()
                {
                    return;
                }
                if request.count(&client, &before, &[], platform).await
                    && let Ok(snapshot) = request
                        .snapshot(&before, &[], request.max(), platform)
                        .await
                {
                    response["context"] = snapshot.report;
                    if partial {
                        remove(&mut response["context"], "estimatedInputCost");
                    }
                }
            }
            let stale = json!({"seq":response["seq"],"chat":response["chat"],"stale":true,"error":"A file changed. Inspect again."});
            if tx
                .send(Event::Inspected(generation, response))
                .await
                .is_err()
                || stamps.is_empty()
            {
                return;
            }
            // Ends with the next preview, a sent message or a changed setting.
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                for (path, stamp) in &stamps {
                    if stamped(path).await != *stamp {
                        let _ = tx.send(Event::Inspected(generation, stale)).await;
                        return;
                    }
                }
            }
        }));
        Ok(())
    }
}

impl Owner {
    pub(super) fn set_limit(&mut self, c: &V) -> io::Result<()> {
        let Some((_, provider, model)) = self
            .preview
            .route
            .as_ref()
            .filter(|(nonce, _, _)| c["route"] == *nonce)
        else {
            return emit(json!({"note":"Inspect this model again before changing its limit"}));
        };
        let mut next = self.cfg.clone();
        let Some(m) = next["providers"]
            .as_array_mut()
            .and_then(|a| a.iter_mut().find(|p| p["id"] == *provider))
            .and_then(|p| p["models"].as_array_mut())
            .and_then(|a| a.iter_mut().find(|m| m["id"] == *model))
        else {
            return Ok(());
        };
        if c.get("input") == Some(&V::Null) {
            remove(m, "ownInput");
        } else if let Some(n) = c["input"]
            .as_u64()
            .filter(|n| (1..=999_999_999).contains(n))
        {
            m["ownInput"] = json!(n)
        } else {
            return emit(json!({"note":"Enter a positive input token limit"}));
        }
        self.commit(next)?;
        Ok(())
    }
}
