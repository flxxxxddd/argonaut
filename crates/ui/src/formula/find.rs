//! Formulas are taken out of an answer before its markdown is read: markdown would eat their backslashes, make
//! their stars slanted and their minuses a list. A mark stands in the place of each, one that no text has
use std::borrow::Cow;

/// two characters that are never given a meaning, so they come in no text
const FROM: char = '\u{fdd0}';
const TO: char = '\u{fdd1}';
/// a formula is not longer than that
const LONG: usize = 8000;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub tex: String,
    /// as it was written, with its signs around it
    pub raw: String,
    /// it has lines of its own
    pub wide: bool,
    /// its end has not been written yet
    pub open: bool,
}

pub fn take(source: &str) -> (Cow<'_, str>, Vec<Found>) {
    if !source.contains('$') && !source.contains("\\(") && !source.contains("\\[") {
        return (Cow::Borrowed(source), vec![]);
    }
    let mut out = String::with_capacity(source.len());
    let mut all = vec![];
    // the sign of a block of code and how long it is
    let mut fence: Option<(u8, usize)> = None;
    let mut i = 0;
    let mut line = true;
    let mut quoted = false;
    while i < source.len() {
        let rest = &source[i..];
        if line {
            line = false;
            let whole = rest.split_inclusive('\n').next().unwrap_or(rest);
            quoted = whole.trim_start().starts_with('>');
            let sign = signs(whole);
            let skip = match (fence, sign) {
                (Some((c, n)), Some((d, m, alone))) if c == d && m >= n && alone => {
                    fence = None;
                    true
                }
                (Some(_), _) => true,
                (None, Some((c, n, _))) => {
                    fence = Some((c, n));
                    true
                }
                (None, None) => false,
            };
            if skip {
                out.push_str(whole);
                i += whole.len();
                line = true;
                continue;
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        // words in the middle of a line that are code
        if c == '`' {
            let n = rest.len() - rest.trim_start_matches('`').len();
            let all = n + code(&rest[n..], n).unwrap_or(0);
            out.push_str(&rest[..all]);
            i += all;
            continue;
        }
        if let Some((mut f, n)) = formula(rest) {
            if quoted {
                f.tex = f
                    .tex
                    .lines()
                    .map(|l| l.trim_start().trim_start_matches('>'))
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .into()
            }
            out.push(FROM);
            out.push_str(&all.len().to_string());
            out.push(TO);
            all.push(f);
            i += n;
            continue;
        }
        // what has a backslash before it is only itself
        let n = match rest.strip_prefix('\\').and_then(|r| r.chars().next()) {
            Some(next) if next != '\n' => 1 + next.len_utf8(),
            _ => c.len_utf8(),
        };
        line = c == '\n';
        // a text that has our marks already loses them
        if c != FROM && c != TO {
            out.push_str(&rest[..n])
        }
        i += n
    }
    (Cow::Owned(out), all)
}

/// Is it the first or the last line of a block of code: its sign, how many, and nothing after them.
fn signs(line: &str) -> Option<(u8, usize, bool)> {
    let mut t = line.trim();
    loop {
        let was = t;
        t = t.strip_prefix('>').unwrap_or(t).trim_start();
        for s in ["- ", "* ", "+ "] {
            t = t.strip_prefix(s).unwrap_or(t).trim_start()
        }
        let n = t.len() - t.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if n > 0 && (t[n..].starts_with(". ") || t[n..].starts_with(") ")) {
            t = t[n + 1..].trim_start()
        }
        if t == was {
            break;
        }
    }
    let c = *t.as_bytes().first().filter(|c| matches!(c, b'`' | b'~'))?;
    let n = t.bytes().take_while(|x| *x == c).count();
    let after = &t[n..];
    (n >= 3 && !(c == b'`' && after.contains('`'))).then(|| (c, n, after.trim().is_empty()))
}
/// How far it is to the signs that end it, together with them.
fn code(rest: &str, n: usize) -> Option<usize> {
    let rest = paragraph(rest);
    let mut i = 0;
    while let Some(at) = rest[i..].find('`') {
        let from = i + at;
        let m = rest[from..].bytes().take_while(|c| *c == b'`').count();
        if m == n {
            return Some(from + m);
        }
        i = from + m
    }
    None
}
fn paragraph(t: &str) -> &str {
    let mut from = 0;
    while let Some(at) = t[from..].find('\n') {
        let next = from + at + 1;
        let line = t[next..].split('\n').next().unwrap_or("");
        if line
            .trim_matches(|c: char| c == '>' || c.is_whitespace())
            .is_empty()
            && next < t.len()
        {
            return &t[..from + at];
        }
        from = next
    }
    t
}
fn cut(t: &str) -> &str {
    let mut n = t.len().min(LONG);
    while !t.is_char_boundary(n) {
        n -= 1
    }
    &t[..n]
}
/// Where the sign stands for the first time and no backslash is before it.
fn end(t: &str, sign: &str) -> Option<usize> {
    let mut i = 0;
    while i < t.len() {
        if t[i..].starts_with(sign) {
            return Some(i);
        }
        let c = t[i..].chars().next()?;
        i += c.len_utf8();
        if c == '\\' {
            i += t[i..].chars().next().map_or(0, char::len_utf8)
        }
    }
    None
}

/// A formula at the very beginning, and how long it is with its signs.
fn formula(t: &str) -> Option<(Found, usize)> {
    for (from, to) in [("$$", "$$"), ("\\[", "\\]")] {
        let Some(rest) = t.strip_prefix(from) else {
            continue;
        };
        let rest = cut(rest);
        let (tex, open) = match end(rest, to) {
            Some(n) => (&rest[..n], false),
            // the end of the answer, and it goes on
            None if rest.len() < LONG && rest.len() + from.len() == t.len() => {
                if paragraph(rest).len() < rest.trim_end().len() {
                    return None;
                }
                // half of the sign that ends it
                (rest.strip_suffix(&to[..1]).unwrap_or(rest), true)
            }
            None => return None,
        };
        let n = if open {
            t.len()
        } else {
            from.len() + tex.len() + to.len()
        };
        // a number in brackets is the number of a source
        let note = from == "\\[" && tex.chars().all(|c| matches!(c, '0'..='9' | ',' | ' '));
        return (means(tex) && !note).then(|| {
            (
                Found {
                    tex: tex.trim().into(),
                    raw: t[..n].trim_end().into(),
                    wide: true,
                    open,
                },
                n,
            )
        });
    }
    if let Some(rest) = t.strip_prefix("\\(") {
        let tex = &rest[..end(paragraph(cut(rest)), "\\)")?];
        return means(tex).then(|| (within(tex, t, tex.len() + 4), tex.len() + 4));
    }
    let rest = t.strip_prefix('$')?;
    if rest.starts_with(char::is_whitespace) {
        return None;
    }
    let tex = &rest[..end(paragraph(cut(rest)), "$")?];
    let after = rest[tex.len() + 1..].chars().next();
    let money = tex.ends_with(char::is_whitespace) || after.is_some_and(char::is_alphanumeric);
    (!money && !tex.contains('`') && means(tex) && !name(tex))
        .then(|| (within(tex, t, tex.len() + 2), tex.len() + 2))
}
fn within(tex: &str, t: &str, n: usize) -> Found {
    Found {
        tex: tex.trim().into(),
        raw: t[..n].into(),
        wide: false,
        open: false,
    }
}

/// Plain words between two dollars are not a formula.
fn means(tex: &str) -> bool {
    let mut words = 0;
    let mut deep = 0;
    let mut i = 0;
    // what is in `\text{…}` and the like may be words
    let mut told = vec![];
    while let Some(c) = tex[i..].chars().next() {
        let n = tex[i..]
            .find(|c: char| !c.is_alphabetic())
            .unwrap_or(tex.len() - i);
        if c == '\\' {
            let name = tex[i + 1..]
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(tex.len() - i - 1);
            let is = &tex[i + 1..i + 1 + name];
            if is.starts_with("text") || is.starts_with("math") || is.starts_with("operator") {
                told.push(deep)
            }
            i += 1 + name.max(tex[i + 1..].chars().next().map_or(0, char::len_utf8));
            continue;
        }
        if n > 0 {
            if n >= 3 && told.is_empty() {
                words += 1
            }
            i += n;
            continue;
        }
        match c {
            '{' => deep += 1,
            '}' => {
                deep -= 1;
                if told.last().is_some_and(|d| *d >= deep) {
                    told.pop();
                }
            }
            _ => {}
        }
        i += c.len_utf8()
    }
    !tex.trim().is_empty() && (words < 2 || tex.contains('\\') && words < 12)
}
/// The name of a variable of a shell or of a place in a template.
fn name(tex: &str) -> bool {
    tex.chars().all(|c| c.is_alphanumeric() || c == '_')
        && tex.chars().filter(|c| c.is_lowercase()).count() >= 4
}

/// The text again, piece by piece: either words or the number of a formula.
pub fn pieces(t: &str) -> impl Iterator<Item = Result<&str, usize>> {
    let mut rest = t;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        if let Some(r) = rest.strip_prefix(FROM) {
            let (n, after) = r.split_once(TO).unwrap_or((r, ""));
            rest = after;
            return Some(n.parse().map_err(|_| ()).map_or(Ok(""), Err));
        }
        let n = rest.find(FROM).unwrap_or(rest.len());
        let (a, b) = rest.split_at(n);
        rest = b;
        Some(Ok(a))
    })
}
/// The text as it was written, where a formula has no meaning.
pub fn written<'a>(t: &'a str, all: &[Found]) -> Cow<'a, str> {
    if all.is_empty() || !t.contains(FROM) {
        return Cow::Borrowed(t);
    }
    pieces(t)
        .map(|p| match p {
            Ok(t) => t,
            Err(n) => all.get(n).map_or("", |f| f.raw.as_str()),
        })
        .collect::<String>()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(t: &str) -> Vec<String> {
        let (out, all) = take(t);
        assert_eq!(written(&out, &all), t, "nothing is lost");
        all.iter()
            .map(|f| {
                format!(
                    "{}{}{}",
                    if f.wide { "W " } else { "" },
                    if f.open { "… " } else { "" },
                    f.tex
                )
            })
            .collect()
    }

    #[test]
    fn formulas_are_found_in_every_way_they_are_written() {
        assert_eq!(
            found("as $E = mc^2$ says, \\(x_i\\) and\n\n$$\n\\int_0^1 x\n\n$$\n\\[ a \\]"),
            ["E = mc^2", "x_i", "W \\int_0^1 x", "W a"]
        );
        assert_eq!(found("| $|x|$ | $n$-th |"), ["|x|", "n"]);
        assert_eq!(found("$\\text{если это так}$"), ["\\text{если это так}"]);
        assert_eq!(found("quad $ABCD$, $5$"), ["ABCD", "5"]);
    }

    #[test]
    fn money_and_names_are_no_formulas() {
        for t in [
            "from $5 to $10",
            "$5-$10 a month",
            "$HOME/$USER and $PATH:$HOME",
            "a $name$ in a template",
            "\\$5 or 5\\$",
            "US$ 5, 6 $",
            "$not a formula at all$",
            "see \\[1\\] and \\[2, 3\\]",
            "$$",
            "$",
            "\\",
            "$x",
        ] {
            assert!(found(t).is_empty(), "{t}: {:?}", found(t))
        }
    }

    #[test]
    fn code_is_left_alone() {
        for t in [
            "`$x$` and ``a ` $y$``",
            "```sh\necho $a$\n```",
            "1. one\n   ~~~\n   $a$\n   ```\n   $b$\n   ~~~",
            "- ```\n  $$x$$\n  ```",
            "```\n$a$",
        ] {
            assert!(found(t).is_empty(), "{t}: {:?}", found(t))
        }
        assert_eq!(found("```\n$a$\n```\n$b$ ` $c$"), ["b", "c"]);
    }

    #[test]
    fn a_wide_one_may_not_have_ended_yet() {
        assert_eq!(found("so\n$$\n\\frac{a"), ["W … \\frac{a"]);
        assert_eq!(found("so\n\\[\nx^2 \\"), ["W … x^2"]);
        assert_eq!(found("$$ x = 1 $"), ["W … x = 1"]);
        assert!(found("$$ a\n\nand now something else").is_empty());
    }

    #[test]
    fn it_is_read_in_a_quote() {
        assert_eq!(found("> $$\n> a\n> $$"), ["W a"]);
    }

    #[test]
    fn a_text_with_marks_of_its_own_does_no_harm() {
        let (out, all) = take("\u{fdd0}7\u{fdd1} $x$ \u{fdd0}");
        assert_eq!(out, "7 \u{fdd0}0\u{fdd1} ");
        assert_eq!(all.len(), 1);
        assert_eq!(
            pieces("\u{fdd0}x\u{fdd1}a\u{fdd0}9").collect::<Vec<_>>(),
            [Ok(""), Ok("a"), Err(9)]
        );
        assert_eq!(written("\u{fdd0}9\u{fdd1}", &all), "");
    }
}
