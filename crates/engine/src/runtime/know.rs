//! Commands around instructions, skills, memory and profiles. All of it is local.
use super::*;

/// What one run may use, fixed when it starts.
#[derive(Clone, Default)]
pub(super) struct Known {
    pub skills: Vec<V>,
    /// "auto", "ask" or "off".
    pub memory: String,
    pub root: Option<String>,
    pub hidden: Vec<String>,
}
impl Owner {
    pub(super) fn known(&self, chat: &V, mode: policy::Mode) -> Known {
        let root = chat["project"].as_str().map(str::to_owned);
        let skills: Vec<_> = knowledge::skills(&self.paths, &self.cfg, chat)
            .into_iter()
            .filter(|r| r["on"] == true)
            .collect();
        // Only a chosen project has a memory of its own; the rest needs the user.
        let memory = if chat["private"] == true || root.is_none() {
            "off".into()
        } else {
            let store = memory::load(&self.paths, root.as_deref());
            memory::mode(&self.cfg, &store).to_owned()
        };
        let mut hidden = vec![];
        if skills.is_empty() {
            hidden.push("load_skill".into())
        }
        if workers::mode(&self.cfg, chat) == "off" || self.scope(chat).root.is_none() {
            hidden.push("delegate".into())
        }
        if memory == "off" || mode == policy::Mode::Plan {
            hidden.push("remember".into())
        }
        if moves::follows(&self.cfg) == "off" || race::runs(chat) || race::copies(chat) {
            hidden.push("work_in".into())
        }
        if self.cfg["agent"]["screens"]["on"] == false || race::copies(chat) {
            hidden.push("screen".into())
        }
        let api = config::resolve(&self.cfg, s(&chat["model"]))
            .map(|(p, _)| context::Api::of(p))
            .unwrap_or(context::Api::Anthropic);
        hidden.extend(web::Web::of(&self.cfg).hidden(api));
        if let Some(only) = chat["tools"].as_array() {
            hidden.extend(
                policy::TOOLS
                    .iter()
                    .filter(|t| !only.iter().any(|o| o == *t))
                    .map(|t| t.to_string()),
            )
        }
        Known {
            skills,
            memory,
            root,
            hidden,
        }
    }
    pub(super) fn facts(&self, chat: &V) -> Vec<V> {
        if chat["private"] == true {
            return vec![];
        }
        memory::chosen(&self.paths, &self.cfg, chat["project"].as_str())
    }
    fn keep(&mut self, id: &str, chat: V) -> io::Result<bool> {
        if self.chats.save(&chat).is_err() {
            emit(json!({"note":"Could not update chat storage"}))?;
            return Ok(false);
        }
        self.chats.items.insert(id.into(), chat);
        self.preview.invalidate();
        Ok(true)
    }
    pub(super) fn know(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]).to_owned();
        let mut chat = self.chats.items.get(&id).cloned().unwrap_or(V::Null);
        let real = !chat.is_null();
        let nothing = || emit(json!({"note":"Send a message first"}));
        match s(&c["do"]) {
            "instructions" | "skills" => {
                let rows = |o: &Self, chat: &V| {
                    if c["do"] == "skills" {
                        knowledge::skills(&o.paths, &o.cfg, chat)
                    } else {
                        knowledge::instructions(&o.paths, chat)
                    }
                };
                if let Some(choice) = c["choice"].as_str() {
                    if matches!(choice, "on" | "off") {
                        let mut next = self.cfg.clone();
                        next["agent"]["skills"][s(&c["id"])] = json!(choice == "on");
                        self.commit(next)?;
                    } else if !real {
                        return nothing();
                    } else if matches!(choice, "pin" | "unpin") {
                        let mut pins = list(&chat["skills"]).to_vec();
                        pins.retain(|p| *p != c["id"]);
                        if choice == "pin" {
                            pins.push(c["id"].clone())
                        }
                        chat["skills"] = json!(pins);
                        self.keep(&id, chat.clone())?;
                    } else {
                        let all = rows(self, &chat);
                        if let Err(e) = knowledge::approve(&self.paths, &all, c, &mut chat) {
                            emit(json!({"note":e}))?
                        } else {
                            self.keep(&id, chat.clone())?;
                        }
                    }
                    self.preview.invalidate()
                }
                emit(json!({s(&c["do"]):{"chat":id,"rows":rows(self, &chat)}}))
            }
            "memory" => {
                let project = chat["project"].as_str().map(str::to_owned);
                let scope = if c["scope"] == "global" {
                    None
                } else {
                    project.clone()
                };
                if c["scope"] == "project" && project.is_none() {
                    return emit(json!({"note":"This chat has no project"}));
                }
                let done = match s(&c["act"]) {
                    "" => Ok(()),
                    "save" => memory::put(
                        &self.paths,
                        scope.as_deref(),
                        s(&c["text"]),
                        s(&c["id"]),
                        false,
                        "",
                    )
                    .map(|_| ()),
                    "change" => memory::change(&self.paths, scope.as_deref(), c),
                    "private" => {
                        if !real {
                            return nothing();
                        }
                        chat["private"] = json!(c["on"] == true);
                        self.keep(&id, chat.clone())?;
                        Ok(())
                    }
                    _ => Err("Unknown or invalid command".into()),
                };
                if let Err(e) = done {
                    emit(json!({"note":e}))?
                }
                self.preview.invalidate();
                let used = self.facts(&chat);
                let read = |scope: Option<&str>| {
                    let v = memory::load(&self.paths, scope);
                    let mut facts = list(&v["facts"]).to_vec();
                    for f in &mut facts {
                        f["used"] = json!(used.iter().any(|u| u["id"] == f["id"]))
                    }
                    json!({"mode":memory::mode(&self.cfg, &v),"facts":facts})
                };
                emit(
                    json!({"memory":{"chat":id,"root":project,"private":chat["private"]==true,"global":read(None),"project":project.as_deref().map(|p| read(Some(p)))}}),
                )
            }
            "profile-save" | "profile-drop" => {
                let mut own = list(&self.cfg["agent"]["profiles"]).to_vec();
                if c["do"] == "profile-save" {
                    let p = match profiles::checked(&c["profile"]) {
                        Ok(p) => p,
                        Err(e) => return emit(json!({"note":e})),
                    };
                    match own.iter().position(|o| o["id"] == p["id"]) {
                        Some(i) => own[i] = p,
                        None if own.len() < 50 => own.push(p),
                        None => return emit(json!({"note":"There are 50 profiles already"})),
                    }
                } else {
                    own.retain(|o| o["id"] != c["id"])
                }
                let mut next = self.cfg.clone();
                next["agent"]["profiles"] = json!(own);
                self.commit(next)?;
                emit(json!({"profiles":{"chat":id,"rows":profiles::all(&self.cfg)}}))
            }
            // "profiles" with an id: a preview, or the change itself.
            _ => {
                let mut out = json!({"chat":id,"rows":profiles::all(&self.cfg)});
                if let Some(want) = c["id"].as_str() {
                    let Some(p) = profiles::all(&self.cfg)
                        .into_iter()
                        .find(|p| p["id"] == want)
                    else {
                        return emit(json!({"note":"There is no such profile"}));
                    };
                    if !real {
                        chat = json!({"model":c["model"]})
                    }
                    if c["preview"] != true && !real {
                        return nothing();
                    }
                    if c["preview"] != true && self.busy(&id) {
                        return emit(json!({"note":"Wait for the current response"}));
                    }
                    out["change"] = profiles::apply(&self.cfg, &mut chat, &p);
                    out["change"]["id"] = json!(want);
                    let seal =
                        compact::hash(&json!([p, out["change"], chat["project"], chat["limits"]]));
                    if c.get("seal").is_some() && c["seal"] != seal {
                        return emit(
                            json!({"note":"The profile or chat has changed. Preview it again"}),
                        );
                    }
                    out["change"]["seal"] = json!(seal);
                    if c["preview"] != true && self.keep(&id, chat)? {
                        out["change"]["done"] = json!(true);
                        self.chats.dialog(&id)?
                    }
                }
                emit(json!({"profiles":out}))
            }
        }
    }
}
