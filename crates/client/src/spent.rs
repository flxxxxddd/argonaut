//! What was used, as it is told and compared: short numbers, days in groups, and books.
use argonaut_protocol::{Spending, Spent};

/// 950, 12.9K, 4.2M, 1.3B
pub fn short(n: f64) -> String {
    let (v, unit) = match n.abs() {
        x if x >= 999.5e6 => (n / 1e9, "B"),
        x if x >= 999.5e3 => (n / 1e6, "M"),
        x if x >= 9_999.5 => (n / 1e3, "K"),
        _ => return grouped(n.round() as u64),
    };
    let t = if v.abs() >= 99.95 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    };
    format!("{}{unit}", t.strip_suffix(".0").unwrap_or(&t))
}
/// 3 412
pub fn grouped(n: u64) -> String {
    let t = n.to_string();
    let mut out = String::new();
    for (i, c) in t.chars().enumerate() {
        if i > 0 && (t.len() - i).is_multiple_of(3) {
            // it does not break there
            out.push('\u{2009}')
        }
        out.push(c)
    }
    out
}
/// `$12.40`, or the name of the currency after it
pub fn money(n: f64, currency: &str) -> String {
    let t = match n {
        n if n >= 1000. => grouped(n.round() as u64),
        n if n >= 0.995 || n <= 0. => format!("{n:.2}"),
        n if n >= 0.095 => format!("{n:.2}"),
        n => format!("{n:.3}"),
    };
    match currency {
        "USD" => format!("${t}"),
        "EUR" => format!("€{t}"),
        "GBP" => format!("£{t}"),
        other => format!("{t} {}", other.to_lowercase()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Measure {
    #[default]
    Tokens,
    Money,
    Answers,
    Lines,
}
impl Measure {
    pub const ALL: [(&'static str, &'static str); 4] = [
        ("tokens", "tokens"),
        ("money", "money"),
        ("answers", "answers"),
        ("lines", "lines"),
    ];
    pub fn named(name: &str) -> Self {
        match name {
            "money" => Measure::Money,
            "answers" => Measure::Answers,
            "lines" => Measure::Lines,
            _ => Measure::Tokens,
        }
    }
    pub fn name(self) -> &'static str {
        Self::ALL[self as usize].0
    }
    pub fn of(self, u: &Spent) -> f64 {
        match self {
            Measure::Tokens => (u.input + u.output) as f64,
            Measure::Money => u.cost,
            Measure::Answers => u.answers as f64,
            Measure::Lines => (u.added + u.removed) as f64,
        }
    }
    pub fn say(self, n: f64, currency: &str) -> String {
        match self {
            Measure::Money => money(n, currency),
            Measure::Tokens => format!("{} tokens", short(n)),
            Measure::Answers if n == 1. => "1 answer".into(),
            Measure::Answers => format!("{} answers", short(n)),
            Measure::Lines if n == 1. => "1 line".into(),
            Measure::Lines => format!("{} lines", short(n)),
        }
    }
}

/// A day as a number, to count with. `2026-12-31`
pub fn number(day: &str) -> Option<i64> {
    let mut parts = day.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    // days since 1970, by the civil calendar
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// The year, month and day of a number.
pub fn date(n: i64) -> (i64, usize, i64) {
    let z = n + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m as usize, doy - (153 * mp + 2) / 5 + 1)
}
pub fn month(m: usize) -> &'static str {
    MONTHS[(m + 11) % 12]
}
/// `3 mar`
pub fn told(n: i64) -> String {
    let (_, m, d) = date(n);
    format!("{d} {}", month(m))
}
/// 0 is a monday
pub fn weekday(n: i64) -> usize {
    (n + 3).rem_euclid(7) as usize
}

/// Some days that one bar stands for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bar {
    pub from: i64,
    pub to: i64,
    /// by the model, in the order that was asked for, and the rest at the end
    pub parts: Vec<f64>,
}
impl Bar {
    pub fn sum(&self) -> f64 {
        self.parts.iter().sum()
    }
    pub fn told(&self) -> String {
        if self.from == self.to {
            return told(self.from);
        }
        let ((_, m, d), (_, n, _)) = (date(self.from), date(self.to));
        if m == n {
            format!("{d} – {}", told(self.to))
        } else {
            format!("{} – {}", told(self.from), told(self.to))
        }
    }
}
/// The days from `first` on as bars, no more than can be told apart: days, then weeks, then months.
pub fn bars(s: &Spending, first: i64, by: Measure, models: &[&str]) -> Vec<Bar> {
    let Some(today) = number(&s.today) else {
        return vec![];
    };
    let n = today - first + 1;
    let group = |d: i64| match n {
        ..=62 => (d, d),
        63..=420 => {
            let from = d - weekday(d) as i64;
            (from, from + 6)
        }
        _ => {
            let (_, _, day) = date(d);
            let from = d - day + 1;
            let next = date(from + 31);
            (from, from + 31 - next.2)
        }
    };
    let mut out: Vec<Bar> = vec![];
    for d in first..=today {
        let (from, to) = group(d);
        if out.last().is_none_or(|b| b.from != from.max(first)) {
            out.push(Bar {
                from: from.max(first),
                to: to.min(today),
                parts: vec![0.; models.len() + 1],
            })
        }
    }
    for day in &s.days {
        let Some(at) = number(&day.day).filter(|d| (first..=today).contains(d)) else {
            continue;
        };
        let Some(b) = out.iter_mut().find(|b| (b.from..=b.to).contains(&at)) else {
            continue;
        };
        // answers and lines are not counted by the model
        if !matches!(by, Measure::Tokens | Measure::Money) {
            b.parts[0] += by.of(day);
            continue;
        }
        for m in &day.models {
            let i = models
                .iter()
                .position(|x| **x == *m.model)
                .unwrap_or(models.len());
            b.parts[i] += match by {
                Measure::Money => m.cost,
                _ => m.tokens as f64,
            }
        }
    }
    out
}
/// Four steps of a colour for the days that have something, each for about as many days.
pub fn steps(mut all: Vec<f64>) -> [f64; 3] {
    all.retain(|n| *n > 0.);
    all.sort_by(f64::total_cmp);
    let at = |part: f64| {
        all.get(((all.len() as f64 * part) as usize).min(all.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    };
    [at(0.25), at(0.5), at(0.8)]
}
pub fn step(n: f64, steps: &[f64; 3]) -> usize {
    match n {
        n if n <= 0. => 0,
        n => 1 + steps.iter().filter(|s| n > **s).count(),
    }
}

/// Works and about how many words they have in English.
pub const BOOKS: [(&str, f64); 16] = [
    ("The Little Prince", 17e3),
    ("Animal Farm", 30e3),
    ("The Great Gatsby", 47e3),
    ("Harry Potter, the first one", 77e3),
    ("Nineteen Eighty-Four", 89e3),
    ("The Hobbit", 95e3),
    ("Crime and Punishment", 206e3),
    ("Anna Karenina", 350e3),
    ("The Lord of the Rings", 481e3),
    ("War and Peace", 587e3),
    ("the Bible", 783e3),
    ("all of Shakespeare", 884e3),
    ("all seven Harry Potters", 1.08e6),
    ("In Search of Lost Time", 1.27e6),
    ("the Encyclopædia Britannica", 44e6),
    ("the English Wikipedia", 4.9e9),
];
/// Three words are about four tokens.
pub const WORDS: f64 = 0.75;
/// The largest work that is in there at least once, and how often. Less than that is a part of the smallest.
pub fn book(tokens: f64) -> Option<(String, &'static str)> {
    let words = tokens * WORDS;
    if words < 1. {
        return None;
    }
    let (name, n) = BOOKS
        .iter()
        .rev()
        .find(|b| words >= b.1)
        .unwrap_or(&BOOKS[0]);
    let often = match words / n {
        part if part < 0.01 => "less than 1% of".into(),
        part if part < 1. => format!("{:.0}% of", (part * 100.).min(99.)),
        n => times(n),
    };
    Some((often, name))
}
/// `3.4 ×`, `12 ×`
pub fn times(n: f64) -> String {
    if n < 9.95 {
        let t = format!("{n:.1}");
        format!("{} ×", t.strip_suffix(".0").unwrap_or(&t))
    } else {
        format!("{} ×", short(n))
    }
}
/// What else so many written and read tokens are.
pub fn facts(read: f64, written: f64, lines: f64) -> Vec<String> {
    let words = written * WORDS;
    let mut out = vec![];
    let long = |minutes: f64| match minutes / 60. {
        h if h < 1. => format!("{minutes:.0} minutes"),
        h if h < 48. => format!("{h:.0} hours"),
        h if h < 24. * 60. => format!("{:.0} days", h / 24.),
        h => format!("{:.1} years", h / 24. / 365.),
    };
    if words > 2_000. {
        // a good typist, without a break
        out.push(format!(
            "typing what was written would take you {} without a break",
            long(words / 50.)
        ));
        out.push(format!("reading it aloud, {}", long(words / 150.)));
    }
    // 500 words on a page, two pages on a sheet, a tenth of a millimetre each
    let high = (read + written) * WORDS / 1000. / 10_000.;
    if high > 0.02 {
        let as_high = match high {
            h if h < 0.5 => "a stack of books".to_owned(),
            h if h < 3. => "a grown person".into(),
            h if h < 50. => "a house".into(),
            h if h < 330. => format!("{:.0}% of the Eiffel Tower", h / 3.3),
            h if h < 8_849. => format!("{} the Eiffel Tower", times(h / 330.)),
            h => format!("{} Mount Everest", times(h / 8_849.)),
        };
        let size = if high < 1. {
            format!("{:.0} cm", high * 100.)
        } else {
            format!("{} m", short(high))
        };
        out.push(format!("printed, all of it is {size} of paper: {as_high}"))
    }
    if lines > 200. {
        // the program of Apollo 11 for the computer on board and the one in the lander
        out.push(match lines / 145_000. {
            n if n < 1. => format!(
                "the changed lines are {:.0}% of the program that flew to the moon",
                (n * 100.).max(1.)
            ),
            n => format!(
                "the changed lines are {} the program that flew to the moon",
                times(n)
            ),
        })
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_protocol::Share;

    #[test]
    fn numbers_are_short() {
        let all = [0., 950., 9_999., 12_900., 999_600., 4.2e6, 128e6, 1.28e9];
        let all: Vec<_> = all.iter().map(|n| short(*n)).collect();
        assert_eq!(
            all,
            [
                "0",
                "950",
                "9\u{2009}999",
                "12.9K",
                "1M",
                "4.2M",
                "128M",
                "1.3B"
            ]
        );
        assert_eq!(grouped(1_234_567), "1\u{2009}234\u{2009}567");
        assert_eq!(money(12.4, "USD"), "$12.40");
        assert_eq!(money(0.0123, "EUR"), "€0.012");
        assert_eq!(money(3., "RUB"), "3.00 rub");
    }
    #[test]
    fn days_are_counted() {
        assert_eq!(number("1970-01-01"), Some(0));
        assert_eq!(number("2027-01-01"), Some(20_819));
        for n in [-800, 0, 59, 60, 11_016, 20_819, 20_878] {
            let (y, m, d) = date(n);
            assert_eq!(number(&format!("{y:04}-{m:02}-{d:02}")), Some(n))
        }
        assert_eq!((weekday(20_819), told(20_819)), (4, "1 jan".into()));
        assert_eq!(number("soon"), None);
    }
    fn spending() -> Spending {
        let day = |day: &str, a: u64, b: u64| Spent {
            day: day.into(),
            input: a + b,
            models: vec![
                Share {
                    model: "x/a".into(),
                    tokens: a,
                    cost: 1.,
                },
                Share {
                    model: "x/b".into(),
                    tokens: b,
                    cost: 0.,
                },
            ],
            ..Default::default()
        };
        Spending {
            today: "2027-01-01".into(),
            days: vec![
                day("2025-06-15", 7, 0),
                day("2026-12-30", 1, 2),
                day("2027-01-01", 3, 4),
            ],
            ..Default::default()
        }
    }
    #[test]
    fn the_days_become_bars() {
        let s = spending();
        let today = number(&s.today).unwrap();
        let b = bars(&s, today - 2, Measure::Tokens, &["x/b"]);
        assert_eq!(b.len(), 3);
        assert_eq!((&b[0].parts, &b[2].parts), (&vec![2., 1.], &vec![4., 3.]));
        assert_eq!(b[1].sum(), 0.);
        // weeks, and the first one is not whole
        let b = bars(&s, today - 99, Measure::Tokens, &[]);
        assert!(b.len() <= 16 && b[0].from == today - 99 && b.last().unwrap().sum() == 10.);
        // months
        let b = bars(&s, number("2025-06-15").unwrap(), Measure::Tokens, &[]);
        assert_eq!((b.len(), b[0].sum()), (20, 7.));
        assert_eq!(date(b[1].from), (2025, 7, 1));
        assert_eq!(date(b[1].to), (2025, 7, 31));
        assert_eq!(b[1].told(), "1 – 31 jul");
    }
    #[test]
    fn colours_go_by_what_is_usual() {
        let s = steps(vec![0., 1., 2., 3., 4., 100.]);
        let all: Vec<_> = [0., 1., 2., 3., 100.]
            .iter()
            .map(|n| step(*n, &s))
            .collect();
        assert_eq!(all[0], 0);
        assert!(all.is_sorted() && all[1] == 1 && all[4] >= 3, "{all:?}");
        assert_eq!(step(0., &steps(vec![])), 0);
    }
    #[test]
    fn it_is_compared_with_books() {
        assert!(BOOKS.is_sorted_by(|a, b| a.1 < b.1));
        let says = |n: f64| book(n).map(|(often, name)| format!("{often} {name}"));
        assert_eq!(says(0.), None);
        assert_eq!(says(100.).unwrap(), "less than 1% of The Little Prince");
        assert_eq!(says(2100.).unwrap(), "9% of The Little Prince");
        assert_eq!(says(22_660.).unwrap(), "99% of The Little Prince");
        assert_eq!(says(2e6).unwrap(), "1.2 × In Search of Lost Time");
        assert_eq!(times(12.3), "12 ×");
        assert!(facts(0., 0., 0.).is_empty());
        assert_eq!(facts(5e8, 1e7, 1e5).len(), 4);
    }
}
