//! Answers of the user to questions and plans, also after a restart of the agent.
use super::queue::{End, FENCELESS};
use super::*;
use policy::{Mode, Scope};

impl Owner {
    pub(super) fn scope(&self, chat: &V) -> Scope {
        Scope {
            root: chat["project"]
                .as_str()
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_dir()),
            home: self.paths.home.clone(),
            settings: self.paths.config.clone(),
        }
    }
    /// The mode of the newest question that names one. Free mode is over when it was taken back, and after the login.
    pub(super) fn mode(chat: &V) -> Mode {
        list(&chat["messages"])
            .iter()
            .rev()
            .find(|m| m["role"] == "user" && m["mode"].is_string())
            .map(|m| Mode::of(&m["mode"]))
            .filter(|m| *m != Mode::Free || chats::Chats::free(chat))
            .unwrap_or_default()
    }
    /// Only remembers what the composer shows. A sent message carries its own mode.
    pub(super) fn choose(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        let mode = Mode::of(&c["mode"]);
        if mode == Mode::Free && !self.may_be_free(id) {
            emit(json!({"note":FENCELESS}))?;
            return self.chats.dialog(id);
        }
        self.chats.set_free(id, mode == Mode::Free)?;
        if let Some(mut chat) = self.chats.items.get(id).cloned() {
            chat["mode"] = json!(mode.name());
            if self.chats.save(&chat).is_err() {
                return emit(json!({"note":"Could not update chat storage"}));
            }
            self.chats.items.insert(id.into(), chat);
        }
        if mode == Mode::Free {
            self.let_go(id)
        }
        Ok(())
    }
    pub(super) fn project(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        let Some(mut chat) = self.chats.items.get(id).cloned() else {
            return emit(json!({"note":"Send a message first, then choose its project"}));
        };
        if self.busy(id) {
            return emit(json!({"note":"Wait for the current response"}));
        }
        if c.get("path").is_some() {
            if s(&c["path"]).is_empty() {
                remove(&mut chat, "project");
                remove(&mut chat, "folder");
            } else {
                match Scope::project(&self.paths.home, std::path::Path::new(s(&c["path"]))) {
                    Ok(root) => {
                        // Where the work is: narrower instructions may lie on the way.
                        chat["folder"] = json!(
                            std::path::Path::new(s(&c["path"]))
                                .canonicalize()
                                .unwrap_or(root.clone())
                        );
                        chat["project"] = json!(root)
                    }
                    Err(e) => return emit(json!({"note":e})),
                }
            }
            if chat["project"] != self.chats.items[id]["project"] {
                remove(&mut chat, "once");
            }
            if self.chats.save(&chat).is_err() {
                return emit(json!({"note":"Could not update chat storage"}));
            }
            self.chats.items.insert(id.into(), chat);
            self.preview.invalidate();
        }
        emit(json!({"project":{"chat":id,"root":self.chats.items[id]["project"]}}))
    }
    pub(super) fn decide(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]).to_owned();
        let fail = |e: &str| emit(json!({"decided":{"chat":id,"step":c["step"],"error":e}}));
        let Some(mut chat) = self.chats.items.get(&id).cloned() else {
            return fail("Chat no longer exists");
        };
        let scope = self.scope(&chat);
        let run_id = list(&chat["messages"])
            .last()
            .map(|m| m["run"]["id"].clone())
            .unwrap_or_default();
        let Some(part) = chat["messages"]
            .as_array_mut()
            .and_then(|m| m.last_mut())
            .and_then(|m| m["parts"].as_array_mut())
            .and_then(|p| {
                p.iter_mut()
                    .find(|p| p["id"] == c["step"] && p["state"] == "question")
            })
        else {
            return fail("This is decided already");
        };
        let planned = part["name"] == "propose_plan";
        if planned != (c["do"] == "plan") {
            return fail("This is another kind of question");
        }
        if c["do"] == "reply-draft" {
            let draft = &c["draft"];
            let questions = list(&part["args"]["questions"]);
            if c["revision"] != part["args"]["revision"]
                || !draft["at"]
                    .as_u64()
                    .is_some_and(|n| n <= questions.len() as u64)
                || !draft["rows"].is_object()
                || draft.to_string().len() > 80_000
            {
                return Ok(());
            }
            // Drafts stay on the chat, outside messages, exports, forks and model context.
            let mut rows = json!({});
            for q in questions {
                let k = s(&q["id"]);
                let a = &draft["rows"][k];
                if a.is_null() {
                    continue;
                }
                if !a["selected"].is_array()
                    || list(&a["selected"]).len() > 8
                    || list(&a["selected"])
                        .iter()
                        .any(|v| !list(&q["options"]).iter().any(|o| o["id"] == *v))
                    || !a["other"].is_string()
                    || s(&a["other"]).chars().count() > 4000
                    || export::redact(s(&a["other"])) != s(&a["other"])
                {
                    return Ok(());
                }
                rows[k] = pick(a, &["selected", "other"]);
            }
            chat["reply"] = json!({"step":c["step"],"revision":c["revision"],"draft":{"at":draft["at"],"rows":rows}});
            if self.chats.save(&chat).is_err() {
                return emit(json!({"note":"Could not save your draft answer"}));
            }
            self.chats.items.insert(id, chat);
            return Ok(());
        }
        let mut reply = json!({});
        if !planned {
            match ask::answer(&part["args"], c) {
                Ok(v) => {
                    reply["told"] = json!(v.to_string());
                    reply["answer"] = v
                }
                Err(e) => return fail(&e),
            }
        } else {
            let revision = part["args"]["revision"].as_u64().unwrap_or(1);
            if c["revision"] != revision || c["digest"] != part["args"]["digest"] {
                return fail("The plan has changed. Look at the newest revision");
            }
            if matches!(s(&c["choice"]), "edit" | "approve")
                && (!run_id.is_string()
                    || part["args"]["run"] != run_id
                    || part["args"]["scope"] != json!(scope.root)
                    || ask::sealed(part["args"].clone(), revision)["digest"] != c["digest"])
            {
                return fail("The project, run or plan has changed. Request a new revision");
            }
            match s(&c["choice"]) {
                "edit" => {
                    let new = match ask::plan(&c["plan"]) {
                        Ok(p) => p,
                        Err(e) => return fail(&e),
                    };
                    let old = part["args"].clone();
                    if part["revisions"].is_null() {
                        part["revisions"] = json!([])
                    }
                    part["revisions"].as_array_mut().unwrap().push(old.clone());
                    part["args"] = match turn::bind_plan(
                        new,
                        &scope,
                        &run_id,
                        old["planId"].clone(),
                        revision + 1,
                    ) {
                        Ok(v) => v,
                        Err(e) => return fail(&e),
                    };
                    run::advance(chat["messages"].as_array_mut().unwrap().last_mut().unwrap());
                    if self.chats.save(&chat).is_err() {
                        return fail("Could not update chat storage");
                    }
                    let message = chats::preview(list(&chat["messages"]).last().unwrap());
                    if let Some(run) = self.queue.active.get_mut(&id) {
                        run.shown = message.clone();
                    }
                    self.chats.items.insert(id.clone(), chat);
                    return emit(json!({"live":{"chat":id,"message":message}}));
                }
                "stay" => {
                    let text = s(&c["text"]).trim();
                    reply["told"] = json!(if text.is_empty() {
                        "The user stays in plan mode and does not want this plan carried out. Do not propose the same plan again without a real change.".to_owned()
                    } else {
                        format!("The user stays in plan mode and asks for changes: {text}")
                    });
                    reply["answer"] = json!({"choice":"stay","text":text})
                }
                "exit" => {
                    reply["told"] = json!(
                        "The user left plan mode. The plan was not approved and nothing of it may run."
                    );
                    reply["answer"] = json!({"choice":"exit"});
                    reply["end"] = json!("exit")
                }
                "approve" => {
                    if turn::base(&part["args"], &scope).as_ref() != Ok(&part["args"]["base"]) {
                        return fail(
                            "Files of this plan have changed since it was made. Ask for a new revision",
                        );
                    }
                    reply["told"] = json!(format!(
                        "The user approved revision {revision} of this plan."
                    ));
                    reply["answer"] = json!({"choice":"approve","revision":revision});
                    reply["end"] = json!("approve")
                }
                _ => return fail("Unknown or invalid command"),
            }
        }
        reply["args"] = part["args"].clone();
        reply["revisions"] = part["revisions"].clone();
        if let Some(run) = self.queue.active.get_mut(&id) {
            return match run.question.take() {
                Some((step, tx)) if c["step"] == step => {
                    let _ = tx.send(reply);
                    emit(json!({"decided":{"chat":id,"step":c["step"]}}))
                }
                other => {
                    run.question = other;
                    fail("This is decided already")
                }
            };
        }
        // The agent started anew meanwhile: write the answer down, then go on.
        turn::settle(part, &reply);
        remove(&mut chat, "reply");
        let message = chat["messages"].as_array_mut().unwrap().last_mut().unwrap();
        if let Some(end) = reply.get("end") {
            message["plan_end"] = end.clone()
        }
        if self.chats.save(&chat).is_err() {
            return fail("Could not update chat storage");
        }
        self.chats.items.insert(id.clone(), chat);
        emit(json!({"decided":{"chat":id,"step":c["step"]}}))?;
        if reply.get("end").is_some() {
            self.after_plan(&id)?;
            return Ok(());
        }
        self.drive(&json!({"do":"resume","chat":id}))
    }
    /// An approved plan starts a new turn in agent mode. True if one has begun.
    pub(super) fn after_plan(&mut self, id: &str) -> io::Result<bool> {
        let Some(mut chat) = self.chats.items.get(id).cloned() else {
            return Ok(false);
        };
        let messages = chat["messages"].as_array_mut().unwrap();
        let Some(last) = messages.last_mut() else {
            return Ok(false);
        };
        let Some(end) = remove(last, "plan_end") else {
            return Ok(false);
        };
        let held = remove(last, "unsent").unwrap_or_default();
        if end != "approve" {
            last["note"] = json!("plan mode left, nothing was run");
            remove(last, "cut");
            if !list(&held).is_empty() {
                last["unsent"] = held
            }
            chat["mode"] = json!("agent");
            self.chats.save(&chat)?;
            self.chats.items.insert(id.into(), chat);
            self.chats.dialog(id)?;
            self.chats.rows()?;
            return Ok(true);
        }
        let plan = list(&last["parts"])
            .iter()
            .rfind(|p| p["name"] == "propose_plan")
            .map(|p| p["args"].clone())
            .unwrap_or_default();
        remove(last, "cut");
        last["note"] = json!(format!("plan approved, revision {}", plan["revision"]));
        let text = format!(
            "Carry out the approved plan, revision {}. Every change still needs its usual approval. If the work turns out to be much larger than the plan, stop and say so.\n\n{}",
            plan["revision"],
            ask::written(&plan)
        );
        messages.push(json!({"id":token(),"role":"user","text":text,"files":[],"context":[],"at":millis(),"auto":true,"mode":"agent","plan":{"revision":plan["revision"],"digest":plan["digest"],"planId":plan["planId"],"scope":plan["scope"],"run":plan["run"],"files":plan["base"]}}));
        // The approved transition is Agent, never a queued draft that goes by itself.
        for follow in list(&held) {
            let mut follow = follow.clone();
            if matches!(s(&follow["mode"]), "autonomous" | "free") {
                follow["mode"] = json!("agent");
            }
            messages.push(follow);
        }
        chat["mode"] = json!("agent");
        self.begin(chat, true)?;
        Ok(true)
    }
    pub(super) fn changes(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        if !self.chats.items.contains_key(id) {
            return emit(json!({"note":"Chat no longer exists"}));
        }
        let mut data = json!({"chat":id});
        if let Some(step) = c["step"].as_str() {
            match edits::hunks(&self.paths, id, step) {
                Ok(rows) => data["places"] = json!({"step":step,"rows":rows}),
                Err(e) => return emit(json!({"note":e})),
            }
        }
        if c["do"] == "undo" && !list(&c["places"]).is_empty() {
            let dry = c["preview"] == true;
            if !dry && self.busy(id) {
                return emit(json!({"note":"Wait for the current response"}));
            }
            match edits::undo_hunks(&self.paths, id, s(&c["step"]), list(&c["places"]), dry) {
                Ok(mut done) => {
                    done["preview"] = json!(dry);
                    data["places"]["undo"] = done
                }
                Err(e) => return emit(json!({"note":e})),
            }
        } else if c["do"] == "undo" {
            let dry = c["preview"] == true;
            if !dry && self.busy(id) {
                return emit(json!({"note":"Wait for the current response"}));
            }
            data["undo"] =
                json!({"preview":dry,"rows":edits::undo(&self.paths, id, list(&c["steps"]), dry)})
        }
        data["rows"] = json!(edits::changes(&self.paths, id));
        emit(json!({"changes":data}))
    }
    pub(super) fn copy(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]).to_owned();
        let Some(chat) = self.chats.items.get(&id).cloned() else {
            return emit(json!({"note":"Chat no longer exists"}));
        };
        if c["do"] == "export" {
            let format = if c["format"] == "json" { "json" } else { "md" };
            let output = c["output"] == true;
            let Ok(text) = export::render(&chat, format, output) else {
                return emit(json!({"note":"Could not prepare the export"}));
            };
            let seal = compact::hash(&json!([id, format, output, compact::hex(text.as_bytes())]));
            if c.get("seal").is_some() && c["seal"] != seal {
                return emit(json!({"note":"The export changed. Preview it again."}));
            }
            if c["preview"] == true {
                let start = (c["offset"].as_u64().unwrap_or_default() as usize).min(text.len());
                if !text.is_char_boundary(start) {
                    return emit(json!({"note":"Invalid preview offset"}));
                }
                let mut end = (start + 8192).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                return emit(
                    json!({"exportPreview":{"chat":id,"format":format,"output":output,"seal":seal,"text":&text[start..end],"offset":start,"end":end,"bytes":text.len()}}),
                );
            }
            return match export::save(&self.paths, format, &text) {
                Ok(path) => emit(json!({"exported":{"chat":id,"path":path}})),
                Err(_) => emit(json!({"note":"The chat could not be exported"})),
            };
        }
        let messages = list(&chat["messages"]);
        let Some(at) = messages.iter().position(|m| {
            m["id"] == c["id"] && m["role"] == "assistant" && m.get("took").is_some()
        }) else {
            return emit(json!({"note":"A branch starts at a finished answer"}));
        };
        match export::fork(&self.paths, &chat, at) {
            Ok(new) => {
                let id = s(&new["id"]).to_owned();
                self.chats.save(&new)?;
                self.chats.items.insert(id.clone(), new);
                self.chats.dialog(&id)?;
                self.chats.rows()
            }
            Err(_) => emit(json!({"note":"The files of this chat could not be copied"})),
        }
    }
    pub(super) fn end_of(run: &queue::Active, message: &V) -> End {
        if run.pause && !message["halt"].is_null() {
            End::Paused
        } else {
            End::Done
        }
    }
}
