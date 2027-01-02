pub const CUT: &str = "[from argonaut: your answer reached the limit of its length and was cut off. Go on exactly where it stopped, without repeating what is there.]";
pub const LOOK: &str = "[from argonaut: you have changed files while a screen with your work is open, and have not looked at it since. Look at it now with the screen tool, at the picture too, and try what you have changed. Put right what is not as it should be. Then end, without repeating what you have said.]";
pub const CUT_COMMAND: &str = "[from argonaut: your answer reached the limit of its length while you wrote a command. That command did not run, nothing of it. Do it in smaller steps: write a large file in parts, about 200 lines with each command, the first with > and the others with >>.]";
pub const TITLE: &str = "Above is the beginning of a chat. Give it a name for a list of chats: 2 to 5 words that say what it is about, so that it can be told from other chats.
- Write it in the language of the question, not in English when the question is not English.
- Only the first letter is a capital one, besides names.
- When there is no subject yet, only a greeting in whatever words, thanks or a test, reply with a single \"-\".
Reply with the name only, no quotes, no period.";
use crate::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
/// A picture for the model, in base64.
#[derive(Clone)]
pub struct Shot {
    pub of: String,
    pub kind: &'static str,
    pub data: String,
}
fn pictured(p: &V) -> bool {
    matches!(s(&p["type"]), "image" | "image_url")
}
/// How many pictures the steps of this answer have brought.
pub fn pictures(added: &[V]) -> usize {
    let all = added.iter().flat_map(|m| list(&m["content"]));
    all.filter(|p| pictured(p)).count()
}
/// The oldest of them go, but for so many. What comes after them is read anew, so it is done seldom.
pub fn forget_pictures(added: &mut [V], keep: usize) -> bool {
    let mut gone = pictures(added).saturating_sub(keep);
    let changed = gone > 0;
    for p in added
        .iter_mut()
        .filter_map(|m| m["content"].as_array_mut())
        .flatten()
    {
        if gone > 0 && pictured(p) {
            *p = json!({"type":"text","text":"(it is not shown any more)"});
            gone -= 1
        }
    }
    changed
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Api {
    Anthropic,
    OpenAI,
}
impl Api {
    pub fn of(p: &V) -> Self {
        if p["type"] == "openai" {
            Self::OpenAI
        } else {
            Self::Anthropic
        }
    }
    pub fn results(self, done: &[(String, String, bool)]) -> Vec<V> {
        match self {
            Self::Anthropic => vec![
                json!({"role":"user","content":done.iter().map(|(id,text,bad)|json!({"type":"tool_result","tool_use_id":id,"content":text,"is_error":bad})).collect::<Vec<_>>()}),
            ],
            Self::OpenAI => done
                .iter()
                .map(|(id, text, _)| json!({"role":"tool","tool_call_id":id,"content":text}))
                .collect(),
        }
    }
    /// What the steps have seen, right after what they say. Later answers have only the words.
    pub fn seen(self, results: &mut Vec<V>, shots: Vec<Shot>) {
        let mut parts = vec![];
        for s in shots {
            parts.push(json!({"type":"text","text":format!("[the picture of {}]", s.of)}));
            parts.push(self.file(&json!({"kind":"image","mime":s.kind}), s.data))
        }
        if parts.is_empty() {
            return;
        }
        match (
            self,
            results.last_mut().and_then(|m| m["content"].as_array_mut()),
        ) {
            (Self::Anthropic, Some(all)) => all.extend(parts),
            _ => results.push(json!({"role":"user","content":parts})),
        }
    }
    pub(crate) fn file(self, f: &V, data: String) -> V {
        match (self, f["kind"] == "image") {
            (Self::Anthropic, true) => {
                json!({"type":"image","source":{"type":"base64","media_type":f["mime"],"data":data}})
            }
            (Self::Anthropic, false) => {
                json!({"type":"document","title":f["name"],"source":{"type":"base64","media_type":"application/pdf","data":data}})
            }
            (Self::OpenAI, true) => {
                json!({"type":"image_url","image_url":{"url":format!("data:{};base64,{data}",s(&f["mime"]))}})
            }
            (Self::OpenAI, false) => {
                json!({"type":"file","file":{"filename":f["name"],"file_data":format!("data:application/pdf;base64,{data}")}})
            }
        }
    }
    pub async fn content(self, m: &V, pdf_text: bool) -> Result<V, String> {
        let mut parts = vec![];
        for f in list(&m["files"]) {
            let name = s(&f["name"]);
            let path = s(&f["path"]);
            let text = if let Some(text) = f["inline"].as_str() {
                format!("File {name}:\n````\n{text}\n````")
            } else if !tokio::fs::try_exists(path).await.unwrap_or(false) {
                format!("File {name}: it is gone")
            } else {
                match s(&f["kind"]) {
                    "pdf" if pdf_text => {
                        let text = attachments::out(
                            argonaut_platform::tools::pdf_text(path.as_ref()),
                            60,
                            usize::MAX,
                        )
                        .await;
                        format!(
                            "File {name}, the text of its pages:\n````\n{}\n````",
                            if text.is_empty() {
                                "(no text in it, only pictures)"
                            } else {
                                &text
                            }
                        )
                    }
                    "text" | "image" | "pdf" => {
                        let data = tokio::fs::read(path)
                            .await
                            .map_err(|_| format!("{name} is gone"))?;
                        if f["kind"] == "text" {
                            format!(
                                "File {name}:\n````\n{}\n````",
                                String::from_utf8_lossy(&data)
                            )
                        } else {
                            let data = tokio::task::spawn_blocking(move || STANDARD.encode(data))
                                .await
                                .map_err(|_| "could not encode attachment")?;
                            parts.push(self.file(f, data));
                            continue;
                        }
                    }
                    _ => format!(
                        "File {name} ({} bytes) is on this computer at {path}. It is not in the question itself: read what you need of it with run_command.",
                        f["size"]
                    ),
                }
            };
            parts.push(json!({"type":"text","text":text}))
        }
        for c in list(&m["context"]) {
            parts.push(json!({"type":"text","text":c["text"]}))
        }
        if let Some(open) = m["screens"].as_str() {
            parts.push(json!({"type":"text","text":open}))
        }
        let text = s(&m["text"]).trim();
        if !text.is_empty() || parts.is_empty() {
            parts.push(json!({"type":"text","text":if text.is_empty(){"(empty)"}else{text}}))
        }
        Ok(if parts.len() == 1 && parts[0]["type"] == "text" {
            parts[0]["text"].take()
        } else {
            V::Array(parts)
        })
    }
    pub async fn history(self, msgs: &[V], pdf_text: bool) -> Result<Vec<V>, String> {
        self.project(msgs, pdf_text)
            .await
            .map(|(messages, _)| messages)
    }
    pub(crate) async fn project(
        self,
        msgs: &[V],
        pdf_text: bool,
    ) -> Result<(Vec<V>, BTreeMap<usize, usize>), String> {
        let mut sources = BTreeMap::new();
        let mut out = vec![];
        for m in msgs {
            if m["role"] == "user" {
                let content = self.content(m, pdf_text).await?;
                sources.insert(
                    out.len(),
                    list(&m["files"]).len() + list(&m["context"]).len(),
                );
                out.push(json!({"role":"user","content":content}));
                continue;
            }
            let mut steps = BTreeMap::<u64, Vec<&V>>::new();
            for p in list(&m["parts"]) {
                steps
                    .entry(p["step"].as_u64().unwrap_or(0))
                    .or_default()
                    .push(p)
            }
            let last = steps.keys().last().copied();
            for (n, parts) in steps {
                let mut text = parts
                    .iter()
                    .filter(|p| p["type"] == "text")
                    .map(|p| s(&p["text"]))
                    .collect::<Vec<_>>()
                    .join("\n\n")
                    .trim()
                    .to_owned();
                let mut calls = vec![];
                let mut done = vec![];
                for p in parts.into_iter().filter(|p| p["type"] == "tool") {
                    let mut args = p
                        .get("args")
                        .cloned()
                        .unwrap_or_else(|| pick(p, &["command", "why"]));
                    for flag in ["root", "outside"] {
                        if p[flag] == true {
                            args[flag] = json!(true)
                        }
                    }
                    let name = if let Some(name) = p["name"].as_str() {
                        name
                    } else if args.get("service").is_some() {
                        "xvii"
                    } else {
                        "run_command"
                    };
                    calls.push(match self{Self::Anthropic=>json!({"type":"tool_use","id":p["call"],"name":name,"input":args}),Self::OpenAI=>json!({"id":p["call"],"type":"function","function":{"name":name,"arguments":args.to_string()}})});
                    let told = s(&p["told"]);
                    done.push((
                        s(&p["call"]).to_owned(),
                        if told.is_empty() {
                            "The user stopped this before it ran.".to_owned()
                        } else {
                            told.into()
                        },
                        p["state"] != "done" || p["code"].as_i64().unwrap_or_default() != 0,
                    ))
                }
                if text.is_empty() && calls.is_empty() {
                    continue;
                }
                if m["cut"] == true && calls.is_empty() && last == Some(n) {
                    text += "\n\n[this answer was cut off here: argonaut started anew]"
                }
                let mut reply = json!({"role":"assistant"});
                if self == Self::Anthropic {
                    if !text.is_empty() {
                        calls.insert(0, json!({"type":"text","text":text}))
                    }
                    reply["content"] = V::Array(calls)
                } else {
                    reply["content"] = if text.is_empty() {
                        V::Null
                    } else {
                        json!(text)
                    };
                    if !calls.is_empty() {
                        reply["tool_calls"] = V::Array(calls)
                    }
                }
                out.push(reply);
                if !done.is_empty() {
                    out.extend(self.results(&done))
                } else if last != Some(n) {
                    let was = |k: &str| list(&m[k]).contains(&json!(n));
                    let why = match () {
                        _ if was("halves") => CUT_COMMAND,
                        _ if was("looks") => LOOK,
                        _ => CUT,
                    };
                    out.push(json!({"role":"user","content":why}))
                }
            }
        }
        Ok((out, sources))
    }
}
