//! What a diff of Git says, line by line, and which words of a line are other ones.
use std::ops::Range;

use argonaut_protocol::Text;
use similar::{Algorithm, DiffOp, capture_diff_slices};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Same,
    Old,
    New,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub kind: Kind,
    /// its number before and after, 0 when it is not there
    pub old: u32,
    pub new: u32,
    pub text: Text,
    /// the words that the line on the other side does not have
    pub bits: Vec<Range<usize>>,
    /// the file ends here, without the end of a line
    pub open: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// so many lines are left out, and what the next ones are in
    Gap(u32, Text),
    Line(Line),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub rows: Vec<Row>,
    /// the largest number that stands before a line
    pub most: u32,
}
/// Lines that are longer are not compared word by word.
const LONG: usize = 600;
/// More than that are no pairs, but another text.
const BLOCK: usize = 80;

/// Where a place begins, and how many lines it has.
type Span = (u32, u32);
fn span(s: &str) -> Option<Span> {
    let s = s.get(1..)?;
    let (at, n) = s.split_once(',').unwrap_or((s, "1"));
    Some((at.parse().ok()?, n.parse().ok()?))
}
/// `@@ -1,4 +1,5 @@ fn main()`
fn hunk(l: &str) -> Option<(Span, Span, &str)> {
    let (spans, title) = l.strip_prefix("@@ ")?.split_once(" @@")?;
    let (old, new) = spans.split_once(' ')?;
    Some((span(old)?, span(new)?, title.trim()))
}

impl Diff {
    pub fn read(text: &str) -> Self {
        let mut out = Self::default();
        // where one is, and how many lines of the place are still to come
        let (mut old, mut new) = (1, 1);
        let (mut olds, mut news) = (0, 0);
        for l in text.split_terminator('\n') {
            if olds == 0 && news == 0 {
                if let Some((a, b, title)) = hunk(l) {
                    // with no lines on a side its number is the one before
                    let first = |s: Span| if s.1 == 0 { s.0 + 1 } else { s.0 };
                    let gap = first(b).saturating_sub(new);
                    if gap > 0 {
                        out.rows.push(Row::Gap(gap, title.into()))
                    }
                    (old, new) = (first(a), first(b));
                    (olds, news) = (a.1, b.1);
                } else if l.starts_with('\\') {
                    out.opens()
                }
                continue;
            }
            let (kind, text) = match l.as_bytes().first() {
                Some(b'+') => (Kind::New, &l[1..]),
                Some(b'-') => (Kind::Old, &l[1..]),
                Some(b'\\') => {
                    out.opens();
                    continue;
                }
                Some(b' ') => (Kind::Same, &l[1..]),
                _ => (Kind::Same, l),
            };
            let (was, is) = (kind != Kind::New, kind != Kind::Old);
            out.rows.push(Row::Line(Line {
                kind,
                old: if was { old } else { 0 },
                new: if is { new } else { 0 },
                text: text.strip_suffix('\r').unwrap_or(text).into(),
                ..Default::default()
            }));
            old += was as u32;
            new += is as u32;
            olds = olds.saturating_sub(was as u32);
            news = news.saturating_sub(is as u32);
        }
        out.most = old.max(new).saturating_sub(1);
        out.pair();
        out
    }
    fn opens(&mut self) {
        if let Some(Row::Line(l)) = self.rows.last_mut() {
            l.open = true
        }
    }
    pub fn line(&self, i: usize) -> Option<&Line> {
        match self.rows.get(i) {
            Some(Row::Line(l)) => Some(l),
            _ => None,
        }
    }
    /// Lines that went next to lines that came: the words in which they differ.
    fn pair(&mut self) {
        let kind = |r: &Row| match r {
            Row::Line(l) => l.kind,
            Row::Gap(..) => Kind::Same,
        };
        let mut i = 0;
        while i < self.rows.len() {
            let run = |from: usize, k: Kind| {
                let more = self.rows[from..].iter().take_while(|r| kind(r) == k);
                from + more.count()
            };
            let mid = run(i, Kind::Old);
            let end = run(mid, Kind::New);
            let (a, b) = (mid - i, end - mid);
            if a > 0 && b > 0 && a.max(b) <= BLOCK {
                for (o, n) in pairs(&self.rows[i..mid], &self.rows[mid..end]) {
                    let (o, n) = (i + o, mid + n);
                    let text = |i: usize| self.line(i).map(|l| l.text.clone()).unwrap_or_default();
                    let (was, is) = bits(&text(o), &text(n));
                    for (at, bits) in [(o, was), (n, is)] {
                        if let Some(Row::Line(l)) = self.rows.get_mut(at) {
                            l.bits = bits
                        }
                    }
                }
            }
            i = end.max(i + 1)
        }
    }
}
/// Which line has become which: each takes the one that is most like it, and they stay in order.
fn pairs(old: &[Row], new: &[Row]) -> Vec<(usize, usize)> {
    let text = |r: &Row| match r {
        Row::Line(l) => l.text.clone(),
        Row::Gap(..) => "".into(),
    };
    let (old, new): (Vec<_>, Vec<_>) = (
        old.iter().map(text).collect(),
        new.iter().map(text).collect(),
    );
    if old.len() == new.len() {
        return (0..old.len()).map(|i| (i, i)).collect();
    }
    let mut out = vec![];
    let mut from = 0;
    for (i, o) in old.iter().enumerate() {
        let best = (from..new.len())
            .map(|n| (alike(o, &new[n]), n))
            .filter(|b| b.0 > 0.5)
            .max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
        if let Some((_, n)) = best {
            out.push((i, n));
            from = n + 1
        }
    }
    out
}
/// Words, and every other sign for itself.
fn pieces(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let n = match c {
            c if word(c) => rest.find(|c| !word(c)).unwrap_or(rest.len()),
            c if c.is_whitespace() => rest
                .find(|c: char| !c.is_whitespace())
                .unwrap_or(rest.len()),
            c => c.len_utf8(),
        };
        out.push(&rest[..n]);
        rest = &rest[n..]
    }
    out
}
fn same(ops: &[DiffOp], a: &[&str]) -> usize {
    ops.iter()
        .filter_map(|o| match o {
            DiffOp::Equal { old_index, len, .. } => Some(&a[*old_index..old_index + len]),
            _ => None,
        })
        .flatten()
        .map(|w| w.trim().len())
        .sum()
}
fn alike(a: &str, b: &str) -> f32 {
    if a.len().max(b.len()) > LONG {
        return 0.;
    }
    let (x, y) = (pieces(a), pieces(b));
    let ops = capture_diff_slices(Algorithm::Myers, &x, &y);
    let all = |p: &[&str]| p.iter().map(|w| w.trim().len()).sum::<usize>();
    2. * same(&ops, &x) as f32 / (all(&x) + all(&y)).max(1) as f32
}
/// The words that only one of two lines has. Nothing when they have little in common: then all of it is new.
fn bits(a: &str, b: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    if alike(a, b) < 0.4 {
        return (vec![], vec![]);
    }
    let (x, y) = (pieces(a), pieces(b));
    let ops = capture_diff_slices(Algorithm::Myers, &x, &y);
    let at = |p: &[&str]| -> Vec<usize> {
        let mut n = 0;
        let starts = p.iter().map(|w| {
            n += w.len();
            n - w.len()
        });
        let mut out: Vec<_> = starts.collect();
        out.push(p.iter().map(|w| w.len()).sum());
        out
    };
    let (ax, ay) = (at(&x), at(&y));
    let (mut was, mut is) = (vec![], vec![]);
    let put = |to: &mut Vec<Range<usize>>, r: Range<usize>, text: &str| {
        if r.is_empty() {
            return;
        }
        // a space between two words that are others is one of them
        match to.last_mut() {
            Some(l) if text[l.end..r.start].trim().is_empty() => l.end = r.end,
            _ => to.push(r),
        }
    };
    for o in &ops {
        if !matches!(o, DiffOp::Equal { .. }) {
            let (o, n) = (o.old_range(), o.new_range());
            put(&mut was, ax[o.start]..ax[o.end], a);
            put(&mut is, ay[n.start]..ay[n.end], b)
        }
    }
    (was, is)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n@@ -3,4 +3,5 @@ fn main() {\n same\n-    let x = one(1);\n+    let x = two(1);\n+    more();\n last\n \n@@ -40 +41 @@\n-old\n\\ No newline at end of file\n+--- new\n";

    fn told(d: &Diff) -> Vec<String> {
        let row = |r: &Row| match r {
            Row::Gap(n, t) => format!("~{n} {t}"),
            Row::Line(l) => {
                let sign = [' ', '-', '+'][l.kind as usize];
                format!("{}/{}{sign}{}", l.old, l.new, l.text)
            }
        };
        d.rows.iter().map(row).collect()
    }
    #[test]
    fn a_diff_has_lines_with_numbers() {
        let d = Diff::read(TEXT);
        assert_eq!(
            told(&d),
            [
                "~2 fn main() {",
                "3/3 same",
                "4/0-    let x = one(1);",
                "0/4+    let x = two(1);",
                "0/5+    more();",
                "5/6 last",
                "6/7 ",
                "~33 ",
                "40/0-old",
                "0/41+--- new",
            ]
        );
        assert_eq!(d.most, 41);
        assert!(d.line(8).unwrap().open && !d.line(9).unwrap().open);
    }
    #[test]
    fn a_new_file_begins_with_its_first_line() {
        let d = Diff::read("--- a\n+++ b\n@@ -0,0 +1,2 @@\n+one\n+two\n");
        assert_eq!(told(&d), ["0/1+one", "0/2+two"]);
        let d = Diff::read("@@ -1,2 +0,0 @@\n-one\n-two\n");
        assert_eq!(told(&d), ["1/0-one", "2/0-two"]);
        assert_eq!(Diff::read(""), Diff::default());
    }
    #[test]
    fn the_words_that_are_others_are_found() {
        let d = Diff::read(TEXT);
        let bit = |i: usize| {
            let l = d.line(i).unwrap();
            let all = l.bits.iter().map(|r| l.text[r.clone()].to_owned());
            all.collect::<Vec<_>>()
        };
        assert_eq!((bit(2), bit(3)), (vec!["one".into()], vec!["two".into()]));
        assert!(bit(4).is_empty());
        // one that has little to do with the other is new as a whole
        assert_eq!(bits("old", "--- new"), (vec![], vec![]));
        let (a, b) = bits("да, это слово", "да, то самое слово");
        assert_eq!((a.len(), b.len()), (1, 1));
        assert_eq!((&a[0], &b[0]), (&(6..12), &(6..21)));
    }
}
