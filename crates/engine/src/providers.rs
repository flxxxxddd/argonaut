use crate::{config::fill, *};
use reqwest::{Client, Response, Url};
use std::{collections::HashMap, time::Duration};

pub fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("argonaut")
        .redirect(reqwest::redirect::Policy::none())
        .read_timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| "could not initialize TLS".into())
}
#[derive(Debug)]
pub struct Failure {
    pub status: u16,
    pub text: String,
    pub wait: u64,
}
impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self {
            status: 0,
            text,
            wait: 0,
        }
    }
}
impl Failure {
    fn missing() -> Self {
        Self {
            status: 404,
            text: String::new(),
            wait: 0,
        }
    }
    pub fn message(&self) -> String {
        let code = self.status;
        let reason = match code {
            0 => return self.text.clone(),
            400 => "the server did not understand",
            401 => "the key was not accepted",
            402 => "no money left on the account",
            403 => "the key may not do this",
            404 => "not found on the server",
            413 => "too large for the server",
            429 => "too many requests, wait a little",
            529 => "the server is overloaded",
            500.. => "the server is in trouble",
            _ => "the server refused",
        };
        let data = serde_json::from_str::<V>(&self.text).unwrap_or_default();
        let e = data.get("error").unwrap_or(&data);
        let raw = ["message", "detail", "type"]
            .iter()
            .find_map(|k| e[k].as_str())
            .or(e.as_str())
            .unwrap_or(&self.text);
        let mut out = format!("{reason} ({code})");
        if !raw.is_empty() && !raw.chars().take(200).any(|c| c == '<') {
            out.push_str(": ");
            out.extend(
                raw.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(400),
            )
        }
        out
    }
}
pub async fn bytes(mut r: Response, limit: usize) -> Result<Vec<u8>, Failure> {
    let mut buf = Vec::new();
    while let Some(chunk) = r
        .chunk()
        .await
        .map_err(|_| String::from("the connection broke"))?
    {
        if chunk.len() > limit - buf.len() {
            return Err(String::from("the response is too large").into());
        }
        buf.extend_from_slice(&chunk)
    }
    Ok(buf)
}
pub async fn request(
    client: &Client,
    p: &V,
    path: &str,
    body: Option<&V>,
    versioned: bool,
    timeout: u64,
) -> Result<Response, Failure> {
    let url = fill(s(&p["url"]))?;
    let key = fill(s(&p["key"]))?;
    let addr = Url::parse(&format!("{url}{path}"))
        .ok()
        .filter(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
        .ok_or_else(|| String::from("the address has to begin with https://"))?;
    if !key.bytes().all(|b| (32..127).contains(&b)) {
        return Err(String::from("the key has letters that no key has").into());
    }
    let host = addr.host_str().unwrap_or_default().to_owned();
    let mut r = match body {
        Some(b) => client.post(addr).json(b),
        None => client.get(addr),
    }
    .header("content-type", "application/json")
    .header("accept", "application/json, text/event-stream");
    if p["type"] == "anthropic" {
        if versioned {
            r = r.header("anthropic-version", "2023-06-01")
        }
        let own = host == "anthropic.com" || host.ends_with(".anthropic.com");
        let oauth = key.starts_with("sk-ant-oat");
        if !key.is_empty() && !(own && oauth) {
            r = r.header("x-api-key", &key)
        }
        if !key.is_empty() && (!own || oauth) {
            r = r.bearer_auth(&key)
        }
    } else if !key.is_empty() {
        r = r.bearer_auth(&key)
    }
    let resp = tokio::time::timeout(Duration::from_secs(timeout), r.send())
        .await
        .map_err(|_| format!("{host} did not answer in time"))?
        .map_err(|e| {
            if e.is_timeout() {
                format!("{host} did not answer in time")
            } else if e.is_connect() {
                format!("nobody answers at {host}")
            } else {
                format!("the connection to {host} broke")
            }
        })?;
    if resp.status().is_success() {
        return Ok(resp);
    }
    if resp.status().is_redirection() {
        return Err(String::from(
            "the server redirects requests: put the final address in settings",
        )
        .into());
    }
    let status = resp.status().as_u16();
    let wait = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok()?.parse().ok())
        .unwrap_or_default();
    let raw = bytes(resp, 20000).await.unwrap_or_default();
    let mut text = String::from_utf8_lossy(&raw).into_owned();
    if !key.is_empty() {
        text = text.replace(&key, "***")
    }
    Err(Failure { status, text, wait })
}

pub fn catalog(data: &V) -> Result<Vec<V>, Failure> {
    let rows = data
        .as_array()
        .or_else(|| data["data"].as_array().filter(|a| !a.is_empty()))
        .or_else(|| data["models"].as_array())
        .or_else(|| data["data"].as_array())
        .ok_or_else(Failure::missing)?;
    let mut index = HashMap::new();
    let mut out = Vec::new();
    for m in rows {
        let Some(id) = m
            .as_str()
            .or_else(|| m["id"].as_str())
            .or_else(|| m["name"].as_str())
            .filter(|v| !v.is_empty())
        else {
            continue;
        };
        let name = m["display_name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .unwrap_or(id);
        let mut entry = json!({"id":id,"name":name});
        for (key, field) in [
            ("context_length", "window"),
            ("max_input_tokens", "input"),
            ("max_output_tokens", "output"),
        ] {
            if let Some(n) = m[key].as_u64().filter(|n| *n > 0) {
                entry["limits"][field] = json!(n)
            }
        }
        // Names are a display fallback, not a price key. A duplicate id is
        // ambiguous even if the last row happens to carry a valid tariff.
        if m["id"] == id
            && !index.contains_key(id)
            && let Some(rates) = capabilities::pricing(&m["pricing"])
        {
            entry["pricing"]["rates"] = rates
        }
        if m["id"] == id
            && !index.contains_key(id)
            && let Some(reasoning) = capabilities::reasoning(m)
        {
            entry["reasoning"] = reasoning
        }
        // OpenRouter and Anthropic say what a model takes
        let takes = &m["architecture"]["input_modalities"];
        let sees = m["capabilities"]["image_input"]["supported"].as_bool();
        if let Some(sees) = sees.or(takes
            .is_array()
            .then(|| list(takes).iter().any(|t| t == "image")))
        {
            entry["sees"] = json!(sees)
        }
        if let Some(max) = m["max_tokens"].as_u64() {
            entry["most"] = json!(max)
        }
        let i = *index.entry(id).or_insert_with(|| {
            out.push(V::Null);
            out.len() - 1
        });
        out[i] = entry
    }
    out.sort_by_cached_key(|m| {
        (
            s(&m["id"])
                .split_once('/')
                .is_some_and(|(_, v)| index.contains_key(v)),
            s(&m["name"]).to_lowercase(),
        )
    });
    Ok(out)
}
pub async fn listed(client: &Client, p: &V, versioned: bool) -> Result<Vec<V>, Failure> {
    let path = if versioned && p["type"] == "anthropic" {
        "/models?limit=1000"
    } else {
        "/models"
    };
    let r = request(client, p, path, None, versioned, 30).await?;
    let buf = bytes(r, 16 * 1024 * 1024).await?;
    catalog(&serde_json::from_slice(&buf).map_err(|_| Failure::missing())?)
}
pub fn put_models(p: &mut V, mut models: Vec<V>) {
    let mut old: HashMap<_, _> = list(&p["models"])
        .iter()
        .map(|m| (s(&m["id"]), m))
        .collect();
    for m in &mut models {
        if let Some(record) = m.get("reasoning") {
            let revision = compact::hash(record);
            let route = capabilities::catalog_route(p, s(&m["id"]));
            m["reasoning"]["revision"] = json!(revision);
            m["reasoning"]["binding"] = json!(route);
        }
        if m.get("pricing").is_some() {
            m["pricing"]["route"] = json!(capabilities::catalog_route(p, s(&m["id"])));
        }
        if let Some(prev) = old.remove(s(&m["id"])) {
            if m["id"] == m["name"] && prev["name"].is_string() {
                m["name"] = prev["name"].clone()
            }
            for (key, value) in prev.as_object().into_iter().flatten() {
                if !matches!(
                    key.as_str(),
                    "id" | "name"
                        | "most"
                        | "own"
                        | "limits"
                        | "reasoning"
                        | "pricing"
                        | "staleMost"
                ) && m.get(key).is_none()
                {
                    m[key] = value.clone()
                }
            }
        }
    }
    let mut own: Vec<_> = list(&p["models"])
        .iter()
        .filter(|m| m["own"] == true && old.contains_key(s(&m["id"])))
        .cloned()
        .collect();
    for m in &mut own {
        remove(m, "pricing");
    }
    own.extend(models);
    p["models"] = V::Array(own);
    p["fetched"] = json!(now())
}

pub struct Checked {
    pub url: String,
    pub text: String,
    pub models: Vec<V>,
}
pub async fn check(client: &Client, mut p: V) -> Result<Checked, String> {
    let base = s(&p["url"]).to_owned();
    if base.is_empty() {
        return Err("the address is missing".into());
    }
    let urls = [base.clone(), format!("{base}/v1")];
    let mut first = None;
    let anth = p["type"] == "anthropic";
    for url in &urls {
        p["url"] = json!(url);
        for &v in if anth { &[false, true][..] } else { &[false] } {
            match listed(client, &p, v).await {
                Ok(models) => {
                    let text = if models.is_empty() {
                        "it answers, but lists no models: add one by its id".into()
                    } else {
                        format!("it works, {} models", models.len())
                    };
                    return Ok(Checked {
                        url: url.clone(),
                        text,
                        models,
                    });
                }
                Err(e) => {
                    if e.status == 0 || v && matches!(e.status, 401 | 403) {
                        return Err(e.message());
                    }
                    if first.is_none() || matches!(e.status, 401 | 403) {
                        first = Some(e)
                    }
                }
            }
        }
    }
    let error = first.unwrap_or_else(Failure::missing);
    if matches!(error.status,401..=403|429|500..) {
        return Err(error.message());
    }
    let mut probe =
        json!({"model":"none","stream":true,"messages":[{"role":"user","content":"hi"}]});
    let path = if anth {
        probe["max_tokens"] = json!(16);
        "/messages"
    } else {
        "/chat/completions"
    };
    for url in urls {
        p["url"] = json!(url);
        if let Err(e) = request(client, &p, path, Some(&probe), true, 30).await {
            if matches!(e.status, 0 | 401..=403) {
                return Err(e.message());
            }
            if e.status == 405 || e.status == 404 && !e.text.to_lowercase().contains("model") {
                continue;
            }
        }
        return Ok(Checked {
            url,
            text: "it answers, but does not list its models: add one by its id".into(),
            models: vec![],
        });
    }
    Err("there is no such api at this address: check it, and the type".into())
}
