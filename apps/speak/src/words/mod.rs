//! What is written is not what is said. A voice reads words well and guesses at all the rest, so numbers, paths, names
//! of code and signs become words before. Russian and English have their own; for others only what nobody says goes.
mod en;
mod ru;

use ru::{Case, Kind};

/// Text that can be said, or nothing when there is nothing to say in it.
pub fn said(text: &str, lang: &str) -> String {
    let t = Tongue::of(lang);
    let text = tidy(text, t);
    let all: Vec<&str> = text.split_whitespace().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < all.len() {
        let (lead, core, tail) = cut(all[i]);
        let beside = Beside {
            before: i.checked_sub(1).map_or("", |i| all[i]),
            // what follows after a comma is about something else
            next: if tail.is_empty() {
                all.get(i + 1).copied().unwrap_or_default()
            } else {
                ""
            },
            ends: i + 2 == all.len(),
        };
        let (word, took) = match t {
            Tongue::Other => (None, false),
            _ => number(core, &beside, t).map_or((None, false), |(w, took)| (Some(w), took)),
        };
        let word = word.unwrap_or_else(|| name(core, &beside, t));
        // the unit that was said with it has the end of the sentence
        let tail = if took {
            i += 1;
            cut(all[i]).2
        } else {
            tail
        };
        i += 1;
        // a dot with a small letter after it belongs to a short word
        let goes_on = all
            .get(i)
            .is_some_and(|w| w.starts_with(|c: char| c.is_lowercase()));
        let tail = if goes_on && tail == "." { "" } else { tail };
        put(&mut out, lead, &word, tail)
    }
    let out = out.trim().trim_end_matches([',', '-', ' ']).to_owned();
    if !out.contains(char::is_alphanumeric) {
        return String::new();
    }
    match out.chars().next_back() {
        Some('.' | '!' | '?' | '…' | '。' | '！' | '？') => out,
        Some(':' | ';') => out[..out.len() - 1].to_owned() + ".",
        _ => out + ".",
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tongue {
    Ru,
    En,
    Other,
}
impl Tongue {
    fn of(lang: &str) -> Self {
        match lang {
            "ru" => Self::Ru,
            "en" => Self::En,
            _ => Self::Other,
        }
    }
    fn pick(self, ru: &'static str, en: &'static str, other: &'static str) -> &'static str {
        match self {
            Self::Ru => ru,
            Self::En => en,
            Self::Other => other,
        }
    }
}
struct Beside<'a> {
    before: &'a str,
    next: &'a str,
    /// nothing comes after the next one
    ends: bool,
}

/// Signs that nobody says go, and the many kinds of one sign become that one.
fn tidy(text: &str, t: Tongue) -> String {
    let mut out = String::with_capacity(text.len());
    let text = text.replace("()", "");
    let all: Vec<char> = text.chars().collect();
    for (i, c) in all.iter().enumerate() {
        match c {
            ' ' if t == Tongue::Ru && parts_number(&all, i) => {}
            '\u{a0}' | '\u{202f}' | '\u{2009}' if parts_number(&all, i) => {}
            '«' | '»' | '“' | '”' | '„' | '`' => out.push('"'),
            '’' | '‘' | '´' => out.push('\''),
            '–' | '—' | '−' | '‑' => out.push('-'),
            '→' | '⇒' | '➜' => out.push_str(" -> "),
            '•' | '·' | '|' => out.push_str(" , "),
            '…' => out.push('.'),
            c if c.is_alphanumeric() || c.is_whitespace() => out.push(*c),
            // marks on the letter before
            '\u{300}'..='\u{36f}' => out.push(*c),
            '≈' | '≤' | '≥' | '≠' | '×' | '°' | '№' | '€' | '£' | '₽' => {
                out.push(*c)
            }
            '、' | '。' | '，' | '！' | '？' => out.push(*c),
            c if c.is_ascii_punctuation() => out.push(*c),
            _ => out.push(' '),
        }
    }
    out
}
/// The space in the middle of a large number: `1 234 567`.
fn parts_number(all: &[char], i: usize) -> bool {
    let run = |mut of: Box<dyn Iterator<Item = &char> + '_>| {
        let n = of.by_ref().take_while(|c| c.is_ascii_digit()).count();
        (1..=3).contains(&n).then_some(n)
    };
    let before = run(Box::new(all[..i].iter().rev()));
    before.is_some()
        && run(Box::new(all[i + 1..].iter())) == Some(3)
        && all.get(i.wrapping_sub(4)) != Some(&',')
}
/// What stands around a word: brackets and quotes before it, and how the sentence goes on after it.
fn cut(word: &str) -> (bool, &str, &str) {
    let from = word.trim_start_matches(['(', '[', '{', '"', '\'']);
    let lead = word.starts_with(['(', '[']);
    let end = |c: char| {
        matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\''
        )
    };
    let core = from.trim_end_matches(end);
    (lead, core, &from[core.len()..])
}
fn put(out: &mut String, lead: bool, word: &str, tail: &str) {
    let comma = |out: &mut String| {
        if out.ends_with(char::is_alphanumeric) {
            out.push(',')
        }
    };
    if lead {
        comma(out)
    }
    let word = word.trim();
    if !word.is_empty() {
        if !out.is_empty() && !word.starts_with(',') {
            out.push(' ')
        }
        out.push_str(word)
    }
    // the strongest sign of what stands there
    let strong = tail.chars().find(|c| matches!(c, '!' | '?'));
    let strong = strong.or_else(|| tail.chars().rfind(|c| matches!(c, '.' | ':' | ';')));
    let sign = strong.or_else(|| tail.contains([',', ')', ']']).then_some(','));
    if let Some(s) = sign
        && out.ends_with(|c: char| c.is_alphanumeric() || !c.is_ascii())
    {
        out.push(s)
    }
}

// ── numbers ──

#[derive(Debug, PartialEq)]
enum Num<'a> {
    Whole(u64),
    /// what stands after the point, and that point
    Part(u64, &'a str, char),
    Version(Vec<&'a str>),
    /// too long for a number, or it begins with a zero
    Digits(&'a str),
}
/// The number at the beginning, and what follows right after it.
fn parsed(s: &str, t: Tongue) -> Option<(Num<'_>, &str)> {
    let digits = |s: &str| s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let n = digits(s);
    if n == 0 {
        return None;
    }
    // `1,234,567`, and in English `1,234` as well
    let mut end = n;
    while n <= 3 && s[end..].starts_with(',') && digits(&s[end + 1..]) == 3 {
        end += 4
    }
    if end > n + 4 || end > n && t == Tongue::En {
        let whole = s[..end].replace(',', "").parse().ok()?;
        return Some((Num::Whole(whole), &s[end..]));
    }
    let mut parts = vec![&s[..n]];
    let mut rest = &s[n..];
    let point = rest.chars().next().unwrap_or(' ');
    while rest.starts_with(point) && matches!(point, '.' | ',') {
        let n = digits(&rest[1..]);
        if n == 0 || point == ',' && parts.len() > 1 {
            break;
        }
        parts.push(&rest[1..=n]);
        rest = &rest[n + 1..]
    }
    let whole = parts[0].parse::<u64>().ok();
    let odd = parts[0].len() > 1 && parts[0].starts_with('0') || parts[0].len() > 15;
    let num = match (parts.len(), whole) {
        (1, Some(n)) if !odd => Num::Whole(n),
        (1, _) => Num::Digits(parts[0]),
        (2, Some(n)) if !odd => Num::Part(n, parts[1], point),
        _ => Num::Version(parts),
    };
    Some((num, rest))
}

struct Unit {
    signs: &'static [&'static str],
    ru: [&'static str; 3],
    she: bool,
    en: [&'static str; 2],
}
#[rustfmt::skip]
const UNITS: &[Unit] = &[
    Unit { signs: &["%"], ru: ["процент", "процента", "процентов"], she: false, en: ["percent", "percent"] },
    Unit { signs: &["$", "USD"], ru: ["доллар", "доллара", "долларов"], she: false, en: ["dollar", "dollars"] },
    Unit { signs: &["€", "EUR"], ru: ["евро", "евро", "евро"], she: false, en: ["euro", "euros"] },
    Unit { signs: &["£"], ru: ["фунт", "фунта", "фунтов"], she: false, en: ["pound", "pounds"] },
    Unit { signs: &["₽", "руб", "RUB"], ru: ["рубль", "рубля", "рублей"], she: false, en: ["ruble", "rubles"] },
    Unit { signs: &["KB", "kB", "kb", "KiB", "КБ", "Кб", "кб"], ru: ["килобайт", "килобайта", "килобайт"], she: false, en: ["kilobyte", "kilobytes"] },
    Unit { signs: &["MB", "mb", "MiB", "МБ", "Мб", "мб"], ru: ["мегабайт", "мегабайта", "мегабайт"], she: false, en: ["megabyte", "megabytes"] },
    Unit { signs: &["GB", "gb", "GiB", "ГБ", "Гб", "гб"], ru: ["гигабайт", "гигабайта", "гигабайт"], she: false, en: ["gigabyte", "gigabytes"] },
    Unit { signs: &["TB", "TiB", "ТБ", "Тб"], ru: ["терабайт", "терабайта", "терабайт"], she: false, en: ["terabyte", "terabytes"] },
    Unit { signs: &["ms", "мс"], ru: ["миллисекунда", "миллисекунды", "миллисекунд"], she: true, en: ["millisecond", "milliseconds"] },
    Unit { signs: &["s", "sec", "сек"], ru: ["секунда", "секунды", "секунд"], she: true, en: ["second", "seconds"] },
    Unit { signs: &["min", "мин"], ru: ["минута", "минуты", "минут"], she: true, en: ["minute", "minutes"] },
    Unit { signs: &["h", "ч"], ru: ["час", "часа", "часов"], she: false, en: ["hour", "hours"] },
    Unit { signs: &["Hz", "Гц"], ru: ["герц", "герца", "герц"], she: false, en: ["hertz", "hertz"] },
    Unit { signs: &["MHz", "МГц"], ru: ["мегагерц", "мегагерца", "мегагерц"], she: false, en: ["megahertz", "megahertz"] },
    Unit { signs: &["GHz", "ГГц"], ru: ["гигагерц", "гигагерца", "гигагерц"], she: false, en: ["gigahertz", "gigahertz"] },
    Unit { signs: &["px"], ru: ["пиксель", "пикселя", "пикселей"], she: false, en: ["pixel", "pixels"] },
    Unit { signs: &["°", "°C"], ru: ["градус", "градуса", "градусов"], she: false, en: ["degree", "degrees"] },
    Unit { signs: &["km", "км"], ru: ["километр", "километра", "километров"], she: false, en: ["kilometer", "kilometers"] },
    Unit { signs: &["cm", "см"], ru: ["сантиметр", "сантиметра", "сантиметров"], she: false, en: ["centimeter", "centimeters"] },
    Unit { signs: &["mm", "мм"], ru: ["миллиметр", "миллиметра", "миллиметров"], she: false, en: ["millimeter", "millimeters"] },
    Unit { signs: &["kg", "кг"], ru: ["килограмм", "килограмма", "килограммов"], she: false, en: ["kilogram", "kilograms"] },
    Unit { signs: &["fps"], ru: ["кадр в секунду", "кадра в секунду", "кадров в секунду"], she: false, en: ["frame per second", "frames per second"] },
    Unit { signs: &["x", "×"], ru: ["раз", "раза", "раз"], she: false, en: ["time", "times"] },
];
/// Only right after the number, they are words otherwise.
const CLOSE: &[Unit] = &[
    Unit {
        signs: &["k", "K", "к"],
        ru: ["тысяча", "тысячи", "тысяч"],
        she: true,
        en: ["thousand", "thousand"],
    },
    Unit {
        signs: &["M"],
        ru: ["миллион", "миллиона", "миллионов"],
        she: false,
        en: ["million", "million"],
    },
    Unit {
        signs: &["с"],
        ru: ["секунда", "секунды", "секунд"],
        she: true,
        en: ["second", "seconds"],
    },
];
fn unit(sign: &str, close: bool) -> Option<&'static Unit> {
    let has = |u: &&Unit| u.signs.contains(&sign);
    let more = CLOSE.iter().find(has).filter(|_| close);
    UNITS.iter().find(has).or(more)
}
fn months(t: Tongue) -> &'static [&'static str; 12] {
    match t {
        Tongue::Ru => &ru::MONTHS,
        _ => &en::MONTHS,
    }
}
fn one_by_one(digits: &str, t: Tongue) -> String {
    let all = digits.bytes().map(|b| plain(u64::from(b - b'0'), t));
    all.collect::<Vec<_>>().join(" ")
}
fn plain(n: u64, t: Tongue) -> String {
    match t {
        Tongue::Ru => ru::number(n, Case::Plain, Kind::He),
        _ => en::number(n),
    }
}
/// A number in the middle of a name or a version. A zero before it is said too.
fn figure(digits: &str, t: Tongue) -> String {
    match digits.parse::<u64>() {
        Ok(n) if digits.len() <= 9 && !(digits.len() > 1 && digits.starts_with('0')) => plain(n, t),
        _ => one_by_one(digits, t),
    }
}
/// What begins with a number. True when the next word was its unit, and is said with it.
fn number(core: &str, b: &Beside, t: Tongue) -> Option<(String, bool)> {
    let (sign, rest) = match core.chars().next()? {
        '~' | '≈' => (
            t.pick("около", "about", ""),
            &core[core.chars().next()?.len_utf8()..],
        ),
        '#' | '№' => (
            t.pick("номер", "number", ""),
            &core[core.chars().next()?.len_utf8()..],
        ),
        '+' => (t.pick("плюс", "plus", ""), &core[1..]),
        '-' => (t.pick("минус", "minus", ""), &core[1..]),
        'v' | 'V' => (t.pick("версия", "version", ""), &core[1..]),
        _ => ("", core),
    };
    let coin = rest.chars().next().filter(|c| "$€£₽".contains(*c));
    let coin = coin.map(|c| rest.split_at(c.len_utf8()));
    let (num, after) = parsed(coin.map_or(rest, |c| c.1), t)?;
    let with = |s: String| {
        // what is said twice in a row is said once
        let twice = b
            .before
            .to_lowercase()
            .starts_with(&sign.chars().take(5).collect::<String>());
        Some((
            match sign {
                "" => s,
                _ if twice => s,
                _ => format!("{sign} {s}"),
            },
            false,
        ))
    };
    if let Some(s) = special(&num, after, rest, b, t) {
        // `2026 г.` is said whole
        let took = s.ends_with("году") || s.ends_with("года") && cut(b.next).1 == "г";
        return with(s).map(|(s, _)| (s, took));
    }
    // the unit: before it, right after it, or the next word
    let next = cut(b.next).1;
    let (by, took) = match coin {
        Some((c, _)) => (unit(c, true), false),
        None if after.is_empty() => {
            // `до 5 с, потом` and `до 5 с`, but not `5 с половиной`
            let by = unit(next, next == "с" && (b.ends || !cut(b.next).2.is_empty()));
            // `5 x` is a name of something
            let by = by.filter(|_| !matches!(next, "x" | "h"));
            (by, by.is_some())
        }
        None => (Some(unit(after, true)?), false),
    };
    let sign_ru = if sign == "около" {
        Case::Of
    } else {
        Case::Plain
    };
    let said = match (&num, t) {
        (Num::Whole(n), Tongue::Ru) => {
            let case = match ru::case(b.before, if by.is_some() { "" } else { b.next }) {
                Case::Plain => sign_ru,
                c => c,
            };
            let kind = match by {
                Some(u) if u.she => Kind::She,
                Some(_) => Kind::He,
                None => ru::kind(*n, b.next),
            };
            let said = ru::number(*n, case, kind);
            match by {
                Some(u) if case == Case::Plain => format!("{said} {}", ru::one_few_many(*n, u.ru)),
                Some(u) => {
                    let one = n % 10 == 1 && n % 100 != 11;
                    format!("{said} {}", u.ru[if one { 1 } else { 2 }])
                }
                None => said,
            }
        }
        (Num::Whole(n), _) => {
            let year = by.is_none() && (1900..2100).contains(n) && rest.len() == 4;
            let said = if year { en::year(*n) } else { en::number(*n) };
            match by {
                Some(u) => format!("{said} {}", u.en[usize::from(*n != 1)]),
                None => said,
            }
        }
        (Num::Part(n, digits, point), Tongue::Ru) => {
            let named = b.before.ends_with(|c: char| c.is_ascii_alphanumeric())
                || b.before.to_lowercase().starts_with("верси");
            if *point == '.' && by.is_none() && named || digits.len() > 3 {
                format!("{} точка {}", plain(*n, t), figure(digits, t))
            } else {
                let said = ru::part(*n, digits);
                by.map_or(said.clone(), |u| format!("{said} {}", u.ru[1]))
            }
        }
        (Num::Part(n, digits, _), _) => {
            let digits = if b.before.to_lowercase().starts_with("version") {
                figure(digits, t)
            } else {
                one_by_one(digits, t)
            };
            let said = format!("{} point {digits}", plain(*n, t));
            by.map_or(said.clone(), |u| format!("{said} {}", u.en[1]))
        }
        (Num::Version(all), _) => {
            let all: Vec<_> = all.iter().map(|d| figure(d, t)).collect();
            all.join(t.pick(" точка ", " point ", " "))
        }
        (Num::Digits(d), _) => one_by_one(d, t),
    };
    with(said).map(|(s, _)| (s, took))
}
/// Dates, times, what is how much of what, and the first and the second.
fn special(num: &Num, after: &str, all: &str, b: &Beside, t: Tongue) -> Option<String> {
    let whole = |s: &str| {
        let fits = !s.is_empty() && s.len() < 16 && s.bytes().all(|b| b.is_ascii_digit());
        fits.then(|| s.parse::<u64>().ok()).flatten()
    };
    let next = cut(b.next).1;
    let many: Vec<&str> = all.split('-').collect();
    if let [y, m, d] = many[..]
        && y.len() == 4
        && let (Some(y), Some(m @ 1..=12), Some(d @ 1..=31)) = (whole(y), whole(m), whole(d))
    {
        let month = months(t)[m as usize - 1];
        return Some(match t {
            Tongue::Ru => format!("{} {month} {} года", ru::nth(d, "ого"), ru::nth(y, "ого")),
            _ => format!("{month} {}, {}", en::nth(d), en::year(y)),
        });
    }
    let parts: Vec<&str> = all.split(':').collect();
    if let [h, m] | [h, m, _] = parts[..]
        && m.len() == 2
        && let (Some(h), Some(_)) = (whole(h), whole(m))
    {
        let m = match m.strip_prefix('0') {
            Some(d) => format!("{} {}", plain(0, t), plain(whole(d)?, t)),
            None => plain(whole(m)?, t),
        };
        return Some(format!("{} {m}", plain(h, t)));
    }
    if let Some((a, z)) = all.split_once('/')
        && let (Some(a), Some(z)) = (whole(a), whole(z))
    {
        return Some(match t {
            Tongue::Ru => format!("{} из {}", plain(a, t), ru::number(z, Case::Of, Kind::He)),
            _ => format!("{} of {}", plain(a, t), plain(z, t)),
        });
    }
    let Num::Whole(n) = *num else { return None };
    if let Some(z) = after.strip_prefix('-').and_then(whole) {
        return Some(format!("{} - {}", plain(n, t), plain(z, t)));
    }
    let month = |w: &str| {
        months(t)
            .iter()
            .any(|m| m.eq_ignore_ascii_case(w) || *m == w.to_lowercase())
    };
    match t {
        Tongue::Ru => {
            if let Some(end) = after.strip_prefix('-') {
                let end = match end {
                    "й" | "ый" | "ой" | "ий" => "ый",
                    "я" | "ая" => "ая",
                    "е" | "ое" => "ое",
                    "го" | "ого" => "ого",
                    "му" | "ому" => "ому",
                    "м" | "ом" => "ом",
                    "х" if n < 5 => return Some(ru::number(n, Case::Of, Kind::He)),
                    "х" | "ых" => "ых",
                    _ => return None,
                };
                return Some(ru::nth(n, end));
            }
            if !after.is_empty() {
                return None;
            }
            let year = (1000..2200).contains(&n) && next == "г";
            if year {
                let inside = matches!(&*b.before.to_lowercase(), "в" | "во");
                let (end, word) = if inside {
                    ("ом", "году")
                } else {
                    ("ого", "года")
                };
                return Some(format!("{} {word}", ru::nth(n, end)));
            }
            let end = match next {
                "год" => "ый",
                "года" => "ого",
                "году" => "ом",
                _ if n <= 31 && month(next) => "ого",
                _ => return None,
            };
            Some(ru::nth(n, end))
        }
        _ => {
            let day = n <= 31 && (month(next) || month(cut(b.before).1));
            (matches!(after, "st" | "nd" | "rd" | "th") || after.is_empty() && day)
                .then(|| en::nth(n))
        }
    }
}

// ── names and signs ──

const KEYS: [(&str, &str, &str); 5] = [
    ("ctrl", "контрол", "control"),
    ("cmd", "команд", "command"),
    ("esc", "эскейп", "escape"),
    ("del", "делит", "delete"),
    ("alt", "альт", "alt"),
];
const DOMAINS: [&str; 14] = [
    "com", "org", "net", "io", "dev", "ru", "app", "ai", "cloud", "me", "co", "uk", "de", "eu",
];
#[rustfmt::skip]
const SHORT: [(&str, &str); 15] = [
    ("т.е", "то есть"), ("т.к", "так как"), ("т.д", "так далее"), ("т.п", "тому подобное"), ("т.ч", "том числе"),
    ("напр", "например"), ("см", "смотри"), ("e.g", "for example"), ("i.e", "that is"), ("etc", "et cetera"),
    ("vs", "versus"), ("approx", "approximately"), ("async", "a sync"), ("stdin", "standard in"),
    ("stdout", "standard out"),
];
fn name(core: &str, b: &Beside, t: Tongue) -> String {
    if !core.contains(char::is_alphanumeric) {
        return sign(core, b, t).into();
    }
    let dot = t.pick(" точка ", " dot ", " ");
    let low = core.to_lowercase();
    if let Some((_, full)) = SHORT.iter().find(|s| s.0 == low) {
        // the short ones of one language are words in another
        let latin = full.is_ascii();
        if latin == (t != Tongue::Ru) && t != Tongue::Other {
            return (*full).into();
        }
    }
    // where a link goes to is enough
    let web = ["https://", "http://", "www."]
        .iter()
        .any(|p| low.starts_with(p));
    if web {
        let host = low.split("://").last().unwrap_or_default();
        let host = host.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host
            .trim_start_matches("www.")
            .split(':')
            .next()
            .unwrap_or_default();
        return letters(&host.replace('.', dot), t);
    }
    if let Some((who, at)) = core
        .split_once('@')
        .filter(|(w, a)| !w.is_empty() && a.contains('.'))
    {
        let at = at.replace('.', dot);
        return letters(
            &format!(
                "{} {} {at}",
                who.replace('.', dot),
                t.pick("собака", "at", " ")
            ),
            t,
        );
    }
    // it is seen on the screen, and nobody can keep it in mind
    let hash = (7..=64).contains(&core.len())
        && core.bytes().all(|b| b.is_ascii_hexdigit())
        && core.bytes().any(|b| b.is_ascii_digit())
        && core.bytes().any(|b| b.is_ascii_lowercase());
    if hash {
        return String::new();
    }
    if core.contains(['/', '\\']) {
        let all: Vec<&str> = core.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
        let last = all.last().copied().unwrap_or_default();
        let file = last.contains('.') || core.starts_with(['/', '~', '.', '\\']);
        if file || all.len() > 2 {
            return file_name(last, t);
        }
        return letters(&all.join(" "), t);
    }
    let parts: Vec<&str> = core.split('+').filter(|p| !p.is_empty()).collect();
    if core.ends_with("++") {
        let plus = t.pick("плюс плюс", "plus plus", "");
        return format!("{} {plus}", letters(core.trim_end_matches('+'), t));
    }
    if parts.len() > 1 {
        let all: Vec<_> = parts.iter().map(|p| letters(p, t)).collect();
        return all.join(", ");
    }
    file_name(core, t)
}
/// `small.rs:42`, `example.com`, `Node.js`, `read_config`.
fn file_name(core: &str, t: Tongue) -> String {
    let (core, line) = match core.split_once(':') {
        Some((a, z)) if !z.is_empty() && z.bytes().all(|b| b.is_ascii_digit() || b == b':') => {
            (a, z)
        }
        _ => (core, ""),
    };
    let mut out = match core.trim_start_matches('.').rsplit_once('.') {
        Some((before, end)) if !before.is_empty() && DOMAINS.contains(&end) => {
            letters(&core.replace('.', t.pick(" точка ", " dot ", " ")), t)
        }
        Some((before, end)) if !before.is_empty() && end.len() < 6 && end.is_ascii() => {
            format!("{} {}", letters(before, t), letters(&end.to_uppercase(), t))
        }
        _ => letters(core, t),
    };
    for n in line.split(':').filter(|n| !n.is_empty()) {
        out += &format!(", {}", figure(n, t))
    }
    out
}
/// A name of code as its words: `readConfig`, `read_config`, `a::b`, `--flag`. Figures in it are words too.
fn letters(name: &str, t: Tongue) -> String {
    let mut out = String::new();
    let all: Vec<char> = name.chars().collect();
    let latin = name.is_ascii();
    let mut i = 0;
    // where the word of it began that is going on
    let mut begun = 0;
    while i < all.len() {
        let c = all[i];
        if c.is_ascii_digit() && t != Tongue::Other {
            let n = all[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            let digits: String = all[i..i + n].iter().collect();
            if out.ends_with(char::is_alphabetic) {
                out.push(' ')
            }
            out += &figure(&digits, t);
            i += n;
            begun = i;
            if all.get(i).is_some_and(|c| c.is_alphabetic()) {
                out.push(' ')
            }
            continue;
        }
        let kept = c.is_alphanumeric()
            || ('\u{300}'..='\u{36f}').contains(&c)
            || matches!(c, '\'' | '。' | '，' | '！' | '？' | '、')
            || c == '-' && !latin && i > 0;
        if !kept {
            if !out.ends_with(' ') {
                out.push(' ')
            }
            begun = i + 1
        } else {
            let turns = c.is_uppercase() && i > 0 && all[i - 1].is_lowercase();
            let more = all.get(i + 1).is_some_and(|c| c.is_alphabetic());
            if turns && more && i - begun >= 3 {
                out.push(' ');
                begun = i
            }
            out.push(c)
        }
        i += 1
    }
    let out = out.trim();
    let low = out.to_lowercase();
    match KEYS.iter().find(|k| k.0 == low) {
        Some((_, ru, en)) => t.pick(ru, en, "").to_owned(),
        None => out.split_whitespace().collect::<Vec<_>>().join(" "),
    }
}
fn sign(core: &str, b: &Beside, t: Tongue) -> &'static str {
    let key = |w: &str| {
        let w = cut(w).1.to_lowercase();
        w.len() == 1
            || matches!(&*w, "shift" | "enter" | "tab" | "super")
            || KEYS.iter().any(|k| k.0 == w)
    };
    match core {
        "-" | "--" => "-",
        "->" | "=>" | "," => ",",
        "+" if key(b.before) || key(b.next) => "",
        "+" => t.pick("плюс", "plus", ""),
        "=" | "==" | "===" => t.pick("равно", "equals", ""),
        "!=" | "≠" | "!==" => t.pick("не равно", "is not", ""),
        "<" => t.pick("меньше", "less than", ""),
        ">" => t.pick("больше", "more than", ""),
        "<=" | "≤" => t.pick("не больше", "at most", ""),
        ">=" | "≥" => t.pick("не меньше", "at least", ""),
        "&" | "&&" => t.pick("и", "and", ""),
        "||" => t.pick("или", "or", ""),
        "×" => t.pick("на", "by", ""),
        "%" => t.pick("процентов", "percent", ""),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[track_caller]
    fn all(lang: &str, pairs: &[(&str, &str)]) {
        for (text, want) in pairs {
            assert_eq!(said(text, lang), *want, "{text}")
        }
    }
    #[test]
    fn russian_numbers_fit_their_sentence() {
        all(
            "ru",
            &[
                (
                    "Все 515 тестов прошли.",
                    "Все пятьсот пятнадцать тестов прошли.",
                ),
                (
                    "В 3 файлах 21 ошибка",
                    "В трёх файлах двадцать одна ошибка.",
                ),
                (
                    "Осталось 2 строки, 1 файл",
                    "Осталось две строки, один файл.",
                ),
                (
                    "Вышла 31 декабря 2026 года.",
                    "Вышла тридцать первого декабря две тысячи двадцать шестого года.",
                ),
                (
                    "Это было в 2027 году",
                    "Это было в две тысячи двадцать седьмом году.",
                ),
                ("Это 2-й раз из 5", "Это второй раз из пяти."),
                (
                    "Версия 0.2.0 вышла",
                    "Версия ноль точка два точка ноль вышла.",
                ),
                ("Опрос v0.3.1", "Опрос версия ноль точка три точка один."),
                (
                    "Модель Opus 5.6 лучше",
                    "Модель Opus пять точка шесть лучше.",
                ),
                ("ждём до 5 с", "ждём до пяти секунд."),
                ("Прошло 3 с, и всё.", "Прошло три секунды, и всё."),
                ("5 с лишним лет", "пять с лишним лет."),
                (
                    "Запрос занял 1,5 секунды",
                    "Запрос занял одна целая пять десятых секунды.",
                ),
                (
                    "Память 256 МБ, 12 % и 12%",
                    "Память двести пятьдесят шесть мегабайт, двенадцать процентов и двенадцать процентов.",
                ),
                ("Стоит $5 в месяц", "Стоит пять долларов в месяц."),
                ("до 1000 строк", "до тысячи строк."),
                ("~200k токенов", "около двухсот тысяч токенов."),
                (
                    "1 234 567 строк",
                    "миллион двести тридцать четыре тысячи пятьсот шестьдесят семь строк.",
                ),
                ("1\u{a0}234 строки", "тысяча двести тридцать четыре строки."),
                (
                    "Дата 2027-01-01, время 15:30",
                    "Дата первого января две тысячи двадцать седьмого года, время пятнадцать тридцать.",
                ),
                (
                    "Прошло 515/515 тестов",
                    "Прошло пятьсот пятнадцать из пятисот пятнадцати тестов.",
                ),
                (
                    "В 2026 г. начался",
                    "В две тысячи двадцать шестом году начался.",
                ),
                ("Осень 2026 г.", "Осень две тысячи двадцать шестого года."),
            ],
        )
    }
    #[test]
    fn english_numbers_are_words() {
        all(
            "en",
            &[
                (
                    "All 515 tests pass.",
                    "All five hundred fifteen tests pass.",
                ),
                ("It took 1.5 seconds", "It took one point five seconds."),
                (
                    "It costs $5 a month, 12% less",
                    "It costs five dollars a month, twelve percent less.",
                ),
                (
                    "Version 0.2.0 is out",
                    "Version zero point two point zero is out.",
                ),
                (
                    "On December 31, 2026",
                    "On December thirty first, twenty twenty six.",
                ),
                (
                    "The 2nd of 1,234 lines",
                    "The second of one thousand two hundred thirty four lines.",
                ),
                (
                    "1 MB, 256 MB and 20ms",
                    "one megabyte, two hundred fifty six megabytes and twenty milliseconds.",
                ),
                (
                    "HTTP 404 in 3 of 10",
                    "HTTP four hundred four in three of ten.",
                ),
            ],
        )
    }
    #[test]
    fn names_of_code_are_words() {
        all(
            "ru",
            &[
                (
                    "Поправил apps/argonaut/src/small.rs:42.",
                    "Поправил small RS, сорок два.",
                ),
                (
                    "`readConfig` и `load_settings()` готовы",
                    "read Config и load settings готовы.",
                ),
                (
                    "Запусти `cargo test --workspace`",
                    "Запусти cargo test workspace.",
                ),
                (
                    "Смотри https://github.com/a/b?c=1",
                    "Смотри github точка com.",
                ),
                (
                    "Ветка origin/main, коммит 169f78c",
                    "Ветка origin main, коммит.",
                ),
                ("Нажми Ctrl+Shift+P", "Нажми контрол, Shift, P."),
                ("Нажми Ctrl + Shift + P", "Нажми контрол Shift P."),
                ("Это Node.js и C++", "Это Node JS и C плюс плюс."),
                ("и/или, т.е. так", "и или, то есть так."),
                ("кое-что из-за него", "кое-что из-за него."),
                ("a == b && c != d", "a равно b и c не равно d."),
                ("std::fs::read", "std fs read."),
            ],
        );
        all(
            "en",
            &[
                (
                    "See `src/main.rs`, e.g. line 3",
                    "See main RS, for example line three.",
                ),
                ("Ask me@example.com", "Ask me at example dot com."),
            ],
        )
    }
    #[test]
    fn signs_become_pauses_or_nothing() {
        all(
            "ru",
            &[
                ("Готово! 🎉", "Готово!"),
                ("Вот что я сделал:", "Вот что я сделал."),
                ("Файл (новый) готов", "Файл, новый, готов."),
                ("«Да» — это да", "Да - это да."),
                ("Шаг 1 → шаг 2", "Шаг один, шаг два."),
                ("Правда?!", "Правда?"),
                ("🎉", ""),
                ("---", ""),
                ("", ""),
            ],
        );
        all(
            "de",
            &[(
                "Ich habe 3 Fehler (neu) gefunden",
                "Ich habe 3 Fehler, neu, gefunden.",
            )],
        );
        all("ja", &[("設定を修正しました。", "設定を修正しました。")]);
    }
}
