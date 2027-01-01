//! Named ways to work. A profile can only narrow what a chat may do.
use crate::*;

pub fn templates() -> Vec<V> {
    vec![
        json!({"id":"custom","name":"Custom","mode":"ask","template":true}),
        json!({"id":"quick","name":"Quick","mode":"ask","effort":"low","limits":{"steps":12},"template":true}),
        json!({"id":"coding","name":"Coding","mode":"agent","effort":"high","skills":["rust"],"template":true}),
        json!({"id":"research","name":"Research","mode":"ask","effort":"auto","template":true}),
        json!({"id":"review","name":"Review","mode":"ask","effort":"high","tools":["read_file","list_directory","search_files","grep","git_status","git_diff","history_search","context_drop","todo","ask_user","load_skill"],"template":true}),
    ]
}
pub fn all(cfg: &V) -> Vec<V> {
    let own = list(&cfg["agent"]["profiles"]);
    let mut out: Vec<V> = templates()
        .into_iter()
        .map(|t| {
            // An edited template keeps its id, so it can be reset.
            own.iter()
                .find(|p| p["id"] == t["id"])
                .map(|p| {
                    let mut p = p.clone();
                    p["edited"] = json!(true);
                    p
                })
                .unwrap_or(t)
        })
        .collect();
    out.extend(
        own.iter()
            .filter(|p| !out.iter().any(|o| o["id"] == p["id"]))
            .cloned()
            .collect::<Vec<_>>(),
    );
    out
}
pub fn checked(p: &V) -> Result<V, String> {
    let raw = p.to_string();
    if export::redact(&raw) != raw || raw.contains("{env:") {
        return Err("Do not store credentials in a profile".into());
    }
    let name = s(&p["name"]).trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err("A profile needs a name of up to 40 characters".into());
    }
    let mode = s(&p["mode"]);
    // Working alone is a decision for one chat, never a preset.
    if !matches!(mode, "chat" | "ask" | "plan" | "agent") {
        return Err("A profile cannot use this mode".into());
    }
    let id = s(&p["id"]);
    let mut out =
        json!({"id":if id.is_empty(){token()}else{id.to_owned()},"name":name,"mode":mode});
    for k in ["model", "effort"] {
        if let Some(v) = p[k].as_str().filter(|v| !v.is_empty() && v.len() <= 300) {
            out[k] = json!(v)
        }
    }
    if let Some(compact) = p["compact"].as_str() {
        if !matches!(compact, "auto" | "local" | "manual") {
            return Err("Long chats are shortened auto, local or manual".into());
        }
        out["compact"] = json!(compact);
    }
    for k in ["steps", "minutes", "tokens"] {
        if let Some(n) = p["limits"][k].as_u64().filter(|n| *n > 0) {
            out["limits"][k] = json!(n)
        }
    }
    if let Some(tools) = p["tools"].as_array() {
        if tools.iter().any(|t| policy::effect(s(t)).is_none()) {
            return Err("There is no such tool".into());
        }
        out["tools"] = json!(tools)
    }
    if let Some(skills) = p["skills"].as_array() {
        out["skills"] = json!(
            skills
                .iter()
                .filter(|v| v.is_string())
                .take(12)
                .collect::<Vec<_>>()
        )
    }
    Ok(out)
}
/// What changes in the chat, and what cannot be had right now.
pub fn apply(cfg: &V, chat: &mut V, p: &V) -> V {
    let mut rows = vec![];
    let mut missing = vec![];
    let mut set = |name: &str, old: V, new: V| {
        if old != new {
            rows.push(json!({"what":name,"from":old,"to":new}))
        }
    };
    if let Some(model) = p["model"].as_str() {
        if config::resolve(cfg, model).is_ok() {
            set("model", chat["model"].clone(), json!(model));
            chat["model"] = json!(model)
        } else {
            missing.push(format!("the model {model}"))
        }
    }
    let mode = json!(policy::Mode::of(&p["mode"]).name());
    set(
        "mode",
        chat.get("mode").cloned().unwrap_or(json!("agent")),
        mode.clone(),
    );
    chat["mode"] = mode;
    if let Some(effort) = p["effort"].as_str()
        && let Ok(r) = generation::Request::resolve(cfg, s(&chat["model"]), true)
    {
        // A level that is only a guess is for the user to try, not for a profile.
        let record = r.reasoning();
        let known = matches!(effort, "auto" | "default")
            || record["status"] == "supported"
                && list(&record["values"]).iter().any(|v| v == effort);
        if known {
            let route = r.route();
            set("effort", chat["effort"][&route].clone(), json!(effort));
            chat["effort"][&route] = json!(effort)
        } else {
            missing.push(format!("effort {effort}: the server does not offer it"))
        }
    }
    for (key, from) in [
        ("profileLimits", "limits"),
        ("compact", "compact"),
        ("skills", "skills"),
        ("tools", "tools"),
    ] {
        set(from, chat[key].clone(), p[from].clone());
        if p[from].is_null() {
            remove(chat, key);
        } else {
            chat[key] = p[from].clone()
        }
    }
    chat["profile"] = p["id"].clone();
    json!({"rows":rows,"missing":missing})
}
