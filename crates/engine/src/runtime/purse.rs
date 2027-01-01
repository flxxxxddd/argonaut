//! What was spent, and the limit of a month.
use super::*;
use jiff::{Timestamp, tz::TimeZone};

/// A limit is told when so much of it is used.
const WARN: f64 = 0.8;

impl Owner {
    /// The limit of a month, and whether nothing new begins when it is reached.
    fn purse(&self) -> Option<(f64, bool)> {
        let p = &self.cfg["agent"]["spending"];
        let most = p["month"].as_f64().filter(|n| *n > 0.)?;
        Some((most, p["stop"] != false))
    }
    fn this_month(&self) -> f64 {
        spending::month(&self.ledger, Timestamp::now(), &TimeZone::system())
    }
    /// Why nothing new may begin, if it is so.
    pub(super) fn broke(&self) -> Option<String> {
        let (most, stop) = self.purse()?;
        (stop && self.this_month() >= most).then(|| {
            format!(
                "The limit of this month is reached, {most}. Raise it where you see what was spent"
            )
        })
    }
    /// An answer is over: its line, and a word when the limit comes close.
    pub(super) fn paid(&mut self, row: Option<V>) -> io::Result<()> {
        let most = self.purse().map(|p| p.0);
        let before = most.map(|_| self.this_month());
        self.ledger.add(row);
        if let (Some(most), Some(before)) = (most, before) {
            let now = self.this_month();
            let past = |part: f64| before < most * part && now >= most * part;
            if past(1.) {
                emit(
                    json!({"note":format!("The limit of this month is reached: {now:.2} of {most}")}),
                )?
            } else if past(WARN) {
                emit(json!({"note":format!("{now:.2} of the {most} for this month are spent")}))?
            }
        }
        Ok(())
    }
    pub(super) fn spending(&mut self, c: &V) -> io::Result<()> {
        if c.get("month").is_some() || c.get("stop").is_some() {
            let mut next = self.cfg.clone();
            if !next["agent"].is_object() {
                next["agent"] = json!({})
            }
            if let Some(n) = c.get("month") {
                match n.as_f64() {
                    Some(x) if x > 0. && x.is_finite() => {
                        next["agent"]["spending"]["month"] = n.clone()
                    }
                    _ => {
                        remove(&mut next["agent"]["spending"], "month");
                    }
                }
            }
            if let Some(stop) = c["stop"].as_bool() {
                next["agent"]["spending"]["stop"] = json!(stop)
            }
            if !self.commit(next)? {
                return emit(json!({"note":"Could not save the limit"}));
            }
        }
        let now = Timestamp::now();
        let tz = TimeZone::system();
        let mut all = spending::report(
            &self.ledger,
            &self.chats.items,
            c["days"].as_u64(),
            now,
            &tz,
        );
        all["back"] = c["days"].clone();
        if let Some((most, stop)) = self.purse() {
            all["limit"] = json!(most);
            all["stop"] = json!(stop)
        }
        emit(json!({"spending":all}))
    }
}
