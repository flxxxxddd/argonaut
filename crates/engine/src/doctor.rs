//! Health checks. Local ones always; the network only on request, and never inference.
use crate::{storage::Paths, *};
use argonaut_platform::fence::PROGRAM as FENCE;
use std::os::unix::fs::PermissionsExt;

fn row(name: &str, state: &str, text: impl Into<String>) -> V {
    json!({"name":name,"state":state,"text":text.into()})
}
fn found(tool: &str) -> bool {
    argonaut_platform::which(tool).is_some()
}
pub fn local(paths: &Paths, cfg: &V) -> Vec<V> {
    let mut out = vec![];
    for (name, path) in [("settings", &paths.config), ("chats", &paths.state)] {
        out.push(match std::fs::metadata(path) {
            Err(_) => row(name, "missing", "cannot be read"),
            Ok(m) if m.permissions().mode() & 0o077 != 0 => {
                row(name, "warning", "other users of this computer can read it")
            }
            Ok(m) if m.permissions().readonly() => row(name, "failed", "cannot be written"),
            Ok(_) => row(name, "ok", "private and readable"),
        })
    }
    for &(tool, why, needed) in argonaut_platform::tools::wanted() {
        out.push(if found(tool) {
            row(tool, "ok", why)
        } else {
            row(tool, if needed { "failed" } else { "missing" }, why)
        })
    }
    out.push(match fence::missing() {
        None => row(FENCE, "ok", "the fence around commands"),
        Some(why) => row(
            FENCE,
            "warning",
            format!("no fence, so each command of a project is asked for: {why}"),
        ),
    });
    if list(&cfg["providers"]).is_empty() {
        out.push(row("servers", "missing", "none is set up"))
    }
    for p in list(&config::shown(cfg)["providers"]) {
        let (state, text) = if !s(&p["missing"]).is_empty() {
            (
                "missing",
                format!("{} is not set for this session", s(&p["missing"])),
            )
        } else if !s(&p["off"]).is_empty() {
            ("missing", s(&p["off"]).into())
        } else if p["keyed"] != true {
            ("warning", "no key: fine for a local server only".into())
        } else {
            (
                "not_tested",
                "a key is set; its validity is not tested".into(),
            )
        };
        let mut r = row(s(&p["name"]), state, text);
        r["provider"] = p["id"].clone();
        r["protocol"] = p["type"].clone();
        let models = list(&p["models"]);
        r["models"] = json!(models.len());
        out.push(r)
    }
    out
}
/// Lists models and nothing else: no probe message, nothing billed.
pub async fn network(http: &reqwest::Client, p: &V) -> V {
    let mut result = providers::listed(http, p, false).await;
    if p["type"] == "anthropic" && result.is_err() {
        result = providers::listed(http, p, true).await
    }
    let (state, text) = match result {
        Ok(models) => {
            let known = models
                .iter()
                .filter(|m| m.get("reasoning").is_some())
                .count();
            let limits = models.iter().filter(|m| m.get("limits").is_some()).count();
            (
                "ok",
                format!(
                    "answers and lists {} models; {limits} with limits, {known} with effort data. No message was sent",
                    models.len()
                ),
            )
        }
        Err(e) => (
            match e.status {
                0 => "unreachable",
                401 | 403 => "unauthorized",
                429 => "rate_limited",
                404 | 405 => "unsupported",
                _ => "failed",
            },
            // The text of a server can quote a key or an address: keep our words only.
            e.message()
                .split(": ")
                .next()
                .unwrap_or_default()
                .to_owned(),
        ),
    };
    let mut r = row(s(&p["name"]), state, text);
    r["provider"] = p["id"].clone();
    r["network"] = json!(true);
    r
}
