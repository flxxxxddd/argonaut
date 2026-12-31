use crate::{context::Api, *};

// Inclusive totals. Cache reads and reasoning are breakdowns, not extra tokens.
pub fn normalize(api: Api, u: &V) -> V {
    let (input, output, read, write, reasoning) = match api {
        Api::Anthropic => {
            let read = u["cache_read_input_tokens"].as_u64();
            let write = u["cache_creation_input_tokens"].as_u64();
            let input = u["input_tokens"].as_u64().and_then(|n| {
                n.checked_add(read.unwrap_or_default())?
                    .checked_add(write.unwrap_or_default())
            });
            (input, u["output_tokens"].as_u64(), read, write, None)
        }
        Api::OpenAI => (
            u["prompt_tokens"].as_u64(),
            u["completion_tokens"].as_u64(),
            u["prompt_tokens_details"]["cached_tokens"].as_u64(),
            None,
            u["completion_tokens_details"]["reasoning_tokens"].as_u64(),
        ),
    };
    json!({"input":input,"output":output,"cached":read,"writes":write,"reasoning":reasoning})
}

// Decimal strings keep QML, JSON persistence and repeated additions lossless.
// A millionth of a currency unit per million tokens is 10^-12 per token.
const RATE: u32 = 6;
const MONEY: u32 = RATE + 6;
fn units(text: &str, places: u32) -> Option<i128> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || text.ends_with('.')
        || fraction.len() > places as usize
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let n = whole
        .parse::<i128>()
        .ok()?
        .checked_mul(10_i128.pow(places))?;
    let tail = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i128>().ok()?
    };
    n.checked_add(tail * 10_i128.pow(places - fraction.len() as u32))
}
fn decimal(n: i128, places: u32) -> String {
    let scale = 10_u128.pow(places);
    let v = n.unsigned_abs();
    let sign = if n < 0 { "-" } else { "" };
    format!(
        "{sign}{}.{:0width$}",
        v / scale,
        v % scale,
        width = places as usize
    )
    .trim_end_matches('0')
    .trim_end_matches('.')
    .into()
}
pub(crate) fn rate(v: &V) -> Option<String> {
    let n = match v {
        V::String(text) => units(text, RATE)?,
        // JSON may render small numbers in exponent notation. Accept them
        // only if six decimals round-trip, never round a rate to zero.
        V::Number(num) if num.is_f64() => {
            let value = num.as_f64()?;
            let text = format!("{value:.6}");
            if text.parse::<f64>().ok()? != value {
                return None;
            }
            units(&text, RATE)?
        }
        V::Number(num) => units(&num.to_string(), RATE)?,
        _ => return None,
    };
    Some(decimal(n, RATE))
}
fn charge(p: &V, key: &str, tokens: u64) -> Option<i128> {
    if tokens == 0 {
        return Some(0);
    }
    units(p[key].as_str()?, RATE)?.checked_mul(tokens.into())
}
pub(crate) fn estimate_input(p: &V, tokens: u64) -> Option<String> {
    Some(decimal(charge(p, "input", tokens)?, MONEY))
}

// Require explicit cache counters, including zero. Chat Completions has no
// separate write category. Never infer a hit from a local prefix or a flag.
fn breakdown(snapshot: &V, u: &V) -> Option<(u64, u64, u64)> {
    let input = u["input"].as_u64()?;
    let read = u["cached"].as_u64()?;
    let write = match s(&snapshot["path"]) {
        "/messages" => u["writes"].as_u64()?,
        "/chat/completions" => 0,
        _ => return None,
    };
    let plain = input.checked_sub(read)?.checked_sub(write)?;
    Some((plain, read, write))
}
fn cost(p: &V, u: &V, (plain, read, write): (u64, u64, u64)) -> Option<V> {
    if p["source"] != "server_catalog" {
        return None;
    }
    let cache = charge(p, "cache_read", read)?.checked_add(charge(p, "cache_write", write)?)?;
    let mut out = pick(p, &["currency", "source"]);
    // Net vs plain input: writing a cache can cost more than it saves.
    if let Some(baseline) = charge(p, "input", read.checked_add(write)?) {
        out["savings"] = json!(decimal(baseline - cache, MONEY));
    }
    let amount = u["output"].as_u64().and_then(|output| {
        charge(p, "input", plain)?
            .checked_add(cache)?
            .checked_add(charge(p, "output", output)?)
    });
    if let Some(n) = amount {
        out["amount"] = json!(decimal(n, MONEY));
    }
    Some(out)
}
fn money(v: &V) -> Option<i128> {
    let text = v.as_str()?;
    match text.strip_prefix('-') {
        Some(rest) => units(rest, MONEY)?.checked_neg(),
        None => units(text, MONEY),
    }
}
// Combine only complete, like-for-like totals. Once a component is unknown
// it stays unknown, even when a later request has a price again.
fn merge_cost(ledger: &mut V, next: &V) {
    if ledger.get("attempts").is_none() {
        if next.is_object() {
            ledger["cost"] = next.clone();
        }
        return;
    }
    let Some(mut sum) = remove(ledger, "cost") else {
        return;
    };
    if sum["currency"] != next["currency"] || sum["source"] != next["source"] {
        return;
    }
    for key in ["amount", "savings"] {
        let n = money(&sum[key]).and_then(|n| n.checked_add(money(&next[key])?));
        if let Some(n) = n {
            sum[key] = json!(decimal(n, MONEY));
        } else {
            remove(&mut sum, key);
        }
    }
    if sum.get("amount").is_some() || sum.get("savings").is_some() {
        ledger["cost"] = sum;
    }
}

#[derive(Clone)]
pub struct Entry {
    pub attempts: u64,
    pub whole: bool,
    pub snapshot: V,
    pub usage: V,
}
// Track coverage separately for every counter: a partial sum is not a bill.
pub fn record(ledger: &mut V, e: Entry) {
    let mut last = json!({"context":e.snapshot,"usage":e.usage});
    if e.whole
        && let Some(parts) = breakdown(&e.snapshot, &e.usage)
    {
        add(&mut ledger["samples"], "cache", 1);
        if let Some(hit) = ratio(&e.usage) {
            last["cacheHitRatio"] = json!(hit);
        }
        if let Some(cost) = cost(&e.snapshot["pricing"], &e.usage, parts) {
            if cost["amount"].is_string() {
                add(&mut ledger["samples"], "cost", 1);
            }
            last["cost"] = cost;
        }
    }
    let lost = e.attempts - u64::from(e.whole);
    if lost > 0 {
        add(ledger, "incomplete", lost);
        remove(ledger, "cost");
    } else {
        merge_cost(ledger, &last["cost"]);
    }
    add(ledger, "attempts", e.attempts);
    for key in FIELDS {
        if let Some(n) = e.usage[key].as_u64() {
            add(&mut ledger["reported"], key, n);
            add(&mut ledger["samples"], key, 1);
        }
    }
    ledger["last"] = last;
}
/// What one piece of work has used, for a line of its own.
pub fn single(e: &Entry) -> V {
    let mut own = json!({});
    record(&mut own, e.clone());
    summary(&own)
}
/// Work of the engine beside the answer. The size of the last request of the chat is not its own.
pub fn aside(ledger: &mut V, e: Entry) {
    let last = ledger["last"].take();
    record(ledger, e);
    ledger["last"] = last
}
const FIELDS: [&str; 5] = ["input", "output", "cached", "writes", "reasoning"];
fn add(v: &mut V, k: &str, n: u64) {
    v[k] = json!(v[k].as_u64().unwrap_or_default().saturating_add(n))
}
fn ratio(counters: &V) -> Option<f64> {
    let input = counters["input"].as_u64().filter(|n| *n > 0)?;
    let read = counters["cached"].as_u64().filter(|n| *n <= input)?;
    Some(read as f64 / input as f64)
}
fn complete(out: &mut V) {
    if !out["attempts"].is_u64()
        || out["stopped"] == true
        || ["incomplete", "stoppedRuns", "untrackedRuns"]
            .iter()
            .any(|k| out[k].as_u64().unwrap_or(0) > 0)
    {
        remove(out, "cost");
    } else if out["samples"]["cache"] == out["attempts"]
        // Reported counters saturate; do not divide a potentially clipped sum.
        && out["reported"]["input"] != u64::MAX
        && let Some(hit) = ratio(&out["reported"])
    {
        out["cacheHitRatio"] = json!(hit);
    }
}
pub fn summary(ledger: &V) -> V {
    let mut out = pick(
        ledger,
        &[
            "attempts",
            "incomplete",
            "reported",
            "samples",
            "cost",
            "stopped",
            "searches",
        ],
    );
    complete(&mut out);
    out
}

pub fn report(chat: &V) -> V {
    let mut total = json!({"untrackedRuns":0});
    let mut run = V::Null;
    for m in list(&chat["messages"])
        .iter()
        .filter(|m| m["role"] == "assistant")
    {
        let ledger = &m["usage"];
        run = summary(ledger);
        if let Some(last) = ledger.get("last") {
            run["last"] = last.clone();
        }
        let Some(n) = ledger["attempts"].as_u64() else {
            add(&mut total, "untrackedRuns", 1);
            continue;
        };
        merge_cost(&mut total, &run["cost"]);
        add(&mut total, "attempts", n);
        if let Some(n) = ledger["incomplete"].as_u64() {
            add(&mut total, "incomplete", n)
        }
        if ledger["stopped"] == true {
            add(&mut total, "stoppedRuns", 1)
        }
        if let Some(n) = ledger["searches"].as_u64() {
            add(&mut total, "searches", n)
        }
        for k in FIELDS {
            if let Some(n) = ledger["reported"][k].as_u64() {
                add(&mut total["reported"], k, n)
            }
        }
        for k in FIELDS.into_iter().chain(["cache", "cost"]) {
            if let Some(n) = ledger["samples"][k].as_u64() {
                add(&mut total["samples"], k, n)
            }
        }
    }
    complete(&mut total);
    json!({"chat":chat["id"],"run":run,"conversation":total,"service":summary(&chat["service"])})
}
