//! Files that are named in a question: `@src/main.rs`, `@src/main.rs:10-40` for some of its lines, and `@"a name"` with
//! blanks in it. The window shows them, and the engine lets them go along.
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// where it stands, with its `@`
    pub at: Range<usize>,
    pub path: String,
    pub lines: Option<(usize, usize)>,
}

/// An `@` names something where a word begins, so an address of a mail is none.
fn begins(text: &str, at: usize) -> bool {
    let before = text[..at].chars().next_back();
    before.is_none_or(|c| c.is_whitespace() || "([{<\"'`«„“,;:=".contains(c))
}
fn with_lines(path: &str) -> (&str, Option<(usize, usize)>) {
    let parts = || {
        let (name, n) = path.rsplit_once(':')?;
        let (a, b) = n.split_once('-').unwrap_or((n, n));
        let (a, b): (usize, usize) = (a.parse().ok()?, b.parse().ok()?);
        (!name.is_empty() && a > 0 && b >= a).then_some((name, (a, b)))
    };
    parts().map_or((path, None), |(name, n)| (name, Some(n)))
}
pub fn mentions(text: &str) -> Vec<Mention> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = text[from..].find('@').map(|i| from + i) {
        from = at + 1;
        if !begins(text, at) {
            continue;
        }
        let rest = &text[from..];
        let (path, end) = match rest.strip_prefix('"') {
            Some(inner) => match inner.find(['"', '\n']) {
                Some(n) if inner[n..].starts_with('"') => {
                    // lines may stand behind the name
                    let after = &inner[n + 1..];
                    let more = after
                        .find(|c: char| !c.is_ascii_digit() && c != ':' && c != '-')
                        .unwrap_or(after.len());
                    let (name, more) = (&inner[..n], &after[..more]);
                    let lines = with_lines(&format!("x{more}")).1;
                    let end = from + n + 2 + if lines.is_some() { more.len() } else { 0 };
                    if !name.is_empty() {
                        out.push(Mention {
                            at: at..end,
                            path: name.into(),
                            lines,
                        })
                    }
                    from = end;
                    continue;
                }
                _ => continue,
            },
            None => {
                let n = rest.find(char::is_whitespace).unwrap_or(rest.len());
                // what ends a sentence does not belong to the name
                let path = rest[..n].trim_end_matches([
                    '.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '"', '\'', '`', '»', '“', '”',
                ]);
                (path, from + path.len())
            }
        };
        if path.is_empty() {
            continue;
        }
        let (name, lines) = with_lines(path);
        out.push(Mention {
            at: at..end,
            path: name.into(),
            lines,
        });
        from = end
    }
    out
}
/// The name that is being written where the cursor stands: where it begins, and its letters so far.
pub fn typing(text: &str, cursor: usize) -> Option<(usize, &str)> {
    let before = text.get(..cursor)?;
    let at = before
        .rmatch_indices('@')
        .map(|m| m.0)
        .find(|i| begins(text, *i))?;
    let said = &before[at + 1..];
    match said.strip_prefix('"') {
        Some(inner) => (!inner.contains(['"', '\n'])).then_some((at, inner)),
        None => (!said.contains(char::is_whitespace)).then_some((at, said)),
    }
}
/// How a path is written in a question.
pub fn written(path: &str) -> String {
    let (name, lines) = with_lines(path);
    let odd = name.contains(char::is_whitespace) || name.contains('"') || lines.is_some();
    match odd {
        true => format!("@\"{path}\""),
        false => format!("@{path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        let one = |m: Mention| {
            let lines = m.lines.map_or(String::new(), |(a, b)| format!(" {a}-{b}"));
            format!("{}{lines} {}", m.path, &text[m.at])
        };
        mentions(text).into_iter().map(one).collect()
    }
    #[test]
    fn a_name_begins_with_a_word_and_ends_before_the_dot() {
        assert_eq!(
            names("look at @src/main.rs, then (@README.md). me@home.org"),
            ["src/main.rs @src/main.rs", "README.md @README.md"]
        );
        assert!(names("@ nothing, @").is_empty());
        assert_eq!(names("@папка/файл.txt"), ["папка/файл.txt @папка/файл.txt"]);
    }
    #[test]
    fn some_lines_and_a_name_with_blanks() {
        assert_eq!(
            names("@a.rs:12 @a.rs:3-9. @a.rs:x"),
            [
                "a.rs 12-12 @a.rs:12",
                "a.rs 3-9 @a.rs:3-9",
                "a.rs:x @a.rs:x"
            ]
        );
        assert_eq!(
            names("@\"my file.txt\":4-5 and @\"not closed"),
            ["my file.txt 4-5 @\"my file.txt\":4-5"]
        );
        assert_eq!(written("my file.txt"), "@\"my file.txt\"");
        assert_eq!(written("src/a.rs"), "@src/a.rs");
    }
    #[test]
    fn it_is_known_what_is_written_right_now() {
        assert_eq!(typing("see @sr", 7), Some((4, "sr")));
        assert_eq!(typing("see @sr", 5), Some((4, "")));
        assert_eq!(typing("see @sr and", 11), None);
        assert_eq!(typing("a@b", 3), None);
        assert_eq!(typing("@\"my f", 6), Some((0, "my f")));
        assert_eq!(typing("@\"my f\" ", 8), None);
        assert_eq!(typing("@ы", 2), None);
    }
}
