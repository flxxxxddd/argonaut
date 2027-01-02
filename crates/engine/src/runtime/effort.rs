use super::*;
use capabilities::Role;

impl Owner {
    pub(super) fn tuned(
        &self,
        r: generation::Request,
        chat: &V,
        once: &V,
        role: Role,
    ) -> generation::Request {
        self.tuned_for(r, chat, once, role, Self::mode(chat))
    }
    pub(super) fn tuned_for(
        &self,
        r: generation::Request,
        chat: &V,
        once: &V,
        role: Role,
        mode: policy::Mode,
    ) -> generation::Request {
        let mut r = self.compatibility.bind(r);
        r.mode = mode;
        if role == Role::Main {
            self.equip(&mut r, chat)
        }
        r.effort = capabilities::resolve(&self.cfg, chat, once, &r.route(), role, &r.reasoning());
        r
    }
    /// The same for a request and for its preview.
    fn equip(&self, r: &mut generation::Request, chat: &V) {
        r.typed = self.typed;
        r.extra += &knowledge::about(&self.paths);
        if self.typed
            && let Some(root) = self.scope(chat).root
        {
            r.extra += &format!(
                "\n\nThe project of this chat is {}. Paths of the file tools are relative to it, and run_command starts in it.",
                root.display()
            );
            r.extra += &race::note(chat);
            let fence = fence::Fence::of(&self.cfg);
            if fence.on && r.mode.acts() {
                r.extra += &fence.note(r.mode == policy::Mode::Free)
            }
        }
        if self.typed {
            r.hidden = self.known(chat, r.mode).hidden;
            if r.mode != policy::Mode::Chat && !r.hidden.iter().any(|t| t == "work_in") {
                r.extra += match self.scope(chat).root {
                    Some(_) => {
                        "\nWhen the work moves to another project, call work_in with its folder before you go on there."
                    }
                    None => {
                        "\n\nThis chat has no project yet, so each file is asked for. As soon as it is clear in which folder the work is, call work_in with it."
                    }
                }
            }
            if r.mode.acts() && !r.hidden.iter().any(|t| t == "screen") {
                r.extra += &self.eyes.note()
            }
            if moves::skips(&self.cfg) && r.mode.acts() {
                r.extra += "\n\nThe user has turned the questions off: every step runs at once, also outside the project, and nobody looks at it first. Think before what can not be undone, and leave what was not asked for."
            }
            if r.mode.acts()
                && self.cfg["agent"]["workers"]["isolate"] == true
                && !r.hidden.iter().any(|t| t == "delegate")
            {
                r.extra += "\nIsolated edits are enabled. The implement role needs explicit approval and a list of existing, clean tracked files. Its changes stay in a copy; the user takes or drops them with a button.";
            }
            r.more = list(&self.cfg["agent"]["mcp"])
                .iter()
                .filter(|v| chat["tools"].is_null() && mcp::active(v))
                .flat_map(mcp::definitions)
                .collect();
            r.extra += &knowledge::text(&self.paths, &self.cfg, chat);
            r.extra += &memory::text(&self.facts(chat))
        }
    }
    fn effort_state(&self, id: &str, reference: &str) -> V {
        let chat = self.chats.items.get(id).unwrap_or(&V::Null);
        let reference = if reference.is_empty() {
            s(&chat["model"])
        } else {
            reference
        };
        let Ok(r) = generation::Request::resolve(&self.cfg, reference, true) else {
            return json!({"chat":id,"error":"Choose an available model"});
        };
        // The selector only needs the route. Do not scan project files for every click.
        let mut r = self.compatibility.bind(r);
        let route = r.route();
        r.effort = capabilities::resolve(
            &self.cfg,
            chat,
            &V::Null,
            &route,
            Role::Main,
            &r.reasoning(),
        );
        let prefs = &self.cfg["agent"]["effort"];
        json!({"chat":id,"route":route,"record":r.reasoning(),"next":r.effort,
            "saved":{"chat":chat["effort"][&route],"model":prefs["routes"][&route],"global":prefs["global"],"roles":prefs["roles"]},
            "cache":{"possible":r.api()==context::Api::Anthropic,"on":r.cached,"refused":r.limits.no_cache}})
    }
    /// `capabilities`, `effort` and `cache`: local answers, no inference.
    pub(super) fn tune(&mut self, c: &V) -> io::Result<()> {
        let id = s(&c["chat"]);
        let state = self.effort_state(id, s(&c["model"]));
        if c["do"] == "capabilities" || state.get("error").is_some() {
            return emit(json!({"effort":state}));
        }
        let mut next = self.cfg.clone();
        if c["do"] == "cache" {
            let provider = s(&state["route"]).split('/').next().unwrap_or_default();
            next["agent"]["cache"][provider] = json!(c["on"] == true);
        } else {
            let value = s(&c["value"]);
            let record = &state["record"];
            let known = matches!(value, "inherit" | "default" | "auto")
                || list(&record["values"]).iter().any(|v| v == value)
                || record["control"] == "token_budget"
                    && value.parse::<u64>().is_ok_and(|n| {
                        Some(n) >= record["min"].as_u64() && Some(n) <= record["max"].as_u64()
                    });
            if !known {
                return emit(
                    json!({"note":"The server does not offer this effort for this model"}),
                );
            }
            let value = if value == "inherit" {
                V::Null
            } else {
                json!(value)
            };
            let route = s(&state["route"]);
            match s(&c["scope"]) {
                "chat" => {
                    let Some(mut chat) = self.chats.items.get(id).cloned() else {
                        return emit(
                            json!({"note":"Send a message first, or choose it for the model"}),
                        );
                    };
                    chat["effort"][route] = value;
                    if self.chats.save(&chat).is_err() {
                        return emit(json!({"note":"Could not update chat storage"}));
                    }
                    self.chats.items.insert(id.into(), chat);
                    self.preview.invalidate();
                    return emit(json!({"effort":self.effort_state(id, s(&c["model"]))}));
                }
                "model" => next["agent"]["effort"]["routes"][route] = value,
                "global" => next["agent"]["effort"]["global"] = value,
                "service" | "worker" => next["agent"]["effort"]["roles"][s(&c["scope"])] = value,
                _ => return emit(json!({"note":"Unknown or invalid command"})),
            }
        }
        if self.commit(next)? {
            self.preview.invalidate();
            emit(json!({"effort":self.effort_state(id, s(&c["model"]))}))?
        }
        Ok(())
    }
}
