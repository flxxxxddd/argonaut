use super::{storage::*, *};
use regex::Regex;
use std::{env, fs, io, sync::LazyLock};
static ENV: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{env:(\w+)\}").unwrap());
fn missing(text: &str) -> Option<&str> {
    ENV.captures_iter(text)
        .map(|c| c.get(1).unwrap().as_str())
        .find(|n| env::var(n).unwrap_or_default().is_empty())
}
pub fn fill(text: &str) -> Result<String, String> {
    if let Some(n) = missing(text) {
        return Err(format!(
            "{n} is not set for this session: put the address and the key in settings, ai"
        ));
    }
    Ok(ENV
        .replace_all(text, |c: &regex::Captures| {
            env::var(&c[1]).unwrap_or_default()
        })
        .trim()
        .into())
}
pub fn tidy(raw: &str) -> String {
    let url = raw.trim().trim_end_matches('/');
    let url = ["/chat/completions", "/completions", "/messages", "/models"]
        .into_iter()
        .find_map(|tail| url.strip_suffix(tail))
        .unwrap_or(url)
        .trim_end_matches('/');
    if url.is_empty() || url.contains("://") || url.starts_with("{env:") {
        url.into()
    } else if ["localhost", "127.", "10.", "192.168.", "["]
        .iter()
        .any(|a| url.starts_with(a))
    {
        format!("http://{url}")
    } else {
        format!("https://{url}")
    }
}
fn or<'a>(x: &'a V, y: &'a str) -> &'a str {
    x.as_str().filter(|v| !v.is_empty()).unwrap_or(y)
}
pub fn provider<'a>(cfg: &'a V, id: &str) -> Option<&'a V> {
    list(&cfg["providers"]).iter().find(|p| p["id"] == id)
}
fn first(cfg: &V) -> String {
    list(&cfg["providers"])
        .iter()
        .find_map(|p| {
            list(&p["models"])
                .first()
                .map(|m| format!("{}/{}", s(&p["id"]), s(&m["id"])))
        })
        .unwrap_or_default()
}
fn has(p: &V, id: &str) -> bool {
    list(&p["models"]).iter().any(|m| m["id"] == id)
}
fn discover(paths: &Paths) -> V {
    let known = read(paths.home.join(".config/opencode/opencode.json")).unwrap_or_default();
    let shell =
        read(paths.state.parent().unwrap().join("quickshell-shell.json")).unwrap_or_default();
    let wanted = or(&shell["aiModel"], "gpt-6.1-sol");
    let mut found: Vec<V> = vec![];
    let source = ["providers", "provider"]
        .iter()
        .find_map(|k| known[k].as_object().filter(|m| !m.is_empty()));
    for (name, p) in source.into_iter().flatten() {
        let settings = if p["settings"].as_object().is_some_and(|m| !m.is_empty()) {
            &p["settings"]
        } else {
            &p["options"]
        };
        let url = tidy(s(&settings["baseURL"]));
        if url.is_empty() {
            continue;
        }
        let kind = if or(&p["package"], s(&p["npm"])).contains("openai") {
            "openai"
        } else {
            "anthropic"
        };
        let fallback = p["env"][0]
            .as_str()
            .map(|v| format!("{{env:{v}}}"))
            .unwrap_or_default();
        let key = or(&settings["apiKey"], &fallback);
        let label = or(&p["name"], name);
        let i = found
            .iter()
            .position(|v| v["url"] == url && v["type"] == kind && v["key"] == key)
            .unwrap_or_else(|| {
                found.push(
                    json!({"id":token(),"name":label,"url":url,"type":kind,"key":key,"models":[]}),
                );
                found.len() - 1
            });
        for (id, m) in p["models"].as_object().into_iter().flatten() {
            if id == wanted {
                found[i]["name"] = json!(label)
            }
            if !has(&found[i], id) {
                found[i]["models"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":id,"name":or(&m["name"],id)}))
            }
        }
    }
    found.sort_by_key(|p| !has(p, wanted));
    let mut cfg = json!({"providers":found,"aliases":[],"stars":[],"model":""});
    let route = |likes: &[&str]| {
        found
            .first()
            .and_then(|p| {
                likes
                    .iter()
                    .find(|id| has(p, id))
                    .map(|id| format!("{}/{id}", s(&p["id"])))
            })
            .unwrap_or_default()
    };
    cfg["model"] = json!(route(&[wanted, s(&cfg["providers"][0]["models"][0]["id"])]));
    for (name, likes) in [
        (
            "smart",
            &["claude-opus-5-6", "claude-opus-5-5", "gpt-6.2-sol"][..],
        ),
        (
            "efficient",
            &["claude-sonnet-5-6", "claude-sonnet-5-5", "gpt-6.1-sol"],
        ),
        ("fast", &["claude-haiku-5-5", "gpt-6-luna"]),
    ] {
        cfg["aliases"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":name,"name":name,"model":route(likes)}))
    }
    cfg
}
pub fn load(paths: &Paths) -> io::Result<V> {
    let mut cfg = match read(&paths.config) {
        Ok(v) if v["providers"].is_array() => v,
        Err(e)
            if !matches!(
                e.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            return Err(e);
        }
        _ => {
            if paths.config.try_exists()? {
                fs::rename(
                    &paths.config,
                    paths.config.with_file_name(format!(
                        "config.broken-{}-{}.json",
                        now(),
                        token()
                    )),
                )?
            }
            let cfg = discover(paths);
            store(&paths.config, &cfg)?;
            cfg
        }
    };
    renamed::config(&mut cfg);
    for k in ["aliases", "stars"] {
        if cfg.get(k).is_none() {
            cfg[k] = json!([])
        }
        if !cfg[k].is_array() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    if cfg.get("model").is_none() {
        cfg["model"] = json!("")
    }
    Ok(cfg)
}
pub fn shown(cfg: &V) -> V {
    let mut out = pick(cfg, &["model", "image", "look", "stars"]);
    out["aliases"] = V::Array(
        list(&cfg["aliases"])
            .iter()
            .map(|a| pick(a, &["id", "name", "model"]))
            .collect(),
    );
    if cfg.get("xvii").is_some() {
        out["xvii"] = pick(&cfg["xvii"], &["off", "why", "dropped"])
    }
    if cfg["agent"].is_object() {
        out["agent"] = pick(
            &cfg["agent"],
            &[
                "limits", "effort", "compact", "profiles", "profile", "hooks", "memory", "notify",
                "workers", "web", "fence", "spending", "race", "skip", "follow", "screens",
            ],
        )
    }
    out["providers"] = V::Array(
        list(&cfg["providers"])
            .iter()
            .map(|p| {
                let key = s(&p["key"]);
                let mut t = pick(p, &["id", "name", "type", "url", "fetched"]);
                t["models"] = V::Array(
                    list(&p["models"])
                        .iter()
                        .map(|m| pick(m, &["id", "name", "own", "most"]))
                        .collect(),
                );
                t["keyed"] = json!(!key.is_empty());
                t["session"] = json!(key.contains("{env:"));
                t["missing"] = json!(
                    missing(s(&p["url"]))
                        .or_else(|| missing(key))
                        .unwrap_or_default()
                );
                t["off"] = json!(if p["id"] == "xvii" {
                    s(&cfg["xvii"]["off"])
                } else {
                    ""
                });
                t
            })
            .collect(),
    );
    out
}
pub fn resolve<'a>(cfg: &'a V, reference: &str) -> Result<(&'a V, String), String> {
    let r = if let Some(id) = reference.strip_prefix("alias:") {
        list(&cfg["aliases"])
            .iter()
            .find(|a| a["id"] == id)
            .map(|a| s(&a["model"]))
            .filter(|m| !m.is_empty())
            .ok_or("this alias has no model yet: settings, ai")?
    } else {
        reference
    };
    let (id, m) = r.split_once('/').unwrap_or((r, ""));
    let off = s(&cfg["xvii"]["off"]);
    if id == "xvii" && !off.is_empty() {
        return Err(format!(
            "{off}: xvii login, or pick a model of another server"
        ));
    }
    let p = provider(cfg, id).filter(|_| !m.is_empty()).ok_or(
        if list(&cfg["providers"]).is_empty() {
            "no server yet: add one in settings, ai"
        } else {
            "no server for this model: pick another one, or add it in settings, ai"
        },
    )?;
    Ok((p, m.into()))
}

fn upsert<'a>(rows: &'a mut V, id: &str, mut new: V) -> &'a mut V {
    let rows = rows.as_array_mut().expect("validated config collection");
    let i = rows.iter().position(|v| v["id"] == id).unwrap_or_else(|| {
        new["id"] = json!(token());
        rows.push(new);
        rows.len() - 1
    });
    &mut rows[i]
}
fn retain(x: &mut V, f: impl FnMut(&V) -> bool) {
    if let Some(items) = x.as_array_mut() {
        items.retain(f)
    }
}
/// Apply to a private copy. Publish only after the atomic write succeeds.
pub fn change(cfg: &mut V, c: &V) -> io::Result<Option<String>> {
    let id = s(&c["id"]);
    let op = s(&c["do"]);
    let model = s(&c["model"]);
    let mut saved = None;
    match op {
        "model" | "image" | "look" => cfg[op] = json!(model),
        "provider" => {
            let p = upsert(&mut cfg["providers"], id, json!({"key":"","models":[]}));
            let url = tidy(s(&c["url"]));
            let name = s(&c["name"]).trim();
            p["name"] = json!(if name.is_empty() {
                reqwest::Url::parse(&url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_owned))
                    .unwrap_or_else(|| "server".into())
            } else {
                name.into()
            });
            let kind = if c["type"] == "openai" {
                "openai"
            } else {
                "anthropic"
            };
            if p["url"] != url
                || p["type"] != kind
                || (!s(&c["key"]).is_empty() && p["key"] != s(&c["key"]).trim())
            {
                invalidate_limits(p);
            }
            p["url"] = json!(url);
            p["type"] = json!(kind);
            if !s(&c["key"]).is_empty() {
                p["key"] = json!(s(&c["key"]).trim())
            }
            saved = Some(s(&p["id"]).into())
        }
        "provider-drop" => {
            retain(&mut cfg["providers"], |p| p["id"] != id);
            if id == "xvii" {
                cfg["xvii"]["dropped"] = json!(true)
            }
            let gone = format!("{id}/");
            for k in ["image", "look"] {
                if cfg.get(k).is_none() || s(&cfg[k]).starts_with(&gone) {
                    cfg[k] = json!("")
                }
            }
            retain(&mut cfg["stars"], |v| !s(v).starts_with(&gone));
            for a in cfg["aliases"].as_array_mut().unwrap() {
                if s(&a["model"]).starts_with(&gone) {
                    a["model"] = json!("")
                }
            }
            if s(&cfg["model"]).starts_with(&gone) {
                cfg["model"] = json!(first(cfg))
            }
        }
        "model-add" | "model-drop" => {
            let models = cfg["providers"]
                .as_array_mut()
                .and_then(|items| items.iter_mut().find(|p| p["id"] == id))
                .and_then(|p| p["models"].as_array_mut())
                .ok_or(io::ErrorKind::InvalidInput)?;
            let m = if op == "model-add" {
                model.trim()
            } else {
                model
            };
            if m.is_empty() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            models.retain(|v| v["id"] != m);
            let route = format!("{id}/{m}");
            if op == "model-add" {
                models.insert(0, json!({"id":m,"name":m,"own":true}));
                if s(&cfg["model"]).is_empty() {
                    cfg["model"] = json!(route)
                }
            } else {
                retain(&mut cfg["stars"], |v| v != &route)
            }
        }
        "star" => {
            retain(&mut cfg["stars"], |v| v != model);
            if c["on"] == true {
                cfg["stars"].as_array_mut().unwrap().push(json!(model))
            }
        }
        "alias" => {
            let a = upsert(&mut cfg["aliases"], id, json!({"name":"","model":""}));
            for k in ["name", "model"] {
                if let Some(v) = c[k].as_str() {
                    a[k] = json!(v.trim())
                }
            }
        }
        "alias-drop" => {
            retain(&mut cfg["aliases"], |a| a["id"] != id);
            if cfg["model"] == format!("alias:{id}") {
                cfg["model"] = json!(first(cfg))
            }
        }
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    Ok(saved)
}

pub(crate) fn invalidate_limits(p: &mut V) {
    if let Some(models) = p["models"].as_array_mut() {
        for model in models {
            remove(model, "limits");
            remove(model, "reasoning");
            remove(model, "pricing");
            remove(model, "ownInput");
            // Legacy QML still expects the original display field.
            if model.get("most").is_some() {
                model["staleMost"] = json!(true);
            }
        }
    }
}
