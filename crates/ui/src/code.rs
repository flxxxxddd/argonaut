//! the colours of code. Not a parser: words, texts, numbers and notes are enough to read it
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::{HighlightStyle, Hsla};

use crate::look::{Look, hex};
use crate::motion::key;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Word,
    Text,
    Number,
    Note,
    Name,
    Kind,
    Danger,
}
type Inks = Rc<Vec<(Range<usize>, Ink)>>;

const HASH: [&str; 24] = [
    "py",
    "python",
    "sh",
    "bash",
    "zsh",
    "fish",
    "shell",
    "console",
    "yaml",
    "yml",
    "toml",
    "ini",
    "conf",
    "ruby",
    "rb",
    "make",
    "makefile",
    "dockerfile",
    "perl",
    "r",
    "nix",
    "elixir",
    "justfile",
    "just",
];
const DASH: [&str; 4] = ["sql", "lua", "haskell", "hs"];
const ANGLE: [&str; 5] = ["html", "xml", "svg", "markdown", "md"];
const KEYS: [&str; 12] = [
    "qml",
    "js",
    "javascript",
    "ts",
    "typescript",
    "yaml",
    "yml",
    "toml",
    "css",
    "scss",
    "jsonc",
    "tsx",
];
const PLAIN: [&str; 6] = ["", "text", "txt", "plain", "output", "log"];
const WORDS: &str = " abstract alias and any as assert async await begin bool boolean break byte case catch chan char class const constexpr continue crate def default defer del delete do done double elif else elseif end enum esac except export extends extern false fi final finally float fn for foreach from func function global go goto if impl implements import in include inline instanceof int interface is lambda let local long loop match mod module mut namespace new nil none not null nullptr of operator or package pass private property protected pub public raise readonly ref require return select self short signal signed sizeof static str string struct super switch template then this throw trait true try type typedef typeof undefined union unless unsafe unsigned until use using val var virtual void volatile where while with yield create table insert into values update set drop alter join left right inner outer on group by order having limit distinct primary key True False None ";
const SHELL: &str = " cd ls cat rg grep sed awk find git python python3 printf echo export test mkdir cp mv rm curl head tail sort cut read set source exec exit return chmod systemctl pacman brew cargo npm just sudo ";

fn listed(list: &str, w: &str) -> bool {
    !w.is_empty() && !w.contains(' ') && list.contains(&format!(" {w} "))
}

/// what it looks like, when nobody says
pub fn detect(code: &str) -> &'static str {
    let mut end = code.len().min(2048);
    while !code.is_char_boundary(end) {
        end -= 1
    }
    let sample = &code[..end];
    let mut lines = sample.lines();
    if sample
        .lines()
        .any(|l| l.starts_with("diff --git ") || l.starts_with("@@ "))
        || sample.starts_with("--- ") && sample.contains("\n+++ ")
    {
        return "diff";
    }
    let start = sample.trim_start();
    if let Some(rest) = start.strip_prefix(['{', '[']) {
        let rest = rest.trim_start().trim_start_matches('{').trim_start();
        if rest.starts_with('"')
            && rest[1..]
                .split_once('"')
                .is_some_and(|(_, r)| r.trim_start().starts_with(':'))
        {
            return "json";
        }
    }
    let first = lines.next().unwrap_or("");
    if first.starts_with("#!") {
        return if first.contains("python") {
            "python"
        } else if first.contains("sh") {
            "bash"
        } else {
            ""
        };
    }
    for l in sample.lines() {
        let l = l.trim_start();
        if l.starts_with("def ") && l.contains('(')
            || l.starts_with("from ") && l.contains(" import ")
        {
            return "python";
        }
        if ["import QtQuick", "#include "]
            .iter()
            .any(|s| l.starts_with(s))
            || [
                "const ",
                "let ",
                "var ",
                "function ",
                "class ",
                "fn ",
                "struct ",
                "pub ",
            ]
            .iter()
            .any(|s| {
                l.strip_prefix(s).is_some_and(|r| {
                    r.starts_with(|c: char| c.is_alphabetic() || c == '_')
                        && l.ends_with(['{', ';', ')', '}'])
                })
            })
        {
            return "code";
        }
    }
    ""
}

/// the pieces of a code that have a colour, in order
pub fn paint(code: &str, lang: &str) -> Inks {
    thread_local! {
        static DONE: RefCell<HashMap<u64, Inks>> = RefCell::default();
    }
    let k = key((code, lang));
    DONE.with_borrow_mut(|done| {
        if let Some(x) = done.get(&k) {
            return x.clone();
        }
        if done.len() > 400 {
            done.clear()
        }
        let x = Rc::new(dyes(code, lang));
        done.insert(k, x.clone());
        x
    })
}

fn dyes(code: &str, lang: &str) -> Vec<(Range<usize>, Ink)> {
    let lang = if lang.is_empty() { detect(code) } else { lang };
    if code.len() > 60_000
        || PLAIN.contains(&lang) && !code.contains(['{', '}', '(', ')', ';', '='])
    {
        return vec![];
    }
    let mut out = vec![];
    if matches!(lang, "diff" | "patch") {
        let mut at = 0;
        for l in code.split_inclusive('\n') {
            let ink = if l.starts_with("+++") || l.starts_with("---") || l.starts_with("@@") {
                Some(Ink::Note)
            } else if l.starts_with('+') {
                Some(Ink::Text)
            } else if l.starts_with('-') {
                Some(Ink::Danger)
            } else {
                None
            };
            if let Some(ink) = ink {
                out.push((at..at + l.trim_end_matches('\n').len(), ink))
            }
            at += l.len()
        }
        return out;
    }
    let (hash, dash, angle) = (
        HASH.contains(&lang),
        DASH.contains(&lang),
        ANGLE.contains(&lang),
    );
    let slashes = !hash && !dash && !angle && lang != "json" && lang != "css";
    let python = matches!(lang, "py" | "python");
    let b = code.as_bytes();
    let until = |from: usize, end: &str| {
        code[from..]
            .find(end)
            .map_or(code.len(), |n| from + n + end.len())
    };
    let line = |from: usize| code[from..].find('\n').map_or(code.len(), |n| from + n);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let rest = &code[i..];
        // ── notes ──
        let before = i.checked_sub(1).map_or(b' ', |p| b[p]);
        if hash && c == b'#' && !(before.is_ascii_alphanumeric() || b"_$&{".contains(&before))
            || dash && rest.starts_with("--")
            || slashes && rest.starts_with("//") && before != b':'
        {
            let e = line(i);
            out.push((i..e, Ink::Note));
            i = e;
            continue;
        }
        if !hash && !dash && !angle && rest.starts_with("/*") {
            let e = until(i + 2, "*/");
            out.push((i..e, Ink::Note));
            i = e;
            continue;
        }
        if angle && rest.starts_with("<!--") {
            let e = until(i + 4, "-->");
            out.push((i..e, Ink::Note));
            i = e;
            continue;
        }
        // ── texts ──
        if matches!(c, b'"' | b'\'' | b'`') {
            let q = &rest[..1];
            if python && rest.starts_with(&q.repeat(3)) {
                let e = until(i + 3, &q.repeat(3));
                out.push((i..e, Ink::Text));
                i = e;
                continue;
            }
            let mut j = i + 1;
            while j < b.len() && b[j] != c && (c == b'`' || b[j] != b'\n') {
                j += if b[j] == b'\\' { 2 } else { 1 }
            }
            if j < b.len() && b[j] == c {
                let e = j + 1;
                let is_key = lang == "json" && code[e..].trim_start().starts_with(':');
                out.push((i..e, if is_key { Ink::Word } else { Ink::Text }));
                i = e
            } else {
                i += 1
            }
            continue;
        }
        // ── numbers and words ──
        if c.is_ascii_digit() {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'_' | b'.')) {
                j += 1
            }
            while b[j - 1] == b'.' {
                j -= 1
            }
            out.push((i..j, Ink::Number));
            i = j;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || matches!(b[j], b'_' | b'$')) {
                j += 1
            }
            let w = &code[i..j];
            let next = code[j..].trim_start_matches([' ', '\t']);
            let ink = if lang == "bash" && listed(SHELL, w) {
                Some(Ink::Name)
            } else if listed(WORDS, w) || lang == "sql" && listed(WORDS, &w.to_lowercase()) {
                Some(Ink::Word)
            } else if next.starts_with('(') {
                Some(Ink::Name)
            } else if w.len() > 1 && c.is_ascii_uppercase() && w.as_bytes()[1].is_ascii_lowercase()
            {
                Some(Ink::Kind)
            } else if KEYS.contains(&lang) && next.starts_with(':') && !next.starts_with("::") {
                Some(Ink::Name)
            } else {
                None
            };
            if let Some(ink) = ink {
                out.push((i..j, ink))
            }
            i = j;
            continue;
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    out
}

pub fn dye(ink: Ink, l: &Look) -> Hsla {
    let c = |dark: &str, light: &str| hex(if l.dark { dark } else { light }).unwrap();
    match ink {
        Ink::Word => l.accent,
        Ink::Text => c("#a5d6a0", "#2c6b2f"),
        Ink::Number => c("#f0b98d", "#96480c"),
        Ink::Note => c("#8b8f9e", "#70737d"),
        Ink::Name => c("#d9c2f5", "#6a3fa0"),
        Ink::Kind => c("#8fd0cf", "#0d6466"),
        Ink::Danger => l.danger,
    }
}

pub fn highlights(code: &str, lang: &str, l: &Look) -> Vec<(Range<usize>, HighlightStyle)> {
    paint(code, lang)
        .iter()
        .map(|(r, ink)| {
            (
                r.clone(),
                HighlightStyle {
                    color: Some(dye(*ink, l)),
                    ..Default::default()
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn inks<'a>(code: &'a str, lang: &str) -> Vec<(&'a str, Ink)> {
        paint(code, lang)
            .iter()
            .map(|(r, i)| (&code[r.clone()], *i))
            .collect()
    }

    #[test]
    fn code_has_colours() {
        use Ink::*;
        assert_eq!(
            inks("let x = \"да\"; // note", "rust"),
            [("let", Word), ("\"да\"", Text), ("// note", Note)]
        );
        assert_eq!(
            inks("{ \"a\": 1.5, \"b\": \"c\" }", ""),
            [
                ("\"a\"", Word),
                ("1.5", Number),
                ("\"b\"", Word),
                ("\"c\"", Text)
            ]
        );
        assert_eq!(
            inks("cd ~/x && echo $# # done", "bash"),
            [("cd", Name), ("echo", Name), ("# done", Note)]
        );
        assert_eq!(inks("see http://x.y", "rust"), [] as [(&str, Ink); 0]);
        assert_eq!(
            inks("@@ -1 +1 @@\n-a\n+b\n c", ""),
            [("@@ -1 +1 @@", Note), ("-a", Danger), ("+b", Text)]
        );
        assert_eq!(inks("просто слова", ""), []);
    }

    #[test]
    fn a_language_is_guessed() {
        assert_eq!(detect("#!/usr/bin/env python3\nx"), "python");
        assert_eq!(detect("fn main() {\n}"), "code");
        assert_eq!(detect("{\"a\": 1}"), "json");
        assert_eq!(detect("total 5\nlet it be"), "");
    }

    #[test]
    fn half_a_text_is_no_trouble() {
        for c in [
            "\"", "'''", "`я", "/*", "a\\", "\"\\", "0.", "<!--", "$", "#",
        ] {
            for l in ["python", "rust", "html", "bash", "json", ""] {
                paint(c, l);
            }
        }
    }
}
