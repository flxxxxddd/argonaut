//! An answer in sentences: what is said of it, in which order, and where each of them stands.
use std::ops::Range;

use argonaut_ui::prose::{aloud, ends_aloud};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// which text of the answer, and where in it
    pub order: usize,
    pub at: Range<usize>,
    pub say: String,
    /// how long it is quiet after it, in milliseconds
    pub rest: u32,
}
/// Shorter ones go together with the next, the voice is not good at single words. Longer ones are cut.
const LEAST: usize = 24;
const MOST: usize = 190;

/// `whole`: nothing more comes. Without it the last sentence waits, because it may go on.
pub fn lines(source: &str, whole: bool) -> Vec<Line> {
    let all = aloud(source);
    let open = !whole && ends_aloud(source);
    let mut out = vec![];
    for (i, t) in all.iter().enumerate() {
        // what looks like a table may become one
        let last = open && i + 1 == all.len();
        if last && t.text.starts_with('|') {
            break;
        }
        if let Some(row) = &t.row {
            if last {
                break;
            }
            // all of it is said with a light on its first cell
            let said = cut(row, 0..row.len()).into_iter().map(|r| Line {
                order: t.order,
                at: 0..t.text.len(),
                say: row[r].to_owned(),
                rest: 260,
            });
            out.extend(said.filter(|l| !l.say.is_empty()));
            continue;
        }
        let first = out.len();
        let mut places = sentences(&t.text);
        if last {
            places.pop();
        }
        for at in places {
            let say = match t.number.filter(|_| out.len() == first) {
                Some(n) => format!("{n}. {}", t.text[at.clone()].trim()),
                None => t.text[at.clone()].trim().to_owned(),
            };
            out.push(Line {
                order: t.order,
                at,
                say,
                rest: 110,
            })
        }
        if out.len() > first {
            let end = out.len() - 1;
            // the sentence after it may still be on its way
            out[end].rest = match (t.head, last) {
                (true, _) => 420,
                (_, true) => 110,
                _ => 320,
            }
        }
    }
    out
}
/// Where the sentences of a text are, without the space around them.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> = vec![];
    let mut joins = false;
    for (from, s) in text.split_sentence_bound_indices() {
        for (n, piece) in s.split_inclusive('\n').scan(from, |at, p| {
            let here = *at;
            *at += p.len();
            Some((here, p))
        }) {
            let lead = piece.len() - piece.trim_start().len();
            let at = n + lead..n + piece.trim_end().len();
            if at.start >= at.end {
                continue;
            }
            let short = text[at.clone()].chars().count() < LEAST;
            match all.last_mut() {
                Some(l) if joins => l.end = at.end,
                _ => all.push(at),
            }
            // one short sentence takes the next along, and not a whole paragraph
            joins = short && !joins && !piece.ends_with('\n')
        }
    }
    all.into_iter().flat_map(|r| cut(text, r)).collect()
}
/// A long sentence, where one would take a breath.
fn cut(text: &str, r: Range<usize>) -> Vec<Range<usize>> {
    let mut out = vec![];
    let mut from = r.start;
    while text[from..r.end].chars().count() > MOST {
        let end = text[from..r.end]
            .char_indices()
            .nth(MOST)
            .map_or(r.end, |(i, _)| from + i);
        let part = &text[from..end];
        let least = part.len() / 3;
        let breath = [", ", "; ", ": ", " — ", " – ", " - ", "、"]
            .iter()
            .filter_map(|b| part.rfind(b).map(|i| i + b.trim_end().len()))
            .max()
            .filter(|i| *i > least)
            .or(part.rfind(' ').filter(|i| *i > least))
            .unwrap_or(part.len());
        out.push(from..from + text[from..from + breath].trim_end().len());
        let next = from + breath;
        from = next + (text[next..r.end].len() - text[next..r.end].trim_start().len())
    }
    if from < r.end {
        out.push(from..r.end)
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn say(source: &str, whole: bool) -> Vec<String> {
        lines(source, whole).into_iter().map(|l| l.say).collect()
    }
    #[test]
    fn an_answer_is_read_sentence_by_sentence() {
        let t = "## Готово\n\nЯ поправил загрузку в `small.rs`, версия 0.2.0 вышла. Тесты проходят все до одного.\n\n\
                 ```rs\nlet a = 1;\n```\n\n1. Сначала одно дело.\n2. Потом другое.";
        assert_eq!(
            say(t, true),
            [
                "Готово",
                "Я поправил загрузку в small.rs, версия 0.2.0 вышла.",
                "Тесты проходят все до одного.",
                "1. Сначала одно дело.",
                "2. Потом другое."
            ]
        );
        let all = lines(t, true);
        assert_eq!(all[1].order, all[2].order);
        assert!(all[1].at.end <= all[2].at.start && all[1].rest < all[2].rest);
    }
    #[test]
    fn a_table_is_read_line_by_line() {
        let t = "| what | before | now |\n|---|---|---|\n| build | an error | 12 s |\n| tests | — | 41 |\n";
        assert_eq!(
            say(t, true),
            ["build. before: an error, now: 12 s", "tests. now: 41"]
        );
        assert_eq!(lines(t, true)[0].at, 0..5);
        // its last line may get one more cell
        assert_eq!(lines(t, false).len(), 1)
    }
    #[test]
    fn what_may_go_on_waits() {
        let t = "The first sentence is here. The second one is not";
        assert_eq!(say(t, false), ["The first sentence is here."]);
        assert_eq!(say(t, true).len(), 2);
        // the code after it says that the text has ended
        let t = "The first one. And the second one:\n\n```\nlet";
        assert_eq!(say(t, false).len(), 1);
        assert_eq!(say("| a | b |", false), [""; 0]);
        // all that was there before stays what it was
        let whole = "One sentence of it is long enough. Another one of them follows. And the last one ends it.";
        let all = lines(whole, true);
        for n in (0..whole.len()).filter(|n| whole.is_char_boundary(*n)) {
            let some = lines(&whole[..n], false);
            assert_eq!(some[..], all[..some.len()], "{}", &whole[..n])
        }
    }
    #[test]
    fn short_ones_go_together_and_long_ones_apart() {
        assert_eq!(
            say("Yes. It works now, all of it.", true),
            ["Yes. It works now, all of it."]
        );
        let long = "word ".repeat(30) + "and here it goes on, " + &"word ".repeat(30);
        let all = lines(&long, true);
        assert!(all.len() > 1 && all.iter().all(|l| l.say.chars().count() <= MOST));
        assert!(all[0].say.ends_with("goes on,"), "{all:?}");
        let back: Vec<_> = all.iter().map(|l| &*l.say).collect();
        assert_eq!(back.join(" "), long.trim());
        // without any space
        assert!(say(&"字".repeat(500), true).len() > 2);
    }
}
