use crate::{context::Api, providers::Failure, *};
use std::collections::{BTreeMap, HashSet};
#[derive(Debug)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: V,
}
#[derive(Debug)]
pub struct Answer {
    pub said: V,
    pub calls: Vec<Call>,
    pub why: String,
    pub usage: V,
}
#[derive(Debug)]
pub enum Error {
    Broken(String),
    Rejected(String),
    Http(Failure),
}
impl Error {
    pub fn message(&self) -> String {
        match self {
            Self::Broken(s) | Self::Rejected(s) => s.clone(),
            Self::Http(e) => e.message(),
        }
    }
    pub fn delay(&self, attempt: usize) -> Option<u64> {
        let pause = *[2, 5, 10, 20, 30, 60, 60, 60].get(attempt)?;
        match self {
            Self::Broken(_) => Some(pause),
            Self::Http(f)
                if f.wait <= 120
                    && (matches!(f.status, 408 | 425 | 429 | 500 | 502..)
                        || f.status == 0
                            && (f.text.contains("did not answer in time")
                                || f.text.contains("connection to")
                                || attempt < 4 && f.text.starts_with("nobody answers"))) =>
            {
                Some(pause.max(f.wait))
            }
            _ => None,
        }
    }
}
fn broken() -> Error {
    Error::Broken("the answer broke off".into())
}
fn append(v: &mut V, text: &str) {
    if let V::String(buf) = v {
        buf.push_str(text)
    } else {
        *v = json!(text)
    }
}
const MAX: usize = 32 * 1024 * 1024;
#[derive(Default)]
pub struct Frames {
    line: Vec<u8>,
    data: Vec<u8>,
    pub done: bool,
}
impl Frames {
    pub fn push(
        &mut self,
        chunk: &[u8],
        mut take: impl FnMut(V) -> Result<(), Error>,
    ) -> Result<(), Error> {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            if self.done {
                break;
            }
            if self.line.len() + part.len() + self.data.len() > MAX {
                return Err(broken());
            }
            self.line.extend_from_slice(part);
            if !self.line.ends_with(b"\n") {
                continue;
            }
            self.line.pop();
            if self.line.ends_with(b"\r") {
                self.line.pop();
            }
            if let Some(value) = self.line.strip_prefix(b"data:") {
                if !self.data.is_empty() {
                    self.data.push(b'\n')
                }
                self.data.extend_from_slice(value.trim_ascii_start())
            } else if self.line.is_empty() && !self.data.is_empty() {
                if self.data == b"[DONE]" {
                    self.done = true;
                    take(json!({"type":"message_stop"}))?
                } else {
                    take(serde_json::from_slice(&self.data).map_err(|_| broken())?)?
                }
                self.data.clear()
            }
            self.line.clear()
        }
        Ok(())
    }
}
#[derive(Default)]
pub struct Decoder {
    blocks: BTreeMap<u64, V>,
    partial: BTreeMap<u64, String>,
    why: String,
    ended: bool,
    text: String,
    reason: String,
    field: String,
    usage: V,
}
impl Decoder {
    pub fn feed(
        &mut self,
        api: Api,
        e: V,
        whole: bool,
        on: &mut impl FnMut(&str, &str, bool),
    ) -> Result<(), Error> {
        if !e.is_object() {
            return Err(broken());
        }
        if !e["error"].is_null() || e["type"] == "error" {
            let status = if e.to_string().contains("overloaded") {
                529
            } else {
                500
            };
            return Err(Error::Broken(
                Failure {
                    status,
                    text: String::new(),
                    wait: 0,
                }
                .message(),
            ));
        }
        for src in [&e["usage"], &e["message"]["usage"]] {
            for (k, v) in src.as_object().into_iter().flatten() {
                self.usage[k] = v.clone()
            }
        }
        self.ended |= whole || e["type"] == "message_stop";
        if api == Api::OpenAI {
            let choice = &e["choices"][0];
            if let Some(why) = choice["finish_reason"].as_str() {
                self.why = why.into()
            }
            let d = &choice[if whole { "message" } else { "delta" }];
            for field in ["reasoning_content", "reasoning"] {
                if let Some(text) = d[field].as_str().filter(|v| !v.is_empty()) {
                    self.field = field.into();
                    self.reason += text;
                    on("thinking", text, false);
                    break;
                }
            }
            let text = d["content"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| list(&d["content"]).iter().map(|p| s(&p["text"])).collect());
            if !text.is_empty() {
                self.text += &text;
                on("text", &text, false)
            }
            for (n, call) in list(&d["tool_calls"]).iter().enumerate() {
                let i = call["index"].as_u64().unwrap_or(n as u64);
                let b = self
                    .blocks
                    .entry(i)
                    .or_insert_with(|| json!({"type":"tool_use"}));
                let f = &call["function"];
                for (k, v) in [("id", &call["id"]), ("name", &f["name"])] {
                    if !s(v).is_empty() {
                        if !b[k].is_null() && b[k] != *v {
                            return Err(broken());
                        }
                        b[k] = v.clone()
                    }
                }
                self.partial
                    .entry(i)
                    .or_default()
                    .push_str(s(&f["arguments"]));
                on("busy", "", false)
            }
            return Ok(());
        }
        if whole {
            self.why = s(&e["stop_reason"]).into();
            for (i, b) in list(&e["content"]).iter().enumerate() {
                let kind = s(&b["type"]);
                if matches!(kind, "text" | "thinking") {
                    on(kind, s(&b[kind]), false)
                }
                self.blocks.insert(i as u64, b.clone());
            }
            return Ok(());
        }
        let d = &e["delta"];
        match s(&e["type"]) {
            "content_block_start" => {
                let i = e["index"].as_u64().ok_or_else(broken)?;
                let b = &e["content_block"];
                let kind = s(&b["type"]);
                if matches!(kind, "text" | "thinking") {
                    on(kind, s(&b[kind]), true)
                }
                if self.blocks.insert(i, b.clone()).is_some() {
                    return Err(broken());
                }
            }
            "content_block_delta" => {
                let i = e["index"].as_u64().ok_or_else(broken)?;
                let b = self
                    .blocks
                    .entry(i)
                    .or_insert_with(|| json!({"type":"text","text":""}));
                let kind = s(&d["type"]).trim_end_matches("_delta");
                match kind {
                    "text" | "thinking" | "signature" => {
                        let val = d[kind].as_str().ok_or_else(broken)?;
                        if !b.is_object() {
                            return Err(broken());
                        }
                        append(&mut b[kind], val);
                        if kind != "signature" {
                            on(kind, val, false)
                        }
                    }
                    "input_json" => {
                        self.partial
                            .entry(i)
                            .or_default()
                            .push_str(d["partial_json"].as_str().ok_or_else(broken)?);
                        on("busy", "", false)
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                if let Some(reason) = d["stop_reason"].as_str() {
                    self.why = reason.into()
                }
                if self.why == "refusal" {
                    let detail = s(&d["stop_details"]["explanation"]);
                    return Err(Error::Rejected(if detail.is_empty() {
                        "the model declined to answer this".into()
                    } else {
                        format!("the model declined to answer this: {detail}")
                    }));
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn finish(mut self, api: Api) -> Result<Answer, Error> {
        if !self.ended && self.why.is_empty() {
            return Err(broken());
        }
        let anth = api == Api::Anthropic;
        let length = matches!(self.why.as_str(), "length" | "max_tokens");
        let command = self.blocks.values().any(|b| b["type"] == "tool_use");
        let complete = matches!(
            (api, self.why.as_str()),
            (Api::Anthropic, "tool_use") | (Api::OpenAI, "tool_calls")
        );
        if length {
            self.why = if command { "length-command" } else { "length" }.into()
        } else if command && !complete {
            return Err(broken());
        }
        if self.why == "refusal" {
            return Err(Error::Rejected("the model declined to answer this".into()));
        }
        if self.why == "content_filter" && self.text.is_empty() {
            return Err(Error::Rejected(
                "the filter of the server stopped this answer".into(),
            ));
        }
        let mut calls = vec![];
        let mut ids = HashSet::new();
        let mut content = vec![];
        for (i, mut b) in self.blocks {
            if b["type"] == "tool_use" {
                if !complete {
                    continue;
                }
                let id = match b["id"].as_str().filter(|id| !id.is_empty()) {
                    Some(id) => id.to_owned(),
                    None if !anth => format!("call_{}", token()),
                    _ => return Err(broken()),
                };
                if !ids.insert(id.clone()) {
                    return Err(broken());
                }
                let name = s(&b["name"]).to_owned();
                let args = if let Some(raw) = self.partial.get(&i) {
                    serde_json::from_str::<V>(raw).map_err(|_| broken())?
                } else {
                    b["input"].clone()
                };
                if name.is_empty() || !args.is_object() {
                    return Err(broken());
                }
                if anth {
                    b["input"] = args.clone()
                } else {
                    b = json!({"type":"function","id":id,"function":{"name":name,"arguments":self.partial[&i]}})
                }
                calls.push(Call { id, name, args })
            }
            if b["type"] == "text" && s(&b["text"]).trim().is_empty() {
                continue;
            }
            if length && b["type"] == "thinking" && s(&b["signature"]).is_empty() {
                continue;
            }
            content.push(b)
        }
        let mut said = json!({"role":"assistant"});
        if anth {
            if length {
                while content.last().is_some_and(|b| b["type"] != "text") {
                    content.pop();
                }
            }
            if content.is_empty() {
                content.push(json!({"type":"text","text":"(empty)"}))
            }
            said["content"] = V::Array(content)
        } else {
            said["content"] = if !self.text.is_empty() {
                json!(self.text)
            } else if calls.is_empty() {
                json!("(empty)")
            } else {
                V::Null
            };
            if !calls.is_empty() {
                said["tool_calls"] = V::Array(content);
                if self.field == "reasoning_content" {
                    said[&self.field] = json!(self.reason)
                }
            }
        }
        Ok(Answer {
            said,
            calls,
            why: self.why,
            usage: self.usage,
        })
    }
}
/// `usage` keeps the counters of a stream that breaks before its end.
pub async fn take(
    r: reqwest::Response,
    api: Api,
    on: impl FnMut(&str, &str, bool),
    usage: &mut V,
) -> Result<Answer, Error> {
    let mut decoder = Decoder::default();
    let read = read(&mut decoder, r, api, on).await;
    *usage = decoder.usage.clone();
    read?;
    decoder.finish(api)
}
async fn read(
    decoder: &mut Decoder,
    mut r: reqwest::Response,
    api: Api,
    mut on: impl FnMut(&str, &str, bool),
) -> Result<(), Error> {
    if r.headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("json"))
    {
        let data = providers::bytes(r, MAX).await.map_err(|_| broken())?;
        decoder.feed(
            api,
            serde_json::from_slice(&data).map_err(|_| broken())?,
            true,
            &mut on,
        )?
    } else {
        let mut frames = Frames::default();
        while let Some(chunk) = r.chunk().await.map_err(|_| broken())? {
            frames.push(&chunk, |e| decoder.feed(api, e, false, &mut on))?;
            if frames.done {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // Integration tests shorten the second, so the length of a pause is held here.
    #[test]
    fn pauses() {
        let e = Error::Broken(String::new());
        let all: Vec<_> = (0..9).map_while(|n| e.delay(n)).collect();
        assert_eq!(all, [2, 5, 10, 20, 30, 60, 60, 60]);
        let http = |status, wait| {
            Error::Http(Failure {
                status,
                text: String::new(),
                wait,
            })
        };
        assert_eq!(http(429, 90).delay(0), Some(90));
        assert_eq!(http(429, 9000).delay(0), None);
        assert_eq!(http(401, 0).delay(0), None);
    }
}
