use crate::{storage::Paths, *};
use std::{process::Stdio, time::Duration};
use tokio::process::Command;

pub fn installed() -> bool {
    argonaut_platform::which("xvii").is_some()
}
/// The desktop shell has a switch for it. Without that shell the program itself is the switch.
fn enabled(paths: &Paths) -> bool {
    let shell = "quickshell/shell";
    let homes = [
        paths.config.parent().unwrap().parent().unwrap().join(shell),
        paths.home.join(".config").join(shell),
    ];
    if !homes.iter().any(|h| h.is_dir()) {
        return true;
    }
    if !homes.iter().any(|h| h.join("plugins/xvii").is_dir()) {
        return false;
    }
    let state = storage::read(paths.state.parent().unwrap().join("quickshell-shell.json"))
        .unwrap_or_default();
    let p = &state["plugins"]["xvii"];
    p["inside"] != false && p["on"] != false
}
async fn api(args: &[&str]) -> Result<V, String> {
    let mut cmd = Command::new("xvii");
    cmd.args(["api", "ai"])
        .args(args)
        .arg("--yes")
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .env("NO_COLOR", "1");
    let out = tokio::time::timeout(Duration::from_secs(40), cmd.output())
        .await
        .map_err(|_| "the platform does not answer")?
        .map_err(|_| "the xvii program is not installed")?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(if out.stderr.is_empty() {
            &out.stdout
        } else {
            &out.stderr
        })
        .to_lowercase();
        return Err(if [
            "sign in",
            "signed in",
            "signin",
            "log in",
            "login",
            "unauthor",
            "token",
            "401",
        ]
        .iter()
        .any(|v| msg.contains(v))
        {
            "signed out of xvii"
        } else {
            "xvii failed"
        }
        .into());
    }
    serde_json::from_slice(&out.stdout).map_err(|_| "invalid response from xvii".into())
}
fn saved(cfg: &V, gateway: &str, keys: &[V]) -> Option<String> {
    let valid = |key: &str| {
        !key.contains("{env:")
            && keys.iter().any(|k| {
                k["disabled"] == false
                    && !s(&k["prefix"]).is_empty()
                    && key.starts_with(s(&k["prefix"]))
            })
    };
    let prefix = format!("{gateway}/");
    for p in config::provider(cfg, "xvii")
        .into_iter()
        .chain(list(&cfg["providers"]))
    {
        let key = s(&p["key"]);
        if s(&p["url"]).starts_with(&prefix) && valid(key) {
            return Some(key.into());
        }
    }
    let made = &cfg["xvii_made"];
    let key = s(&made["key"]);
    (made["url"] == gateway && valid(key)).then(|| key.into())
}
async fn provision(me: &V, keys: &[V]) -> Result<String, String> {
    let host = crate::link::hostname();
    let name = format!(
        "shell-{}",
        host.trim()
            .chars()
            .map(|c| if c.is_alphanumeric() || "_.-".contains(c) {
                c
            } else {
                '-'
            })
            .collect::<String>()
    );
    let user = me["user"]["name"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("missing account name")?;
    let mine = keys.iter().find(|k| {
        k["name"] == name
            && k["created_by"] == user
            && k["disabled"] == false
            && k["can_edit"] == true
            && k["id"].is_string()
    });
    let new = if let Some(k) = mine {
        api(&["rotate_key", &format!("id={}", s(&k["id"]))]).await?
    } else {
        api(&["create_key", &format!("name={name}"), "personal=true"]).await?
    };
    new["secret"]
        .as_str()
        .or_else(|| new["key"].as_str())
        .filter(|v| v.starts_with("sk-"))
        .map(String::from)
        .ok_or_else(|| "the platform gave no key".into())
}

pub enum Update {
    Off(&'static str),
    Offline(String),
    Ready,
    Key(V),
    Models(V),
    Failed(String),
}
pub async fn refresh(paths: Paths, cfg: &V, client: &reqwest::Client, add: bool) -> Update {
    use Update::*;
    let active = tokio::task::spawn_blocking(move || {
        if !enabled(&paths) {
            Some("the xvii plugin is off")
        } else if !installed() {
            Some("the xvii program is not installed")
        } else {
            None
        }
    })
    .await;
    if let Ok(Some(reason)) = active {
        return Off(reason);
    }
    if active.is_err() {
        return Offline("could not read plugin settings".into());
    }
    let me = match api(&["me"]).await {
        Ok(v) => v,
        Err(e) if e == "signed out of xvii" => return Off("signed out of xvii"),
        Err(e) => return Offline(e),
    };
    let gateway = s(&me["url"]).trim_end_matches('/');
    if !gateway.starts_with("https://")
        && !reqwest::Url::parse(gateway).is_ok_and(|u| {
            u.scheme() == "http"
                && matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
        })
    {
        return Failed("invalid gateway address".into());
    }
    let old = config::provider(cfg, "xvii");
    let url = format!("{gateway}/v1");
    if !add
        && (cfg["xvii"]["dropped"] == true
            || old.is_some_and(|p| {
                p["url"] == url && now().saturating_sub(p["fetched"].as_u64().unwrap_or(0)) <= 86400
            }))
    {
        return Ready;
    }
    let keys = match api(&["list_keys"]).await {
        Ok(k) => k,
        Err(e) => return Failed(e),
    };
    let Some(keys) = keys.as_array().or_else(|| keys["items"].as_array()) else {
        return Failed("invalid key list".into());
    };
    let Some(key) = saved(cfg, gateway, keys) else {
        if !add {
            return Failed("no valid key, add makes a new one".into());
        }
        return match provision(&me, keys).await {
            Ok(key) => Key(json!({"url":gateway,"key":key})),
            Err(e) => Failed(e),
        };
    };
    let mut p = old
        .cloned()
        .unwrap_or_else(|| json!({"id":"xvii","name":"xvii ai","type":"anthropic","models":[]}));
    if p["url"] != url || p["key"] != key {
        config::invalidate_limits(&mut p);
    }
    p["url"] = json!(url);
    p["key"] = json!(key);
    match providers::listed(client, &p, false).await {
        Ok(models) => {
            providers::put_models(&mut p, models);
            Models(p)
        }
        Err(e) => Failed(e.message()),
    }
}

pub fn apply(cfg: &mut V, update: Update, add: bool) -> Option<String> {
    use Update::*;
    if let Offline(e) = update {
        return add.then_some(e);
    }
    if !cfg["xvii"].is_object() {
        cfg["xvii"] = json!({})
    }
    if let Off(reason) = update {
        cfg["xvii"]["off"] = json!(reason);
        return None;
    }
    cfg["xvii"]["off"] = json!("");
    if add {
        cfg["xvii"]["dropped"] = json!(false)
    }
    remove(&mut cfg["xvii"], "why");
    match update {
        Failed(e) => {
            cfg["xvii"]["why"] = json!(e);
            return add.then(|| format!("xvii ai: {e}"));
        }
        Key(made) => cfg["xvii_made"] = made,
        Models(p) => {
            let models = list(&p["models"]);
            if s(&cfg["model"]).is_empty() && !models.is_empty() {
                let id = ["claude-opus-5-6", "claude-sonnet-5-6", "gpt-6.1-sol"]
                    .into_iter()
                    .find(|id| models.iter().any(|m| m["id"] == *id))
                    .unwrap_or(s(&models[0]["id"]));
                cfg["model"] = json!(format!("xvii/{id}"))
            }
            let rows = cfg["providers"].as_array_mut().unwrap();
            if let Some(old) = rows.iter_mut().find(|v| v["id"] == "xvii") {
                *old = p
            } else {
                rows.push(p)
            }
        }
        _ => {}
    }
    None
}
