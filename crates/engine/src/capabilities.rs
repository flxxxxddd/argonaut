//! What a server says about one exact model. Names and brands prove nothing.
use crate::{context::Api, *};

// Only a flat, explicitly denominated token tariff. Reject extra dimensions
// (tiers, request fees, TTLs, etc.) rather than silently dropping a charge.
pub(crate) fn pricing(p: &V) -> Option<V> {
    let currency = p["currency"].as_str()?;
    if currency.len() != 3
        || !currency.bytes().all(|c| c.is_ascii_uppercase())
        || p["unit"] != "per_million_tokens"
        || p.get("input").is_none()
        || p.get("output").is_none()
    {
        return None;
    }
    let mut rates = pick(p, &["currency", "unit"]);
    for (key, value) in p.as_object()? {
        match key.as_str() {
            "currency" | "unit" => continue,
            "input" | "output" | "cache_read" | "cache_write" => {
                rates[key] = json!(accounting::rate(value)?)
            }
            _ => return None,
        }
    }
    Some(rates)
}

// Private to config. Recheck even after a manual edit or a change to an
// environment-backed endpoint/key. Never copy the fingerprint into receipts.
pub(crate) fn catalog_route(provider: &V, id: &str) -> Option<String> {
    let url = config::fill(provider["url"].as_str()?).ok()?;
    let key = config::fill(s(&provider["key"])).ok()?;
    if id.is_empty()
        || s(&provider["id"]).is_empty()
        || url.is_empty()
        || !matches!(s(&provider["type"]), "openai" | "anthropic")
    {
        return None;
    }
    Some(compact::hash(&json!([
        provider["id"],
        provider["type"],
        url,
        key,
        id
    ])))
}

pub(crate) fn price_record(provider: &V, model: &V) -> Option<V> {
    let saved = &model["pricing"];
    let route = saved["route"].as_str()?;
    let fetched = provider["fetched"].as_u64()?;
    if now().checked_sub(fetched)? > 86400
        || route != catalog_route(provider, model["id"].as_str()?)?
    {
        return None;
    }
    let mut p = pricing(&saved["rates"])?;
    p["source"] = json!("server_catalog");
    p["fetched"] = json!(fetched);
    Some(p)
}

const LEVEL: usize = 32;
fn level(v: &V) -> Option<&str> {
    v.as_str().filter(|t| {
        (1..=LEVEL).contains(&t.len())
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    })
}
/// Keep only known fields of one catalog row. None: the catalog is silent.
pub fn reasoning(m: &V) -> Option<V> {
    // The optional contract, see docs/capabilities.md.
    let own = &m["reasoning"];
    if own.is_object() {
        let control = s(&own["control"]);
        let mut out = json!({"control":control,"source":"server_catalog"});
        match control {
            "enum" => {
                let rows = own["values"].as_array()?;
                let values: Vec<_> = rows.iter().filter_map(level).collect();
                // One bad entry makes the whole list doubtful.
                if values.is_empty()
                    || values.len() != rows.len()
                    || values.len() > 16
                    || values
                        .iter()
                        .enumerate()
                        .any(|(i, x)| values[..i].contains(x))
                {
                    return None;
                }
                out["default"] = level(&own["default"])
                    .filter(|d| values.contains(d))
                    .map(|d| json!(d))
                    .unwrap_or_default();
                out["values"] = json!(values)
            }
            "token_budget" => {
                let (min, max) = (own["min"].as_u64()?, own["max"].as_u64()?);
                if min == 0 || min > max {
                    return None;
                }
                out["min"] = json!(min);
                out["max"] = json!(max)
            }
            "adaptive_only" | "none" => {}
            _ => return None,
        }
        out["status"] = json!(if control == "none" {
            "unsupported"
        } else {
            "supported"
        });
        return Some(out);
    }
    // The documented shape of the Anthropic Models API.
    let effort = m["capabilities"]["effort"].as_object()?;
    let mut values: Vec<_> = effort
        .iter()
        .filter(|(_, v)| v["supported"] == true)
        .filter_map(|(k, _)| level(&json!(k)).map(str::to_owned))
        .collect();
    let order = ["none", "minimal", "low", "medium", "high", "xhigh", "max"];
    // Unfamiliar levels stay in the list, after the known ones, without a rank.
    values.sort_by_key(|v| order.iter().position(|o| o == v).unwrap_or(order.len()));
    if effort.get("supported") != Some(&json!(true)) || values.is_empty() {
        return Some(json!({"control":"none","status":"unsupported","source":"server_catalog"}));
    }
    Some(
        json!({"control":"enum","status":"supported","values":values,"default":null,"source":"server_catalog"}),
    )
}
/// The record as shown and used, with its age.
pub fn record(provider: &V, model: &V) -> V {
    let at = provider["fetched"].as_u64();
    let record = &model["reasoning"];
    let bound = record["binding"]
        .as_str()
        .is_some_and(|saved| catalog_route(provider, s(&model["id"])).as_deref() == Some(saved));
    let stale = at
        .and_then(|t| now().checked_sub(t))
        .is_none_or(|age| age > 86400);
    let mut out = if bound && !stale {
        pick(
            record,
            &[
                "control", "status", "source", "values", "default", "min", "max", "revision",
            ],
        )
    } else {
        json!({"control":"none","status":"unknown","source":"none","stale":record.is_object()})
    };
    out["fetched"] = json!(at);
    out["expires"] = json!(at.and_then(|t| t.checked_add(86400)));
    out
}
fn allowed(record: &V, value: &str) -> bool {
    match s(&record["control"]) {
        "enum" => list(&record["values"]).iter().any(|v| v == value),
        "token_budget" => value.parse::<u64>().is_ok_and(|n| {
            (record["min"].as_u64().unwrap_or(u64::MAX)..=record["max"].as_u64().unwrap_or(0))
                .contains(&n)
        }),
        _ => false,
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Main,
    Service,
    Worker,
}
impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Service => "service",
            Self::Worker => "worker",
        }
    }
    // Only levels a server has named itself. No classifier, no hidden upgrade.
    fn auto(self) -> &'static [&'static str] {
        match self {
            Self::Main => &["high", "medium"],
            Self::Service => &["low", "minimal"],
            Self::Worker => &["medium", "low"],
        }
    }
}
/// Resolve once per answer. `sent` is the only thing that reaches the wire.
pub fn resolve(cfg: &V, chat: &V, once: &V, route: &str, role: Role, record: &V) -> V {
    let prefs = &cfg["agent"]["effort"];
    // A preference of one role never leaks into another.
    let main = role == Role::Main;
    let choices = [
        ("message", if main { once } else { &V::Null }),
        (
            "chat",
            if main {
                &chat["effort"][route]
            } else {
                &V::Null
            },
        ),
        ("role", &prefs["roles"][role.name()]),
        (
            "model",
            if main {
                &prefs["routes"][route]
            } else {
                &V::Null
            },
        ),
        ("global", if main { &prefs["global"] } else { &V::Null }),
    ];
    let (from, policy) = choices
        .iter()
        .find_map(|(k, v)| v.as_str().filter(|v| !v.is_empty()).map(|v| (*k, v)))
        .unwrap_or(("server", "default"));
    let mut out = json!({"policy":policy,"from":from,"sent":null,"source":record["source"]});
    match policy {
        "default" => {}
        "auto" => match role.auto().iter().find(|v| allowed(record, v)) {
            Some(v) if record["control"] == "enum" => out["sent"] = json!(v),
            _ => out["reason"] = json!("the server names no level that fits"),
        },
        value if allowed(record, value) => out["sent"] = json!(value),
        _ => {
            out["reason"] = json!(if record["status"] == "unknown" {
                "the server does not say what it supports"
            } else {
                "this model does not support it"
            })
        }
    }
    out
}
pub fn write(api: Api, record: &V, sent: &str, body: &mut V) {
    if record["control"] == "token_budget" {
        if let (Api::Anthropic, Ok(n)) = (api, sent.parse::<u64>())
            && body["max_tokens"].as_u64().is_some_and(|max| n < max)
        {
            body["thinking"] = json!({"type":"enabled","budget_tokens":n})
        }
        return;
    }
    match api {
        Api::Anthropic => body["output_config"]["effort"] = json!(sent),
        Api::OpenAI => body["reasoning_effort"] = json!(sent),
    }
}
