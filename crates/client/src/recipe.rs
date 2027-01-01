//! The questions that the user has kept, each by its name behind a slash. Blanks in them are filled before they are sent.
use argonaut_protocol::{Recipe, Text, blank};

use crate::{slash, words::one_line};

/// What a shortcut of one is called.
pub fn key(name: &str) -> String {
    format!("recipe:{name}")
}
pub fn of_key(id: &str) -> Option<&str> {
    id.strip_prefix("recipe:")
}
/// Why nobody can call it: the command of the window with this name comes first.
pub fn hidden(name: &str) -> bool {
    slash::named(name).is_some()
}
/// What it is for, and when nobody has said it how it begins.
pub fn about(r: &Recipe) -> String {
    let said = if r.about.is_empty() {
        r.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("")
    } else {
        &r.about
    };
    one_line(said).trim_start_matches('#').trim().into()
}
/// Its blanks, as they are written.
pub fn args(r: &Recipe) -> String {
    let all: Vec<_> = blank::asked(&r.text)
        .iter()
        .map(|n| format!("{{{n}}}"))
        .collect();
    all.join(" ")
}
/// It is sent as it is: everything is in it, and the user has written it.
pub fn whole(r: &Recipe) -> bool {
    &*r.from != "project" && blank::asked(&r.text).is_empty()
}
/// What goes into its blanks, and whether it is sent then: what is written in the field already is looked at once more.
/// The line that has called it is no draft.
pub fn given(draft: &str, given: &str, send: bool) -> (String, bool) {
    let written = Some(draft.trim()).filter(|d| !d.is_empty() && !d.starts_with('/'));
    match written {
        Some(d) if given.is_empty() => (d.to_owned(), false),
        _ => (given.to_owned(), send),
    }
}
pub fn named<'a>(all: &'a [Recipe], name: &str) -> Option<&'a Recipe> {
    all.iter().find(|r| *r.name == *name && !hidden(&r.name))
}
/// So many of them stand before the commands of every day.
const FIRST: usize = 6;
/// The ones that fit to what is typed, those that begin with it first.
pub fn rows<'a>(all: &'a [Recipe], text: &str) -> Vec<&'a Recipe> {
    let Some(word) = slash::typing(text) else {
        return vec![];
    };
    let all = all.iter().filter(|r| !hidden(&r.name));
    if word.is_empty() {
        return all.take(FIRST).collect();
    }
    let fits = |r: &&Recipe| {
        r.name.contains(&word)
            || word.chars().count() > 2 && about(r).to_lowercase().contains(&word)
    };
    let mut out: Vec<_> = all.filter(fits).collect();
    out.sort_by_key(|r| !r.name.starts_with(&word));
    out
}
/// A finished line: which one, and what was written behind it.
pub fn parsed(all: &[Recipe], line: &str) -> Option<(Text, String)> {
    let line = line.trim_end().strip_prefix('/')?;
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let r = named(all, &word.to_lowercase())?;
    Some((r.name.clone(), rest.trim().into()))
}
/// What one could begin with.
pub const STARTS: [(&str, &str); 6] = [
    (
        "review",
        "Review {file} as a strict colleague would. Look for bugs, missed edges and names that mislead. Say what is wrong and where, the worst first. Change nothing.",
    ),
    (
        "commit",
        "Look at what was changed here and commit it. One change in one commit, in the style of the commits before.",
    ),
    (
        "explain",
        "Explain how {what} works here: where it begins, what it goes through and what would surprise me. Name the files.",
    ),
    (
        "test",
        "Write tests for {file}. Look first how tests are written here. Cover the edges, then run them.",
    ),
    (
        "error",
        "Find the reason for this before you change anything:\n\n{clipboard}",
    ),
    (
        "translate",
        "Translate this to {language}. Keep the tone and the form.\n\n{clipboard}",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, text: &str) -> Recipe {
        Recipe {
            name: name.into(),
            text: text.into(),
            ..Default::default()
        }
    }
    #[test]
    fn a_line_calls_one_by_its_name() {
        let all = [one("review", "look at {file}"), one("model", "x")];
        let p = |t| parsed(&all, t).map(|(n, r)| (n.to_string(), r));
        assert_eq!(
            p("/Review src/a.rs\nand b "),
            Some(("review".into(), "src/a.rs\nand b".into()))
        );
        assert_eq!(p("/reviews"), None);
        assert_eq!(p("/model"), None, "the command of the window comes first");
        assert_eq!(p("review"), None);
    }
    #[test]
    fn the_start_of_a_name_wins() {
        let all = [one("pre-re", "# What\nmore"), one("re", "a {b} {c}")];
        let names = |t| rows(&all, t).iter().map(|r| &*r.name).collect::<Vec<_>>();
        assert_eq!(names("/re"), ["re", "pre-re"]);
        assert_eq!(names("/wha"), ["pre-re"]);
        assert_eq!(names("/"), ["pre-re", "re"]);
        assert!(names("re").is_empty());
        assert_eq!(about(&all[0]), "What");
        assert_eq!(args(&all[1]), "{b} {c}");
    }
    #[test]
    fn the_first_ones_can_be_kept() {
        for (name, text) in STARTS {
            assert!(!hidden(name), "{name}");
            assert!(!text.is_empty());
        }
        assert!(whole(&one("a", STARTS[1].1)) && !whole(&one("a", STARTS[0].1)));
        // the text of a project is seen before it is sent
        let theirs = Recipe {
            from: "project".into(),
            ..one("a", "b")
        };
        assert!(!whole(&theirs));
    }
}
