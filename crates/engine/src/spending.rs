//! What all answers have used, for as long as there are any. Chats can be deleted, so there is a line of its own for each
//! answer: numbers, the model and the chat, and none of the words.
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use jiff::{Timestamp, ToSpan, ZonedDateTime, civil::Date, tz::TimeZone};

use crate::*;

const FILE: &str = "spending.jsonl";

pub struct Ledger {
    path: PathBuf,
    rows: Vec<V>,
    /// answers that have a line, and which one
    at: HashMap<String, usize>,
}
impl Ledger {
    pub fn load(state: &Path) -> Self {
        let path = state.join(FILE);
        let mut out = Self {
            path,
            rows: vec![],
            at: HashMap::new(),
        };
        let text = fs::read_to_string(&out.path).unwrap_or_default();
        // a line that was cut off when the power went is no reason to lose the others
        if !text.is_empty() && !text.ends_with('\n') {
            let _ = out.append("\n");
        }
        for row in text.lines().filter_map(|l| serde_json::from_str(l).ok()) {
            out.put(row)
        }
        out
    }
    /// An answer that went on later has one line, the last one.
    fn put(&mut self, row: V) {
        let id = s(&row["id"]).to_owned();
        match self.at.get(&id) {
            Some(i) if !id.is_empty() => self.rows[*i] = row,
            _ => {
                if !id.is_empty() {
                    self.at.insert(id, self.rows.len());
                }
                self.rows.push(row)
            }
        }
    }
    pub fn add(&mut self, row: Option<V>) {
        let Some(row) = row else { return };
        if self.at.get(s(&row["id"])).map(|i| &self.rows[*i]) == Some(&row) {
            return;
        }
        // it is not worth an answer that could not be saved
        let _ = self.append(&format!("{row}\n"));
        self.put(row)
    }
    fn append(&self, text: &str) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            storage::private(dir)?
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(text.as_bytes())
    }
    /// Before a chat goes or loses answers.
    pub fn keep(&mut self, chat: &V) {
        for m in list(&chat["messages"]) {
            if !self.at.contains_key(s(&m["id"])) {
                self.add(row(s(&chat["id"]), m))
            }
        }
    }
    /// The answers of one chat are in another from now on.
    pub fn hand_over(&mut self, from: &str, to: &str) {
        let own = self.rows.iter().filter(|r| r["chat"] == from);
        let own: Vec<V> = own.filter(|r| r["id"].is_string()).cloned().collect();
        for mut r in own {
            r["chat"] = json!(to);
            self.add(Some(r))
        }
    }
    /// What was used beside an answer: a title, a shorter view, a few words without a chat.
    pub fn aside(&mut self, chat: &str, e: &accounting::Entry) {
        let mut used = json!({});
        accounting::record(&mut used, e.clone());
        let m = json!({"role":"assistant","at":millis(),"took":0,"usage":used});
        self.add(row(chat, &m))
    }
}

/// The price of a model in the table that goes along, for a server that does not say its own. In a currency unit.
fn guess(model: &str, u: &V) -> Option<f64> {
    let p = &known::model(model)?["price"];
    let (input, output) = (p["input"].as_f64()?, p["output"].as_f64()?);
    let n = |k: &str| u[k].as_u64().unwrap_or_default() as f64;
    let plain = (n("input") - n("cached") - n("writes")).max(0.);
    let read = p["cache_read"].as_f64().unwrap_or(input);
    let write = p["cache_write"].as_f64().unwrap_or(input);
    Some((plain * input + n("cached") * read + n("writes") * write + n("output") * output) / 1e6)
}
/// The line of an answer that is over. Nothing when no model was asked.
pub fn row(chat: &str, m: &V) -> Option<V> {
    let u = &m["usage"];
    if m["role"] != "assistant" || m.get("took").is_none() || u["attempts"].as_u64()? == 0 {
        return None;
    }
    let route = &u["last"]["context"];
    let of = |k: &str| u["reported"][k].as_u64().unwrap_or_default();
    let parts = list(&m["parts"]);
    let change = |k: &str| -> u64 {
        let n = |p: &V| (p["state"] == "done").then(|| p["change"][k].as_u64())?;
        parts.iter().filter_map(n).sum()
    };
    let steps = parts.iter().filter(|p| p["type"] == "tool").count();
    let mut r = json!({"at":m["at"],"chat":chat,"provider":route["provider"],"model":route["model"],
        "input":of("input"),"output":of("output"),"cached":of("cached"),"writes":of("writes"),
        "steps":steps,"added":change("added"),"removed":change("removed"),"took":m["took"]});
    if let Some(id) = m["id"].as_str() {
        r["id"] = json!(id)
    }
    let cost = &u["cost"];
    if let Some(n) = cost["amount"].as_str().and_then(|t| t.parse::<f64>().ok()) {
        r["cost"] = json!(n);
        r["currency"] = cost["currency"].clone()
    } else if let Some(n) = guess(s(&route["model"]), &u["reported"]) {
        r["cost"] = json!(n);
        r["guess"] = json!(true)
    }
    Some(r)
}

#[derive(Clone, Default)]
struct Sum {
    n: u64,
    input: u64,
    output: u64,
    cached: u64,
    cost: f64,
    steps: u64,
    added: u64,
    removed: u64,
}
impl Sum {
    fn add(&mut self, r: &V) {
        let n = |k: &str| r[k].as_u64().unwrap_or_default();
        // a title is no answer
        self.n += u64::from(r["id"].is_string());
        self.input += n("input");
        self.output += n("output");
        self.cached += n("cached");
        self.cost += r["cost"].as_f64().unwrap_or_default();
        self.steps += n("steps");
        self.added += n("added");
        self.removed += n("removed")
    }
    fn tell(&self) -> V {
        json!({"answers":self.n,"input":self.input,"output":self.output,"cached":self.cached,"cost":cents(self.cost),
            "steps":self.steps,"added":self.added,"removed":self.removed})
    }
}
/// A hundredth of a cent is enough for a picture.
fn cents(n: f64) -> f64 {
    (n * 1e4).round() / 1e4
}
fn moment(r: &V, tz: &TimeZone) -> Option<ZonedDateTime> {
    let at = i64::try_from(r["at"].as_u64()?).ok()?;
    Some(
        Timestamp::from_millisecond(at)
            .ok()?
            .to_zoned_datetime(tz.clone()),
    )
}
fn with(mut v: V, more: V) -> V {
    for (k, x) in more.as_object().into_iter().flatten() {
        v[k] = x.clone()
    }
    v
}
/// The days in a row that end today or yesterday, and the longest there were.
fn streaks(days: &BTreeMap<Date, Sum>, today: Date) -> (u32, u32) {
    let (mut run, mut most, mut before) = (0, 0, None::<Date>);
    for d in days.iter().filter(|d| d.1.n > 0).map(|d| *d.0) {
        let next = before.is_some_and(|b| b.tomorrow().is_ok_and(|t| t == d));
        run = if next { run + 1 } else { 1 };
        most = most.max(run);
        before = Some(d)
    }
    let goes = before.is_some_and(|b| b == today || b.tomorrow().is_ok_and(|t| t == today));
    (if goes { run } else { 0 }, most)
}

/// Everything a window draws. `days`: how far back the sums go, all of it without; the days are always all there.
pub fn report(
    ledger: &Ledger,
    chats: &BTreeMap<String, V>,
    days: Option<u64>,
    now: Timestamp,
    tz: &TimeZone,
) -> V {
    // answers that were made before there was a ledger, or on another computer
    let mut more = vec![];
    for (id, c) in chats {
        for m in list(&c["messages"]) {
            if !ledger.at.contains_key(s(&m["id"])) {
                more.extend(row(id, m))
            }
        }
    }
    let today = now.to_zoned_datetime(tz.clone()).date();
    let first = days.map(|n| today.saturating_sub((n.max(1) as i64 - 1).days()));
    let mut by_day = BTreeMap::<Date, (Sum, BTreeMap<String, (u64, f64)>)>::new();
    let mut models = BTreeMap::<String, (V, Sum)>::new();
    let mut by_chat = BTreeMap::<String, Sum>::new();
    let mut projects = BTreeMap::<String, Sum>::new();
    let mut hours = vec![vec![0u64; 24]; 7];
    let (mut all, mut unpriced, mut guessed, mut saved) = (Sum::default(), 0u64, 0u64, 0f64);
    let mut currency = HashMap::<String, u64>::new();
    let mut longest = (0f64, String::new());
    let mut month = 0f64;
    for r in ledger.rows.iter().chain(&more) {
        let Some(at) = moment(r, tz) else { continue };
        let day = at.date();
        let model = match (s(&r["provider"]), s(&r["model"])) {
            ("", "") => "other".to_owned(),
            (p, m) => format!("{p}/{m}"),
        };
        let tokens = |k: &str| r[k].as_u64().unwrap_or_default();
        let (used, cost) = (
            tokens("input") + tokens("output"),
            r["cost"].as_f64().unwrap_or_default(),
        );
        let d = by_day.entry(day).or_default();
        d.0.add(r);
        let m = d.1.entry(model.clone()).or_default();
        *m = (m.0 + used, m.1 + cost);
        if (day.year(), day.month()) == (today.year(), today.month()) {
            month += cost
        }
        if first.is_some_and(|f| day < f) {
            continue;
        }
        all.add(r);
        if let Some(c) = r["currency"].as_str() {
            *currency.entry(c.into()).or_default() += 1
        }
        unpriced += u64::from(r.get("cost").is_none());
        guessed += u64::from(r["guess"] == true);
        if let Some(p) = known::model(s(&r["model"])).map(|m| &m["price"])
            && let (Some(plain), Some(read)) = (p["input"].as_f64(), p["cache_read"].as_f64())
        {
            let write = p["cache_write"].as_f64().unwrap_or(plain);
            saved += (tokens("cached") as f64 * (plain - read)
                - tokens("writes") as f64 * (write - plain))
                / 1e6
        }
        let m = models
            .entry(model)
            .or_insert_with(|| (pick(r, &["provider", "model"]), Sum::default()));
        m.1.add(r);
        let chat = s(&r["chat"]);
        if let Some(c) = chats.get(chat) {
            by_chat.entry(chat.into()).or_default().add(r);
            if !s(&c["project"]).is_empty() {
                projects.entry(s(&c["project"]).into()).or_default().add(r)
            }
        }
        if r["id"].is_string() {
            let (w, h) = (at.weekday().to_monday_zero_offset(), at.hour());
            hours[w as usize][h as usize] += 1;
            let took = r["took"].as_f64().unwrap_or_default();
            if took > longest.0 {
                longest = (took, chat.into())
            }
        }
    }
    let plain: BTreeMap<Date, Sum> = by_day.iter().map(|(d, x)| (*d, x.0.clone())).collect();
    let (streak, most) = streaks(&plain, today);
    let days: Vec<_> = by_day
        .iter()
        .map(|(d, (sum, by))| {
            let by: Vec<_> = by
                .iter()
                .map(|(m, (tokens, cost))| json!({"model":m,"tokens":tokens,"cost":cents(*cost)}))
                .collect();
            with(sum.tell(), json!({"day":d.to_string(),"models":by}))
        })
        .collect();
    fn best<K>(all: BTreeMap<K, Sum>, most: usize) -> Vec<(K, Sum)> {
        let mut v: Vec<_> = all.into_iter().collect();
        v.sort_by(|a, b| {
            let of = |x: &Sum| (x.cost, (x.input + x.output) as f64);
            of(&b.1)
                .partial_cmp(&of(&a.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v.truncate(most);
        v
    }
    let mut models: Vec<_> = models
        .into_iter()
        .map(|(id, (who, sum))| with(with(sum.tell(), who), json!({"id":id})))
        .collect();
    models.sort_by_key(|m| {
        let n = |k: &str| m[k].as_u64().unwrap_or_default();
        std::cmp::Reverse(n("input") + n("output"))
    });
    let named = |v: Vec<(String, Sum)>, key: &str| -> Vec<V> {
        v.into_iter()
            .map(|(id, sum)| with(sum.tell(), json!({key:id})))
            .collect()
    };
    let currency = currency.into_iter().max_by_key(|c| c.1).map(|c| c.0);
    json!({"today":today.to_string(),"range":first.map(|f| f.to_string()),"total":all.tell(),"days":days,"models":models,
        "chats":named(best(by_chat, 8), "chat"),"projects":named(best(projects, 6), "path"),"hours":hours,
        "currency":currency.unwrap_or("USD".into()),"unpriced":unpriced,"guessed":guessed,"saved":cents(saved.max(0.)),
        "streak":streak,"longestStreak":most,"longest":longest.0,"longestChat":longest.1,"month":cents(month)})
}
/// The sum of this month, in the currency of the prices.
pub fn month(ledger: &Ledger, now: Timestamp, tz: &TimeZone) -> f64 {
    let today = now.to_zoned_datetime(tz.clone()).date();
    let is = |r: &&V| {
        moment(r, tz).is_some_and(|m| (m.year(), m.month()) == (today.year(), today.month()))
    };
    let rows = ledger.rows.iter().filter(is);
    rows.filter_map(|r| r["cost"].as_f64()).sum()
}
#[cfg(test)]
mod tests {
    use super::*;

    fn answer(id: &str, at: &str, input: u64, output: u64) -> V {
        let at = at.parse::<Timestamp>().unwrap().as_millisecond();
        json!({"id":id,"role":"assistant","at":at,"took":4.0,
            "parts":[{"type":"tool","state":"done","change":{"added":3,"removed":1}},{"type":"text","text":"secret words"}],
            "usage":{"attempts":1,"reported":{"input":input,"output":output,"cached":0},
                "last":{"context":{"provider":"a","model":"claude-opus-5-6"}}}})
    }
    fn tz() -> TimeZone {
        TimeZone::fixed(jiff::tz::offset(3))
    }
    #[test]
    fn an_answer_is_a_line_without_its_words() {
        let r = row(
            "c",
            &answer("1", "2026-12-31T22:30:00Z", 1_000_000, 100_000),
        )
        .unwrap();
        assert!(!r.to_string().contains("secret"));
        // 4 for what was read and 2 for what was written, by the table
        assert_eq!((r["cost"].as_f64(), &r["guess"]), (Some(6.), &json!(true)));
        assert_eq!((&r["added"], &r["steps"]), (&json!(3), &json!(1)));
        // what the server has said counts more
        let mut m = answer("1", "2026-12-31T22:30:00Z", 5, 5);
        m["usage"]["cost"] = json!({"currency":"EUR","amount":"0.25"});
        let r = row("c", &m).unwrap();
        assert_eq!(
            (r["cost"].as_f64(), &r["currency"]),
            (Some(0.25), &json!("EUR"))
        );
        assert!(r.get("guess").is_none());
        m["usage"]["attempts"] = json!(0);
        assert!(row("c", &m).is_none());
    }
    #[test]
    fn the_sums_are_of_the_right_days() {
        let t = tempfile::tempdir().unwrap();
        let mut l = Ledger::load(t.path());
        // half past one of the next day, where the user is
        l.add(row("gone", &answer("1", "2026-12-31T22:30:00Z", 10, 1)));
        l.add(row("gone", &answer("2", "2026-12-31T10:00:00Z", 20, 2)));
        // it went on, and is still one answer
        l.add(row("gone", &answer("2", "2026-12-31T10:00:00Z", 30, 3)));
        let chats = BTreeMap::from([(
            "c".to_owned(),
            json!({"id":"c","project":"/p","messages":[
                answer("2", "2026-12-31T10:00:00Z", 900, 900), answer("3", "2026-11-02T10:00:00Z", 40, 4)]}),
        )]);
        let now = "2027-01-01T09:00:00Z".parse().unwrap();
        let all = report(&l, &chats, None, now, &tz());
        let days: Vec<_> = list(&all["days"]).iter().map(|d| s(&d["day"])).collect();
        assert_eq!(days, ["2026-11-02", "2026-12-31", "2027-01-01"]);
        assert_eq!(all["total"]["input"], 80);
        assert_eq!(
            (&all["streak"], &all["longestStreak"]),
            (&json!(2), &json!(2))
        );
        // 1:30 on a friday
        assert_eq!(all["hours"][4][1], 1);
        // a chat that is gone has no name any more, but its tokens count
        assert_eq!(list(&all["chats"]).len(), 1);
        assert_eq!(all["projects"][0]["path"], "/p");
        let week = report(&l, &chats, Some(7), now, &tz());
        assert_eq!(
            (&week["total"]["input"], list(&week["days"]).len()),
            (&json!(40), 3)
        );
        let want = (10. * 4. + 20.) / 1e6;
        assert!((month(&l, now, &tz()) - want).abs() < 1e-12);
        // and all of it is there the next time, also after a line that was cut off
        std::fs::OpenOptions::new()
            .append(true)
            .open(t.path().join(FILE))
            .unwrap()
            .write_all(b"{\"id\":\"4\",")
            .unwrap();
        let again = Ledger::load(t.path());
        assert_eq!(report(&again, &chats, None, now, &tz()), all);
    }
}
