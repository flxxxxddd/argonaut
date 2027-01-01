//! Blanks in a question that is kept: `{file}` or `{what to look for}`. They are filled before it is sent.
use std::ops::Range;

const LONG: usize = 40;

fn names(text: &str) -> bool {
    let inside = |c: char| c.is_alphanumeric() || " -_'’?/,".contains(c);
    text.chars().count() <= LONG
        && text.starts_with(char::is_alphanumeric)
        && !text.ends_with(' ')
        && text.chars().all(inside)
}
/// Where they stand, with their braces. `${HOME}` and `{{name}}` are something else.
pub fn blanks(text: &str) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut from = 0;
    while let Some(at) = text[from..].find('{').map(|i| from + i) {
        from = at + 1;
        let end = text[from..].find(['{', '}', '\n']).map(|i| from + i);
        let Some(end) = end.filter(|e| text[*e..].starts_with('}')) else {
            continue;
        };
        let other = text[..at].ends_with(['$', '{']);
        if !other && names(&text[from..end]) {
            out.push(at..end + 1)
        }
        from = end
    }
    out
}
/// What is asked for, each of them once.
pub fn asked(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for r in blanks(text) {
        let name = &text[r.start + 1..r.end - 1];
        if !out.contains(&name) {
            out.push(name)
        }
    }
    out
}
/// It is filled with the name of a file.
pub fn is_file(name: &str) -> bool {
    let name = name.to_lowercase();
    ["file", "files", "path", "folder", "файл", "файлы", "папка"].contains(&&*name)
}
fn with(text: &str, values: &[(&str, &str)]) -> String {
    let mut out = String::new();
    let mut from = 0;
    for r in blanks(text) {
        let name = &text[r.start + 1..r.end - 1];
        if let Some((_, value)) = values.iter().find(|v| v.0 == name) {
            out += &text[from..r.start];
            out += value;
            from = r.end
        }
    }
    out + &text[from..]
}
/// Every blank of this name gets the value.
pub fn put(text: &str, name: &str, value: &str) -> String {
    with(text, &[(name, value)])
}
/// One word, or several between quotes, and what comes after it.
fn word(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    if let Some((w, rest)) = text.strip_prefix('"').and_then(|t| t.split_once('"')) {
        return (w, rest);
    }
    text.split_once(char::is_whitespace).unwrap_or((text, ""))
}
/// What was written behind the name goes into the blanks: a word for each, and all the rest for the last one. Without
/// blanks it stands under the text.
pub fn filled(text: &str, given: &str) -> String {
    let asked = asked(text);
    let mut rest = given.trim();
    let mut values = vec![];
    for (i, name) in asked.iter().enumerate() {
        if rest.is_empty() {
            break;
        }
        let last = i + 1 == asked.len();
        let (value, after) = if last { (rest, "") } else { word(rest) };
        values.push((*name, value));
        rest = after.trim()
    }
    let out = with(text, &values);
    if rest.is_empty() {
        return out;
    }
    format!("{}\n\n{rest}", out.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blank_is_a_name_in_braces() {
        let text = "see {file} and {what to look for}, not ${HOME}, {{x}}, {\"a\": 1}, { b }, {} or {a\nb}";
        assert_eq!(asked(text), ["file", "what to look for"]);
        assert_eq!(asked("{a} {б} {a}"), ["a", "б"]);
        assert_eq!(blanks("x {a}").first(), Some(&(2..5)));
        assert!(blanks(&format!("{{{}}}", "a".repeat(41))).is_empty());
    }
    #[test]
    fn what_is_given_goes_into_them() {
        let f = |t, g| filled(t, g);
        assert_eq!(
            f("check {a} for {b}", "x.rs two words"),
            "check x.rs for two words"
        );
        assert_eq!(f("{a} {b} {a}", "\"1 2\" 3"), "1 2 3 1 2");
        assert_eq!(f("check {a} for {b}", "x.rs"), "check x.rs for {b}");
        assert_eq!(f("commit it", "in two parts"), "commit it\n\nin two parts");
        assert_eq!(f("commit {a}", ""), "commit {a}");
        // what was given may have braces, and they are no blanks of the text
        assert_eq!(f("{a} {b}", "{b} c"), "{b} c");
    }
}
