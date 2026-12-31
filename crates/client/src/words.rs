//! Small pieces of text that several places say.
use argonaut_protocol::Cost;

/// `1h 2m 5s`
pub fn span(seconds: f64) -> String {
    let n = if seconds.is_finite() {
        seconds.max(0.) as u64
    } else {
        0
    };
    let mut out = vec![];
    if n >= 3600 {
        out.push(format!("{}h", n / 3600))
    }
    if n % 3600 >= 60 {
        out.push(format!("{}m", n / 60 % 60))
    }
    if n % 60 > 0 || n < 60 {
        out.push(format!("{}s", n % 60))
    }
    out.join(" ")
}
/// What requests have cost: two digits of cents, or the first digit that is not a zero.
pub fn price(cost: Option<&Cost>) -> String {
    let Some(n) = cost.and_then(|c| c.amount.as_ref()?.parse::<f64>().ok()) else {
        return String::new();
    };
    let shown = if n >= 0.1 {
        format!("{n:.2}")
    } else if n > 0. {
        let digits = (-n.log10().floor()) as usize;
        let rounded = format!("{n:.digits$}");
        // 0.0096 becomes 0.010, and then 0.01
        if rounded.ends_with("10") {
            rounded[..rounded.len() - 1].into()
        } else {
            rounded
        }
    } else {
        "0".into()
    };
    let currency = cost.map_or("", |c| &c.currency).to_lowercase();
    format!("{shown} {currency}").trim_end().into()
}
/// A line cut into words: quotes hold together, nothing else means anything.
pub fn split(line: &str) -> Vec<String> {
    let mut out = vec![];
    let (mut word, mut open, mut some) = (String::new(), None, false);
    for (i, c) in line.char_indices() {
        match open {
            Some(q) if c == q => open = None,
            Some(_) => word.push(c),
            None if matches!(c, '"' | '\'') && line[i + 1..].contains(c) => {
                open = Some(c);
                some = true
            }
            None if c.is_whitespace() => {
                if some {
                    out.push(std::mem::take(&mut word));
                    some = false
                }
            }
            None => {
                word.push(c);
                some = true
            }
        }
    }
    if some {
        out.push(word)
    }
    out
}
/// All of it in one line.
pub fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// `~/projects`, whoever it belongs to
pub fn tilde(path: &str) -> String {
    let home = ["/home/", "/Users/"]
        .iter()
        .find_map(|h| path.strip_prefix(h));
    match home {
        Some(rest) => match rest.split_once('/') {
            Some((_, rest)) => format!("~/{rest}"),
            None => "~".into(),
        },
        None => path.into(),
    }
}
/// `12 kb`
pub fn bytes(n: u64) -> String {
    match n {
        0..1000 => format!("{n} b"),
        1000..1_000_000 => format!("{} kb", n.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} mb", n as f64 / 1e6),
        _ => format!("{:.1} gb", n as f64 / 1e9),
    }
}
/// `950`, `12.3k`, `1.2m`
pub fn count(n: u64) -> String {
    let short = |v: f64, unit: &str| {
        let t = if v >= 100. {
            format!("{v:.0}")
        } else {
            format!("{v:.1}")
        };
        format!("{}{unit}", t.strip_suffix(".0").unwrap_or(&t))
    };
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => short(n as f64 / 1e3, "k"),
        _ => short(n as f64 / 1e6, "m"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times() {
        for (n, t) in [
            (0., "0s"),
            (59.9, "59s"),
            (60., "1m"),
            (3600., "1h"),
            (3725., "1h 2m 5s"),
            (f64::NAN, "0s"),
            (-4., "0s"),
        ] {
            assert_eq!(span(n), t)
        }
    }
    #[test]
    fn prices() {
        let of = |a: &str| {
            price(Some(&Cost {
                currency: "EUR".into(),
                amount: Some(a.into()),
                ..Default::default()
            }))
        };
        assert_eq!(of("1.236"), "1.24 eur");
        assert_eq!(of("0.0001"), "0.0001 eur");
        assert_eq!(of("0.0123"), "0.01 eur");
        assert_eq!(of("0.0096"), "0.01 eur");
        assert_eq!(of("0"), "0 eur");
        assert_eq!(of("?"), "");
        assert_eq!(price(None), "");
    }
    #[test]
    fn quotes_hold_together() {
        assert_eq!(split(r#"a "b c" d'e f'g"#), ["a", "b c", "de fg"]);
        assert_eq!(split(r#"echo "" x"#), ["echo", "", "x"]);
        assert_eq!(split("it's fine"), ["it's", "fine"]);
        assert!(split("  ").is_empty());
    }
    #[test]
    fn sizes() {
        assert_eq!(
            [count(999), count(1000), count(12_340)],
            ["999", "1k", "12.3k"]
        );
        assert_eq!([count(200_000), count(1_250_000)], ["200k", "1.2m"]);
        assert_eq!([bytes(12), bytes(1200)], ["12 b", "2 kb"]);
    }
}
