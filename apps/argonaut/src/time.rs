//! When something was, in the words of the computer it is read on.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the clock says in a picture: a film is drawn slower than it runs.
#[cfg(feature = "shots")]
static HELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[cfg(feature = "shots")]
pub fn hold(ms: u64) {
    HELD.store(ms, std::sync::atomic::Ordering::Relaxed)
}

/// Milliseconds since 1970.
pub fn now() -> u64 {
    #[cfg(feature = "shots")]
    if let ms @ 1.. = HELD.load(std::sync::atomic::Ordering::Relaxed) {
        return ms;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as u64
}

fn zoned(ms: u64) -> Option<jiff::ZonedDateTime> {
    let t = jiff::Timestamp::from_millisecond(ms as i64).ok()?;
    Some(t.to_zoned_datetime(jiff::tz::TimeZone::system()))
}
/// `14:05`
pub fn clock(ms: u64) -> String {
    zoned(ms).map_or_else(String::new, |t| t.strftime("%H:%M").to_string())
}
/// `today, 14:05` or `3 march, 14:05`
pub fn when(ms: u64) -> String {
    let (Some(t), Some(today)) = (zoned(ms), zoned(now())) else {
        return String::new();
    };
    let days = days(&t, &today);
    let day = match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        -1 => "tomorrow".into(),
        _ if t.year() == today.year() => t.strftime("%-d %B").to_string().to_lowercase(),
        _ => t.strftime("%-d %B %Y").to_string().to_lowercase(),
    };
    format!("{day}, {}", clock(ms))
}
/// `just now`, `5 min ago`, `2 d ago`
pub fn ago(ms: u64) -> String {
    match now().saturating_sub(ms) / 60_000 {
        ..2 => "just now".into(),
        m @ ..60 => format!("{m} min ago"),
        m @ ..1440 => format!("{} h ago", m / 60),
        m => format!("{} d ago", m / 1440),
    }
}
fn days(t: &jiff::ZonedDateTime, today: &jiff::ZonedDateTime) -> i32 {
    t.date()
        .until(today.date())
        .map_or(i32::MAX, |s| s.get_days())
}
/// The head a chat stands under.
pub fn head(ms: u64) -> String {
    let (Some(t), Some(today)) = (zoned(ms), zoned(now())) else {
        return String::new();
    };
    match days(&t, &today) {
        ..=0 => "today".into(),
        1 => "yesterday".into(),
        2..=7 => "previous 7 days".into(),
        8..=30 => "previous 30 days".into(),
        _ if t.year() == today.year() => t.strftime("%B").to_string(),
        _ => t.strftime("%B %Y").to_string(),
    }
}
pub fn hour() -> i8 {
    zoned(now()).map_or(12, |t| t.hour())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_chat_stands_under_its_day() {
        const DAY: u64 = 86_400_000;
        let now = now();
        assert_eq!(head(now), "today");
        assert_eq!(head(now - DAY), "yesterday");
        assert_eq!(head(now - 5 * DAY), "previous 7 days");
        assert_eq!(head(now - 20 * DAY), "previous 30 days");
        assert!(when(now).starts_with("today, "));
        assert_eq!(ago(now - 3 * DAY), "3 d ago");
        assert_eq!(ago(now + DAY), "just now");
        assert!(head(1_000_000_000_000).ends_with("2001"));
    }
}
