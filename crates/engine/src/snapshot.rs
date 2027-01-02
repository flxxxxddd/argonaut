use crate::{context::Api, generation::Request, *};
use std::io::{self, Write};

// Count JSON bytes without allocating a second copy of embedded files.
#[derive(Default)]
struct Counter(u64);
impl Write for Counter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn bytes(v: &V) -> u64 {
    let mut counter = Counter::default();
    serde_json::to_writer(&mut counter, v).expect("JSON Value to infallible counter");
    counter.0
}

/// The window and the longest answer of well known models, for servers that name neither.
/// They measure and shorten a talk, but never refuse a request.
fn typical(model: &str) -> Option<(u64, u64)> {
    if let Some(m) = known::model(model)
        && let (Some(all), Some(answer)) = (m["context"].as_u64(), m["output"].as_u64())
    {
        // Some count the answer as large as everything together.
        return Some((all, answer.min(128_000).min(all / 2)));
    }
    // One that is too new for the table is hardly smaller than those before it.
    let id = model
        .rsplit('/')
        .next()
        .unwrap_or(model)
        .to_ascii_lowercase()
        .replace('.', "-");
    let is = |names: &[&str]| names.iter().any(|n| id.starts_with(n));
    let recent = [
        "claude-fable-",
        "claude-mythos-",
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-5",
        "claude-opus-4-6",
        "claude-opus-4-7",
        "claude-opus-4-8",
        "claude-sonnet-4-6",
    ];
    if is(&recent) {
        Some((1_000_000, 128_000))
    } else if is(&["claude-"]) {
        Some((200_000, 32_000))
    } else if is(&["gpt-6"]) {
        Some((1_050_000, 128_000))
    } else if is(&["gpt-5"]) {
        Some((400_000, 128_000))
    } else if is(&["gemini-3", "gemini-4"]) {
        Some((1_048_576, 65_536))
    } else {
        None
    }
}

/// What one picture of a screen costs about, in tokens. They are made so that none costs more.
pub(crate) const SHOT: u64 = 1600;

/// The server keeps what it has read up to here.
fn mark(content: &mut V) {
    if content.is_string() {
        *content = json!([{"type":"text","text":content.take()}])
    }
    if let Some(last) = content.as_array_mut().and_then(|a| a.last_mut()) {
        last["cache_control"] = json!({"type":"ephemeral"})
    }
}

pub struct ContextSnapshot {
    pub path: &'static str,
    pub body: V,
    pub report: V,
}
impl Request {
    pub fn metadata(&self) -> &V {
        list(&self.provider["models"])
            .iter()
            .find(|m| m["id"] == self.model)
            .unwrap_or(&V::Null)
    }
    /// Without a limit there is nothing to fit, and no reason to build a body for it.
    pub fn limited(&self) -> bool {
        let m = self.metadata();
        let l = &m["limits"];
        [&l["window"], &l["input"], &m["ownInput"]]
            .iter()
            .any(|v| v.as_u64().is_some_and(|n| n > 0))
            || typical(&self.model).is_some()
    }
    pub async fn snapshot(
        &self,
        before: &[V],
        added: &[V],
        most: u64,
        platform: bool,
    ) -> Result<ContextSnapshot, String> {
        let before = compact::apply(before, &self.view);
        let (mut messages, sources) = self.api().project(&before, self.limits.pdf_text).await?;
        if self.marks() {
            // The mark at the end looks back only so far, and an answer can have more steps than that.
            // So the last questions have marks of their own: what was before them is read from the cache.
            let ends = sources.keys().rev();
            let ends: Vec<usize> = ends
                .filter(|i| !sources.contains_key(&(**i + 1)))
                .take(2)
                .copied()
                .collect();
            for i in ends {
                mark(&mut messages[i]["content"])
            }
        }
        messages.extend_from_slice(added);
        let original_len = messages.len();
        let (path, body) = self.body(messages, most, platform);
        // Pictures of this answer are not like text: what each of them costs is known.
        let steps = || list(&body["messages"]).iter().rev().take(added.len());
        let shots = steps().flat_map(|m| list(&m["content"]));
        let shots = shots.filter(|p| matches!(s(&p["type"]), "image" | "image_url"));
        let (shots, shown) = shots.fold((0, 0), |(n, size), p| (n + 1, size + bytes(p)));
        let wire = bytes(&body) - shown;
        let mut sizes = json!({});
        let mut remaining = wire;
        let mut count = |key: &str, v: &V| {
            if v.is_null() {
                return;
            }
            let n = bytes(v);
            remaining = remaining.saturating_sub(n);
            sizes[key] = json!(sizes[key].as_u64().unwrap_or_default() + n);
        };
        count("instructions", &body["system"]);
        count("tools", &body["tools"]);
        let mut media = 0;
        let msgs = list(&body["messages"]);
        let latest = msgs.len().checked_sub(added.len() + 1);
        let offset = msgs.len() - original_len;
        for (i, m) in msgs.iter().enumerate() {
            let content = &m["content"];
            let is_result = list(content)
                .first()
                .is_some_and(|p| p["type"] == "tool_result");
            let category = match s(&m["role"]) {
                "system" => "instructions",
                "tool" => "results",
                "user" if is_result => "results",
                "user" if Some(i) == latest => "prompt",
                _ => "history",
            };
            let files = i
                .checked_sub(offset)
                .and_then(|n| sources.get(&n))
                .copied()
                .unwrap_or_default();
            if let Some(parts) = content.as_array() {
                for (j, p) in parts.iter().enumerate() {
                    let drawn = matches!(s(&p["type"]), "image" | "image_url");
                    if drawn && latest.is_some_and(|l| i > l) {
                        continue;
                    }
                    if drawn || matches!(s(&p["type"]), "document" | "file") {
                        media += bytes(p)
                    }
                    count(if j < files { "attachments" } else { category }, p);
                }
            } else {
                count(if files > 0 { "attachments" } else { category }, content)
            }
            count("history", &m["tool_calls"]);
        }
        sizes["protocol"] = json!(remaining);
        let limits = &self.metadata()["limits"];
        let positive = |k: &str| limits[k].as_u64().filter(|n| *n > 0);
        let window = positive("window");
        let separate = positive("input");
        let output = positive("output");
        let reserve = match self.api() {
            Api::Anthropic => Some(most),
            Api::OpenAI => output,
        };
        let shared = window.zip(reserve).map(|(w, r)| w.saturating_sub(r));
        let catalog = match (shared, separate) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let owner = self.metadata()["ownInput"]
            .as_u64()
            .filter(|n| (1..=999_999_999).contains(n));
        let guess = typical(&self.model).map(|(all, answer)| {
            window
                .unwrap_or(all)
                .saturating_sub(reserve.unwrap_or(answer))
        });
        let capacity = catalog.or(owner).or(guess);
        let source = if catalog.is_some() {
            "catalog"
        } else if owner.is_some() {
            "owner"
        } else if guess.is_some() {
            "estimate"
        } else {
            "unknown"
        };
        let age = self.provider["fetched"]
            .as_u64()
            .filter(|_| catalog.is_some());
        let margin = capacity.map(|n| n.div_ceil(20));
        let usable = capacity.zip(margin).map(|(c, m)| c - m);
        let text = wire - media;
        let rate = self.ratio.unwrap_or(1. / 3.);
        // The same pictures and documents as last time: only the text has changed.
        let known = self.counted.filter(|c| c.media == media);
        let exact = known.is_some_and(|c| c.bytes == wire);
        let floor = match known.filter(|_| exact || media > 0) {
            Some(c) if wire >= c.bytes => c.tokens + ((wire - c.bytes) as f64 * rate).ceil() as u64,
            Some(c) => c
                .tokens
                .saturating_sub(((c.bytes - wire) as f64 * rate) as u64),
            None if self.ratio.is_some() => (text as f64 * rate).ceil() as u64,
            None => text.div_ceil(3),
        } + shots * SHOT;
        let priced = media == 0 || known.is_some();
        let method = match (exact, media > 0, known.is_some(), self.ratio.is_some()) {
            (true, ..) => "counted",
            (_, true, true, _) => "reported-delta",
            (_, true, false, _) => "unpriced-media",
            (.., true) => "reported-ratio",
            _ => "json-bytes/3",
        };
        let estimate = priced.then_some(floor);
        let free = usable.zip(estimate).map(|(n, e)| n.saturating_sub(e));
        let mut report = json!({"limitSource":source,"limitFetched":age,"limitStale":age.map(|at| now().saturating_sub(at) > 86400),"ownerInput":owner,"provider":self.provider["id"],"model":self.model,"path":path,"bytes":wire,"breakdownBytes":sizes,"estimate":estimate,"floor":floor,"media":media,"shots":shots,"method":method,"window":window,"inputLimit":separate,"outputLimit":output,"reserve":reserve,"margin":margin,"usable":usable,"free":free});
        // Freeze the tariff at dispatch; repricing retained history would make
        // old receipts change when the catalog or active route changes.
        if let Some(pricing) = self.pricing() {
            if let Some(n) = estimate.and_then(|n| accounting::estimate_input(&pricing, n)) {
                report["estimatedInputCost"] = json!(n);
            }
            report["pricing"] = pricing;
        }
        Ok(ContextSnapshot { path, body, report })
    }
}
