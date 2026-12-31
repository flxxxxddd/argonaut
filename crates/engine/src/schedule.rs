//! When a planned question is due. Clock arithmetic only; the owner loop runs it.
use crate::*;
use jiff::{Timestamp, ToSpan, civil::Time, tz::TimeZone};

fn zone(j: &V) -> Result<TimeZone, String> {
    let name = s(&j["when"]["zone"]);
    if name.is_empty() {
        return Ok(TimeZone::system());
    }
    TimeZone::get(name).map_err(|_| "There is no such time zone".into())
}
/// The first moment after `after`, in milliseconds. A time the clock leaves out
/// moves on by the gap; a time that comes twice counts once.
pub fn next(j: &V, after: u64) -> Result<Option<u64>, String> {
    let when = &j["when"];
    let zone = zone(j)?;
    let from = Timestamp::from_millisecond(after as i64).map_err(|_| "Not a time")?;
    let ms = |t: Timestamp| t.as_millisecond().max(0) as u64;
    let time = |t: &str| {
        t.parse::<Time>()
            .map_err(|_| "Give the time as 09:30".to_owned())
    };
    let found = match s(&when["kind"]) {
        "once" => {
            let at = s(&when["at"])
                .parse::<jiff::civil::DateTime>()
                .map_err(|_| "Give the date as 2027-01-31T09:30")?;
            let at = at
                .to_zoned_datetime(zone)
                .map_err(|_| "Not a time")?
                .timestamp();
            (at > from).then(|| ms(at))
        }
        "daily" => {
            let at = time(s(&when["time"]))?;
            let days = list(&when["days"]);
            if days
                .iter()
                .any(|d| !d.as_u64().is_some_and(|d| (1..=7).contains(&d)))
            {
                return Err("Days are 1, Monday, to 7, Sunday".into());
            }
            let mut date = from.to_zoned_datetime(zone.clone()).date();
            let mut out = None;
            for _ in 0..9 {
                let day = date.weekday().to_monday_one_offset() as u64;
                if days.is_empty() || days.iter().any(|d| *d == day) {
                    let t = date
                        .to_datetime(at)
                        .to_zoned_datetime(zone.clone())
                        .map_err(|_| "Not a time")?
                        .timestamp();
                    if t > from {
                        out = Some(ms(t));
                        break;
                    }
                }
                date = date.checked_add(1.day()).map_err(|_| "Not a time")?
            }
            out
        }
        "every" => {
            let n = when["minutes"].as_u64().unwrap_or(0);
            if !(15..=43200).contains(&n) {
                return Err("Repeat every 15 minutes at the most often".into());
            }
            // Counted from the approval, so a restart does not move it.
            let start = when["from"].as_u64().unwrap_or(after);
            let step = n * 60_000;
            Some(start + (after.saturating_sub(start) / step + 1) * step)
        }
        _ => return Err("Choose when it runs".into()),
    };
    Ok(found.filter(|t| j["expires"].as_u64().is_none_or(|e| *t < e)))
}
pub fn checked(j: &V, home: &std::path::Path) -> Result<V, String> {
    let title = s(&j["title"]).trim();
    let prompt = s(&j["prompt"]).trim();
    if title.is_empty() || title.chars().count() > 80 {
        return Err("A planned question needs a name".into());
    }
    if prompt.is_empty() || prompt.len() > 20_000 {
        return Err("Write what should be asked".into());
    }
    let id = s(&j["id"]);
    let mut out = json!({"id":if id.is_empty(){token()}else{id.to_owned()},"title":title,"prompt":prompt,"when":pick(&j["when"],&["kind","at","time","days","minutes","zone"]),"limits":{"minutes":j["limits"]["minutes"].as_u64().unwrap_or(10).clamp(1,120)}});
    if let Some(n) = j["limits"]["steps"].as_u64().filter(|n| *n > 0) {
        out["limits"]["steps"] = json!(n);
    }
    if let Some(id) = j["profile"].as_str().filter(|id| !id.is_empty()) {
        out["profile"] = json!(id);
    }
    let read = [
        "read_file",
        "list_directory",
        "search_files",
        "grep",
        "git_status",
        "git_diff",
    ];
    if let Some(tools) = j.get("tools") {
        if !tools.is_array() || list(tools).iter().any(|v| !read.contains(&s(v))) {
            return Err("Schedules only accept project read tools.".into());
        }
        out["tools"] = tools.clone();
    } else {
        out["tools"] = json!([]);
    }
    if let Some(n) = j["limits"]["tokens"].as_u64().filter(|n| *n > 0) {
        out["limits"]["tokens"] = json!(n)
    }
    if let Some(e) = j["expires"].as_u64() {
        out["expires"] = json!(e)
    }
    if let Some(m) = j["model"].as_str().filter(|m| !m.is_empty()) {
        out["model"] = json!(m)
    }
    if let Some(p) = j["project"].as_str().filter(|p| !p.is_empty()) {
        out["project"] = json!(policy::Scope::project(home, std::path::Path::new(p))?)
    }
    if next(&out, millis())?.is_none() {
        return Err("This time is over".into());
    }
    Ok(out)
}
/// The definition the user has said yes to. A run and its result do not change it.
pub fn seal(j: &V) -> String {
    let mut d = pick(
        j,
        &[
            "id", "title", "prompt", "when", "limits", "expires", "model", "project", "profile",
            "tools", "binding", "resolved",
        ],
    );
    remove(&mut d["when"], "from");
    compact::hash(&d)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn at(t: &str) -> u64 {
        t.parse::<Timestamp>().unwrap().as_millisecond() as u64
    }
    #[test]
    fn clocks_that_jump_and_repeat() {
        let daily = json!({"when":{"kind":"daily","time":"02:30","zone":"Europe/Berlin"}});
        // 29 March 2026: 02:30 does not exist, the clock goes from 2 to 3.
        let gap = next(&daily, at("2026-03-28T12:00:00Z")).unwrap().unwrap();
        assert_eq!(gap, at("2026-03-29T01:30:00Z"));
        assert_eq!(
            next(&daily, gap).unwrap().unwrap(),
            at("2026-03-30T00:30:00Z")
        );
        // 25 October 2026: 02:30 comes twice and counts once.
        let twice = next(&daily, at("2026-10-24T12:00:00Z")).unwrap().unwrap();
        assert_eq!(twice, at("2026-10-25T00:30:00Z"));
        assert_eq!(
            next(&daily, twice).unwrap().unwrap(),
            at("2026-10-26T01:30:00Z")
        );
        let week = json!({"when":{"kind":"daily","time":"09:00","days":[1],"zone":"UTC"}});
        assert_eq!(
            next(&week, at("2026-12-28T09:00:00Z")).unwrap().unwrap(),
            at("2027-01-04T09:00:00Z")
        );
        let every = json!({"when":{"kind":"every","minutes":60,"from":at("2026-01-01T00:10:00Z")},"expires":at("2026-01-01T03:00:00Z")});
        assert_eq!(
            next(&every, at("2026-01-01T01:30:00Z")).unwrap().unwrap(),
            at("2026-01-01T02:10:00Z")
        );
        assert_eq!(next(&every, at("2026-01-01T02:10:00Z")).unwrap(), None);
        let once = json!({"when":{"kind":"once","at":"2026-01-01T10:00","zone":"UTC"}});
        assert_eq!(next(&once, at("2026-01-01T10:00:00Z")).unwrap(), None);
        for bad in [
            json!({"when":{"kind":"every","minutes":1}}),
            json!({"when":{"kind":"daily","time":"25:00"}}),
            json!({"when":{"kind":"daily","time":"09:00","days":[0]}}),
            json!({"when":{"kind":"daily","time":"09:00","zone":"Mars/Base"}}),
        ] {
            assert!(next(&bad, 0).is_err())
        }
    }
}
