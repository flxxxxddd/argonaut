//! an answer of a model: markdown, tables, formulas, code with its colours and a copy button
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::*;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::diagram::{self, Canvas, Stage};
use crate::formula::{self, Formula, find};
use crate::kit::{Btn, at, col, icon, look, measure, own, said, u};
use crate::look::Look;
use crate::marks::copy;
use crate::motion::{self, Ease, key};
use crate::words::{Inlay, Words, words};
use crate::{btn, code};

// ── what was written ──

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Style {
    bold: bool,
    slant: bool,
    struck: bool,
    code: bool,
}

/// a line of text and how its pieces look
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    text: String,
    styles: Vec<(Range<usize>, Style)>,
    links: Vec<(Range<usize>, SharedString)>,
    /// what in it is a formula, and the formula without its signs
    sums: Vec<(Range<usize>, SharedString)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Sign {
    Dot,
    Number(u64),
    Box(bool),
}

#[derive(Clone, Debug, PartialEq)]
enum Block {
    Text {
        line: Line,
        head: u8,
        /// how deep in lists, and the sign when it is the first of its item
        depth: usize,
        sign: Option<Sign>,
        quote: usize,
        /// it follows the one before it closely
        tight: bool,
    },
    Code {
        lang: String,
        text: String,
        depth: usize,
    },
    Table {
        rows: Vec<Vec<Line>>,
        sides: Vec<Alignment>,
    },
    /// a formula with lines of its own
    Sum {
        tex: String,
        raw: String,
        open: bool,
        depth: usize,
    },
    Rule,
}

impl Line {
    fn push(&mut self, t: &str, s: Style, link: Option<&SharedString>) {
        let r = self.text.len()..self.text.len() + t.len();
        if r.is_empty() {
            return;
        }
        self.text.push_str(t);
        match self.styles.last_mut() {
            Some((l, x)) if *x == s && l.end == r.start => l.end = r.end,
            _ => self.styles.push((r.clone(), s)),
        }
        if let Some(l) = link {
            match self.links.last_mut() {
                Some((x, y)) if y == l && x.end == r.start => x.end = r.end,
                _ => self.links.push((r, l.clone())),
            }
        }
    }
    fn sum(&mut self, f: &find::Found, s: Style) {
        let from = self.text.len();
        // in the middle of a line it is one line too
        self.push(&f.raw.replace('\n', " "), s, None);
        self.sums
            .push((from..self.text.len(), f.tex.clone().into()))
    }
    fn trim(&mut self) {
        let n = self.text.trim_end().len();
        self.text.truncate(n);
        self.styles.retain_mut(|(r, _)| {
            r.end = r.end.min(n);
            r.start < r.end
        });
        self.links.retain_mut(|(r, _)| {
            r.end = r.end.min(n);
            r.start < r.end
        });
    }
}

fn parse(source: &str) -> Vec<Block> {
    let mut out: Vec<Block> = vec![];
    let mut style = Style::default();
    let mut link: Option<SharedString> = None;
    let mut line = Line::default();
    let mut head = 0;
    let mut quote = 0;
    // the lists it is in, with the number of the next item
    let mut lists: Vec<Option<u64>> = vec![];
    let mut sign: Option<Sign> = None;
    let mut fence: Option<(String, String)> = None;
    let mut table: Option<(Vec<Vec<Line>>, Vec<Alignment>)> = None;
    let mut bold_before = false;
    fn close(
        out: &mut Vec<Block>,
        line: &mut Line,
        head: u8,
        depth: usize,
        sign: &mut Option<Sign>,
        quote: usize,
    ) {
        let mut l = std::mem::take(line);
        l.trim();
        if l.text.is_empty() && sign.is_none() {
            return;
        }
        let tight = depth > 0
            && matches!(out.last(), Some(Block::Text { depth, head: 0, .. }) if *depth > 0);
        out.push(Block::Text {
            line: l,
            head,
            depth,
            sign: sign.take(),
            quote,
            tight,
        })
    }
    let (source, sums) = find::take(source);
    let written = |t: &str| find::written(t, &sums).into_owned();
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for e in Parser::new_ext(&source, options) {
        if let Some((_, text)) = &mut fence {
            match e {
                Event::Text(t) => text.push_str(&written(&t)),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, mut text) = fence.take().unwrap();
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    let depth = lists.len();
                    out.push(if lang == "math" {
                        Block::Sum {
                            tex: text.trim().into(),
                            raw: text,
                            open: false,
                            depth,
                        }
                    } else {
                        Block::Code { lang, text, depth }
                    })
                }
                _ => {}
            }
            continue;
        }
        macro_rules! close {
            () => {
                close(&mut out, &mut line, head, lists.len(), &mut sign, quote)
            };
        }
        match e {
            Event::Start(t) => match t {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => {
                    close!();
                    head = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    };
                }
                Tag::BlockQuote(_) => {
                    close!();
                    quote += 1
                }
                Tag::CodeBlock(kind) => {
                    close!();
                    let lang = match kind {
                        CodeBlockKind::Fenced(l) => {
                            l.split_whitespace().next().unwrap_or("").to_lowercase()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    fence = Some((lang, String::new()))
                }
                Tag::List(from) => {
                    close!();
                    lists.push(from)
                }
                Tag::Item => {
                    close!();
                    sign = Some(match lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            Sign::Number(*n - 1)
                        }
                        _ => Sign::Dot,
                    })
                }
                Tag::Table(sides) => {
                    close!();
                    table = Some((vec![], sides))
                }
                Tag::TableHead | Tag::TableRow => {
                    if let Some((rows, _)) = &mut table {
                        rows.push(vec![])
                    }
                }
                Tag::TableCell => line = Line::default(),
                Tag::Emphasis => style.slant = true,
                Tag::Strong => {
                    bold_before = style.bold;
                    style.bold = true
                }
                Tag::Strikethrough => style.struck = true,
                // a picture from the net is never loaded: that would tell where the answer was read
                Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => {
                    link = Some(written(&dest_url).into())
                }
                _ => {}
            },
            Event::End(t) => match t {
                TagEnd::Paragraph => close!(),
                TagEnd::Heading(_) => {
                    close!();
                    head = 0
                }
                TagEnd::BlockQuote(_) => {
                    close!();
                    quote -= 1
                }
                TagEnd::Item => close!(),
                TagEnd::List(_) => {
                    close!();
                    lists.pop();
                }
                TagEnd::TableCell => {
                    if let Some(row) = table.as_mut().and_then(|t| t.0.last_mut()) {
                        line.trim();
                        row.push(std::mem::take(&mut line))
                    }
                }
                TagEnd::Table => {
                    if let Some((rows, sides)) = table.take() {
                        out.push(Block::Table { rows, sides })
                    }
                }
                TagEnd::Emphasis => style.slant = false,
                TagEnd::Strong => style.bold = bold_before,
                TagEnd::Strikethrough => style.struck = false,
                TagEnd::Link | TagEnd::Image => link = None,
                _ => {}
            },
            Event::Text(t) => {
                for p in find::pieces(&t) {
                    let n = match p {
                        Ok(t) => {
                            // the line goes on after a formula that had its own
                            let t = match out.last() {
                                Some(Block::Sum { .. }) if line.text.is_empty() => t.trim_start(),
                                _ => t,
                            };
                            line.push(t, style, link.as_ref());
                            continue;
                        }
                        Err(n) => n,
                    };
                    let Some(f) = sums.get(n) else {
                        continue;
                    };
                    if !f.wide || table.is_some() {
                        line.sum(f, style);
                        continue;
                    }
                    close!();
                    out.push(Block::Sum {
                        tex: f.tex.clone(),
                        raw: f.raw.clone(),
                        open: f.open,
                        depth: lists.len(),
                    })
                }
            }
            Event::Code(t) => line.push(
                &written(&t),
                Style {
                    code: true,
                    ..style
                },
                link.as_ref(),
            ),
            Event::Html(t) | Event::InlineHtml(t) => match t.trim() {
                "<br>" | "<br/>" | "<br />" => line.push("\n", style, None),
                _ => line.push(&written(&t), style, None),
            },
            // after a formula that had its own lines
            Event::SoftBreak if line.text.is_empty() => {}
            Event::SoftBreak => line.push(if quote > 0 { "\n" } else { " " }, style, link.as_ref()),
            Event::HardBreak => line.push("\n", style, None),
            Event::Rule => {
                close!();
                out.push(Block::Rule)
            }
            Event::TaskListMarker(on) => sign = Some(Sign::Box(on)),
            _ => {}
        }
    }
    if let Some((lang, text)) = fence {
        out.push(Block::Code {
            lang,
            text,
            depth: lists.len(),
        })
    }
    close(&mut out, &mut line, head, lists.len(), &mut sign, quote);
    out
}

fn parsed(source: &str) -> Rc<Vec<Block>> {
    thread_local! {
        static DONE: RefCell<HashMap<u64, Rc<Vec<Block>>>> = RefCell::default();
    }
    let k = key(source);
    DONE.with_borrow_mut(|done| {
        if let Some(x) = done.get(&k) {
            return x.clone();
        }
        if done.len() > 300 {
            done.clear()
        }
        let x = Rc::new(parse(source));
        done.insert(k, x.clone());
        x
    })
}

/// The words of an answer without their marks, one text after the other as they are drawn.
pub fn plain(source: &str) -> Vec<String> {
    parsed(source)
        .iter()
        .flat_map(|b| match b {
            Block::Text { line, .. } => vec![line.text.clone()],
            Block::Code { text, .. } => vec![text.clone()],
            Block::Table { rows, sides } => rows
                .iter()
                .flat_map(|r| r.iter().take(sides.len()).map(|c| c.text.clone()))
                .collect(),
            Block::Sum { raw, .. } => vec![raw.clone()],
            Block::Rule => vec![],
        })
        .collect()
}

/// A text of an answer that can be read aloud, and which one it is when they are drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Spoken {
    pub order: usize,
    pub text: String,
    /// its number in a list
    pub number: Option<u64>,
    pub head: bool,
    /// what is said of it, when that is more than what stands there: the first cell of a table speaks for its line
    pub row: Option<String>,
}
/// So many cells of a table can be listened to.
const CELLS: usize = 24;
/// What of it can be read aloud. Code, pictures, large tables and formulas are to be looked at. A formula in a line is
/// blank, but for the name of a variable, so places in the text are the same.
pub fn aloud(source: &str) -> Vec<Spoken> {
    let words = |l: &Line| {
        let mut text = l.text.clone();
        for (r, tex) in &l.sums {
            let name = tex.trim();
            let simple = name.len() <= 3 && name.chars().all(char::is_alphanumeric);
            let mut blank = " ".repeat(r.len());
            if simple && let Some(at) = l.text[r.clone()].find(name) {
                blank.replace_range(at..at + name.len(), name)
            }
            text.replace_range(r.clone(), &blank)
        }
        text
    };
    let mut out = vec![];
    for (i, b) in parsed(source).iter().enumerate() {
        match b {
            Block::Text {
                line, head, sign, ..
            } => out.push(Spoken {
                order: i * 4096,
                text: words(line),
                number: match sign {
                    Some(Sign::Number(n)) => Some(*n),
                    _ => None,
                },
                head: *head > 0,
                row: None,
            }),
            Block::Table { rows, sides } if rows.len() * sides.len() <= CELLS => {
                let names: Vec<_> = rows.iter().take(1).flatten().map(words).collect();
                for (r, row) in rows.iter().enumerate().skip(1) {
                    let cells: Vec<_> = row.iter().take(sides.len()).map(words).collect();
                    let text = cells.first().cloned().unwrap_or_default();
                    out.push(Spoken {
                        order: i * 4096 + 1 + r * sides.len(),
                        row: Some(told(&names, &cells)),
                        text,
                        number: None,
                        head: false,
                    })
                }
            }
            _ => {}
        }
    }
    out
}
/// A line of a table the way one would say it: `build. before: an error, now: 12 s`
fn told(names: &[String], cells: &[String]) -> String {
    let says = |t: &String| t.contains(char::is_alphanumeric);
    let first = cells.first().filter(|t| says(t));
    let rest: Vec<_> = (1..cells.len())
        .filter(|c| says(&cells[*c]))
        .map(|c| match names.get(c).filter(|n| says(n)) {
            Some(n) => format!("{}: {}", n.trim(), cells[c].trim()),
            None => cells[c].trim().into(),
        })
        .collect();
    let first = first.map(|f| f.trim().to_owned());
    let all: Vec<_> = first
        .into_iter()
        .chain((!rest.is_empty()).then(|| rest.join(", ")))
        .collect();
    all.join(". ")
}
/// What comes last in it: another text, or something that is not read.
pub fn ends_aloud(source: &str) -> bool {
    let all = parsed(source);
    matches!(all.last(), Some(Block::Text { .. } | Block::Table { .. }))
}

// ── how it looks ──

/// links that may be opened, and nothing else
pub fn open(link: &str, _: &mut Window, cx: &mut App) {
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| link.starts_with(p))
    {
        cx.open_url(link)
    }
}

fn dress(line: &Line, base: Hsla, weight: FontWeight, l: &Look) -> Vec<TextRun> {
    let mut cuts: Vec<usize> = line
        .styles
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .chain(line.links.iter().flat_map(|(r, _)| [r.start, r.end]))
        .chain([0, line.text.len()])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .map(|w| {
            let (a, z) = (w[0], w[1]);
            let s = line
                .styles
                .iter()
                .find(|(r, _)| r.start <= a && z <= r.end)
                .map_or(Style::default(), |x| x.1);
            let linked = line.links.iter().any(|(r, _)| r.start <= a && z <= r.end);
            let mut f = font(if s.code { l.mono.clone() } else { l.ui.clone() });
            // the font has no slanted letters: what is stressed is also a little heavier
            f.weight = match (s.bold, s.slant) {
                (true, _) => FontWeight::BOLD,
                (_, true) if weight < FontWeight::BOLD => FontWeight::SEMIBOLD,
                _ => weight,
            };
            f.style = if s.slant {
                FontStyle::Italic
            } else {
                FontStyle::Normal
            };
            TextRun {
                len: z - a,
                font: f,
                color: if linked || s.code { l.accent } else { base },
                background_color: s.code.then(|| l.fg.alpha(0.08)),
                underline: linked.then(|| UnderlineStyle {
                    color: Some(l.accent.alpha(0.5)),
                    thickness: px(1.),
                    wavy: false,
                }),
                strikethrough: s.struck.then_some(StrikethroughStyle {
                    color: None,
                    thickness: px(1.),
                }),
            }
        })
        .collect()
}

/// how the words of a line are drawn
#[derive(Clone, Copy)]
struct Hand {
    size: f32,
    weight: FontWeight,
    ink: Hsla,
    /// it is being written: a formula comes into its place from its beginning
    live: bool,
}

/// A space that does not end a line, and one that may.
const KEPT: char = '\u{a0}';

/// A formula in the empty space it needs. `from` is where that begins, in what is drawn and in what is said.
fn inlay(
    f: Rc<Formula>,
    from: (usize, usize),
    says: usize,
    em: Pixels,
    cell: Pixels,
    ink: Hsla,
) -> (String, Inlay) {
    let pieces = f.pieces();
    let n = |x: f32| em * x / cell;
    let all = (n(f.wide).ceil() as usize).max(pieces.len());
    // the cell a piece begins in, each has at least one
    let mut begin = vec![0];
    for (i, p) in pieces.iter().enumerate().skip(1) {
        let at = (n(p.start).round() as usize).clamp(begin[i - 1] + 1, all - (pieces.len() - i));
        begin.push(at)
    }
    let mut space = String::new();
    let mut cells = vec![];
    for i in 0..all {
        if begin.contains(&i) {
            cells.push(from.0 + space.len())
        }
        space.push(if begin.contains(&(i + 1)) { ' ' } else { KEPT })
    }
    let it = Inlay {
        at: from.0..from.0 + space.len(),
        told: from.1..from.1 + says,
        formula: f,
        cells,
        cell,
        em,
        ink,
        shown: 1.,
    };
    (space, it)
}
/// A line with empty space for its formulas.
fn laid(line: &Line, hand: Hand, l: &Look, window: &Window) -> Option<(Line, Vec<Inlay>)> {
    if line.sums.is_empty() {
        return None;
    }
    let size = at(hand.size, window);
    let cell = space(size, hand.weight, l, window)?;
    let mut out = Line::default();
    let mut all: Vec<Inlay> = vec![];
    // what was before a place, and how much it has moved
    let mut moved: Vec<(Range<usize>, Range<usize>)> = vec![];
    let mut done = 0;
    for (r, tex) in &line.sums {
        let Some(f) = formula::formula(tex, false) else {
            continue;
        };
        out.text.push_str(&line.text[done..r.start]);
        done = r.end;
        let linked = line.links.iter().any(|(x, _)| x.contains(&r.start));
        let ink = if linked { l.accent } else { hand.ink };
        let em = size * formula::SIZE;
        let (space, i) = inlay(f, (out.text.len(), r.start), r.len(), em, cell, ink);
        out.text.push_str(&space);
        moved.push((r.clone(), i.at.clone()));
        all.push(i)
    }
    out.text.push_str(&line.text[done..]);
    let to = |i: usize| {
        let before = moved.iter().rev().find(|(r, _)| r.start <= i);
        match before {
            Some((r, _)) if r.start == i => before.map_or(i, |(_, a)| a.start),
            Some((r, a)) => (i + a.end).saturating_sub(r.end).max(a.start),
            None => i,
        }
    };
    let all_to = |r: &Range<usize>| to(r.start)..to(r.end);
    out.styles = line.styles.iter().map(|(r, s)| (all_to(r), *s)).collect();
    out.links = line
        .links
        .iter()
        .map(|(r, s)| (all_to(r), s.clone()))
        .collect();
    Some((out, all))
}
fn face(weight: FontWeight, l: &Look) -> Font {
    Font {
        weight,
        ..font(l.ui.clone())
    }
}
fn space(size: Pixels, weight: FontWeight, l: &Look, window: &Window) -> Option<Pixels> {
    let t = window.text_system();
    let id = t.resolve_font(&face(weight, l));
    let w = t.advance(id, size, KEPT).ok()?.width;
    (w > px(0.5)).then_some(w)
}
/// How high a line has to be for a formula in it not to touch its neighbours.
fn tall(all: &[Inlay], hand: Hand, least: f32, l: &Look, window: &Window) -> Pixels {
    let t = window.text_system();
    let size = at(hand.size, window);
    let id = t.resolve_font(&face(hand.weight, l));
    let (up, down) = (t.ascent(id, size), t.descent(id, size).abs());
    all.iter().fold(size * least, |high, i| {
        let more = (i.em * i.formula.high - up).max(i.em * i.formula.deep - down);
        high.max(up + down + more * 2. + at(3., window))
    })
}

/// The words of a line, and how high a line of them is: `least` of their size, or more for a formula.
fn text(
    line: &Line,
    hand: Hand,
    least: f32,
    (group, order): (u64, usize),
    l: &Look,
    window: &Window,
) -> (Words, Pixels) {
    let Some((drawn, mut all)) = laid(line, hand, l, window) else {
        let w = words(line.text.clone(), group, order)
            .runs(dress(line, hand.ink, hand.weight, l))
            .links(line.links.clone(), open);
        return (w, at(hand.size, window) * least);
    };
    for i in &mut all {
        let k = key(("formula", group, order, i.told.start));
        let first = if hand.live { 0. } else { 1. };
        i.shown = motion::go_from(k, first, 1., 420., Ease::Out)
    }
    let high = tall(&all, hand, least, l, window);
    let w = words(drawn.text.clone(), group, order)
        .runs(dress(&drawn, hand.ink, hand.weight, l))
        .links(drawn.links, open)
        .inlays(all, line.text.clone());
    (w, high)
}

/// says that there is more to the side
fn bar(scroll: &ScrollHandle, l: &Look) -> Option<Div> {
    let (seen, more) = (scroll.bounds().size.width, scroll.max_offset().x);
    if more <= px(1.) || seen <= px(0.) {
        return None;
    }
    let part = seen / (seen + more);
    let from = -scroll.offset().x / (seen + more);
    Some(
        div()
            .absolute()
            .bottom(u(4.))
            .left(u(16.))
            .right(u(16.))
            .h(u(3.))
            .child(
                div()
                    .absolute()
                    .left(relative(from))
                    .w(relative(part))
                    .h_full()
                    .rounded_full()
                    .bg(l.outline.alpha(0.7)),
            ),
    )
}

fn sheet(l: &Look) -> Div {
    div()
        .relative()
        .w_full()
        .min_w_0()
        .rounded(u(l.round(16.)))
        .overflow_hidden()
}

#[derive(IntoElement)]
pub struct Prose {
    id: ElementId,
    text: SharedString,
    live: bool,
    size: f32,
    color: Option<Hsla>,
}
/// `live`: it is being written
pub fn prose(id: impl Into<ElementId>, text: impl Into<SharedString>, live: bool) -> Prose {
    Prose {
        id: id.into(),
        text: text.into(),
        live,
        size: 14.,
        color: None,
    }
}
impl Prose {
    pub fn size(mut self, n: f32) -> Self {
        self.size = n;
        self
    }
    pub fn color(mut self, c: Hsla) -> Self {
        self.color = Some(c);
        self
    }
}

impl RenderOnce for Prose {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let group = own(&self.id, window);
        let blocks = parsed(&self.text);
        let last = blocks.len().saturating_sub(1);
        let base = self.color.unwrap_or(l.fg);
        let mut page = col().id(self.id).w_full().min_w_0().text_size(u(self.size));
        for (i, b) in blocks.iter().enumerate() {
            let order = i * 4096;
            let pen = self.live && i == last;
            let gap = match b {
                _ if i == 0 => 0.,
                Block::Text { tight: true, .. } => 5.,
                Block::Text { head: 1..=3, .. } => 16.,
                _ => 10.,
            };
            let d: AnyElement = match b {
                Block::Text {
                    line,
                    head,
                    depth,
                    sign,
                    quote,
                    ..
                } => {
                    let (k, weight) = match head {
                        1 => (1.5, FontWeight::BOLD),
                        2 => (1.28, FontWeight::BOLD),
                        3 => (1.12, FontWeight::BOLD),
                        4 => (1., FontWeight::BOLD),
                        _ => (1., FontWeight::MEDIUM),
                    };
                    let ink = if *quote > 0 { l.muted } else { base };
                    let hand = Hand {
                        size: self.size * k,
                        weight,
                        ink,
                        live: self.live,
                    };
                    let least = if *head > 0 { 1.3 } else { 1.5 };
                    let (words, high) = text(line, hand, least, (group, order), &l, window);
                    let words = words.pen(pen);
                    div()
                        .flex()
                        .min_w_0()
                        .pl(u(20. * depth.saturating_sub(1) as f32))
                        .when(*depth > 0, |d| {
                            let c = div()
                                .flex_none()
                                .w(u(match sign {
                                    Some(Sign::Number(n)) if *n > 99 => 34.,
                                    Some(Sign::Number(n)) if *n > 9 => 28.,
                                    _ => 22.,
                                }))
                                .line_height(high);
                            // the sign stands in the middle of the first line
                            let middle = |half: f32| high / 2. - at(half, window);
                            d.child(match sign {
                                Some(Sign::Dot) => c.child(
                                    div()
                                        .mt(middle(2.5))
                                        .ml(u(5.))
                                        .size(u(5.))
                                        .rounded_full()
                                        .bg(l.accent),
                                ),
                                Some(Sign::Number(n)) => c
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(l.accent)
                                    .child(format!("{n}.")),
                                Some(Sign::Box(on)) => c.child(
                                    div()
                                        .mt(middle(7.))
                                        .size(u(14.))
                                        .rounded(u(4.))
                                        .border_1()
                                        .border_color(if *on { l.accent } else { l.outline })
                                        .when(*on, |d| {
                                            d.bg(l.accent).child(icon("check", 12., l.accent_fg))
                                        }),
                                ),
                                None => c,
                            })
                        })
                        .children((0..*quote).map(|_| {
                            div()
                                .flex_none()
                                .w(u(3.))
                                .mr(u(12.))
                                .rounded_full()
                                .bg(l.accent.alpha(0.5))
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(u(self.size * k))
                                .line_height(high)
                                .child(words),
                        )
                        .into_any_element()
                }
                Block::Rule => div().h(px(1.)).w_full().bg(l.line).into_any_element(),
                Block::Code { lang, text, depth } => {
                    let written = pen && !ends(&self.text);
                    let d = div().pl(u(22. * *depth as f32));
                    if diagram::is(lang) {
                        let live = (written, self.live);
                        d.child(drawn(i, text, live, group, order, &l, window, cx))
                    } else {
                        let code = Fence::new(i, lang, text, group, order);
                        d.child(fenced(code, &l, window, cx))
                    }
                    .into_any_element()
                }
                Block::Table { rows, sides } => {
                    table(i, rows, sides, group, order, base, &l, window, cx).into_any_element()
                }
                Block::Sum {
                    tex,
                    raw,
                    open,
                    depth,
                } => {
                    let f = if *open {
                        formula::so_far(tex)
                    } else {
                        formula::formula(tex, true)
                    };
                    let hand = Hand {
                        size: self.size,
                        weight: FontWeight::MEDIUM,
                        ink: base,
                        live: self.live,
                    };
                    let d = div().pl(u(22. * *depth as f32));
                    match f {
                        Some(f) => {
                            d.child(sum(i, f, raw, tex, hand, pen, group, order, &l, window, cx))
                        }
                        // it has only begun
                        None if *open => d.child(words("", group, order).pen(pen)),
                        None => {
                            let code = Fence::new(i, "latex", raw, group, order);
                            d.child(fenced(code, &l, window, cx))
                        }
                    }
                    .into_any_element()
                }
            };
            page = page.child(div().w_full().min_w_0().mt(u(gap)).child(d))
        }
        // nothing yet but the pen
        if blocks.is_empty() && self.live {
            page = page.child(words("", group, 0).pen(true))
        }
        page
    }
}

/// A formula in the middle of its own lines.
#[allow(clippy::too_many_arguments)]
fn sum(
    i: usize,
    f: Rc<Formula>,
    raw: &str,
    tex: &str,
    hand: Hand,
    pen: bool,
    group: u64,
    order: usize,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let scroll = window
        .use_keyed_state(("sum-scroll", i), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let size = at(hand.size, window);
    let cell = space(size, hand.weight, l, window).unwrap_or(size * 0.25);
    let em = size * formula::SIZE * 1.06;
    let (space, inlay) = inlay(f, (0, 0), raw.len(), em, cell, hand.ink);
    let all = vec![inlay];
    let high = tall(&all, hand, 1.5, l, window);
    let run = TextRun {
        len: space.len(),
        font: face(hand.weight, l),
        color: hand.ink,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let it = words(space, group, order)
        .runs(vec![run])
        .inlays(all, raw.to_string())
        .within(&scroll)
        .pen(pen);
    let name = SharedString::from(format!("sum-{group}-{i}"));
    div()
        .group(name.clone())
        .relative()
        .w_full()
        .min_w_0()
        .child(
            div()
                .id(("sum", i))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .py(u(6.))
                .text_size(size)
                .line_height(high)
                .whitespace_nowrap()
                .child(
                    div()
                        .flex()
                        .min_w_full()
                        .child(div().flex_1())
                        .child(div().flex_none().child(it))
                        .child(div().flex_1()),
                ),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .right_0()
                .opacity(0.)
                .group_hover(name, |d| d.opacity(1.))
                .child(copy(("copy-sum", i), tex.to_string())),
        )
        .children(bar(&scroll, l))
}

/// the fence after a code has come, so all of it is there
fn ends(source: &str) -> bool {
    let s = source.trim_end();
    s.ends_with("```") || s.ends_with("~~~")
}

/// A picture of what is written there. While it is being written one sees the code, then it is drawn bit by bit.
#[allow(clippy::too_many_arguments)]
fn drawn(
    i: usize,
    text: &str,
    (written, live): (bool, bool),
    group: u64,
    order: usize,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let code = Fence::new(i, "mermaid", text, group, order);
    // it was seen being written, so it is seen being drawn also when the answer ends with it
    let seen = window.use_keyed_state(("diagram-seen", i), cx, |_, _| false);
    if written {
        seen.update(cx, |s, _| *s = true);
        return fenced(code, l, window, cx).into_any_element();
    }
    let d = match diagram::drawing(text, cx) {
        Stage::Done(d) => d,
        Stage::Working => return fenced(code, l, window, cx).into_any_element(),
        Stage::Wrong(why) => {
            return fenced(code.note(why), l, window, cx).into_any_element();
        }
    };
    let first = if live || *seen.read(cx) { 0. } else { 1. };
    let k = key(("diagram", group, order));
    let shown = motion::go_from(k, first, 1., diagram::takes(&d), Ease::Linear);
    let grown = motion::go_from(key((k, "grown")), first, 1., 420., Ease::Quint);
    let raw = window.use_keyed_state(("diagram-raw", i), cx, |_, _| false);
    let coded = *raw.read(cx);
    let flip = move |to: bool| {
        let raw = raw.clone();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            raw.update(cx, |r, cx| {
                *r = to;
                cx.notify()
            })
        }
    };
    // one of them goes while the other comes
    let turned = motion::turn(key((k, "raw")), coded, 260., Ease::Out);
    if coded {
        let back = btn(("diagram-back", i))
            .icon("sitemap", 15.)
            .square(30.)
            .bare()
            .about("as a picture")
            .on_click(flip(false));
        let code = fenced(code.extra(back), l, window, cx);
        return div().opacity(turned).child(code).into_any_element();
    }
    let canvas = window
        .use_keyed_state(("diagram-canvas", i), cx, |_, _| Canvas::default())
        .read(cx)
        .clone();
    let scroll = window
        .use_keyed_state(("diagram-scroll", i), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let source = SharedString::from(text.to_string());
    let name = SharedString::from(format!("diagram-{group}-{i}"));
    let least = d.wide * diagram::LEAST;
    // as high as the code that stood there
    let was = text.lines().count() as f32 * 18.9 + 20.;
    let plate = diagram::plate(d, source.clone(), canvas, k, shown).grows(was, grown);
    let wish = source.clone();
    let tools = div()
        .absolute()
        .top(u(6.))
        .right(u(6.))
        .flex()
        .rounded(u(l.round(10.)))
        .bg(diagram::sheet(l).alpha(0.92))
        .opacity(0.)
        .group_hover(name.clone(), |d| d.opacity(1.))
        .child(
            btn(("diagram-code", i))
                .icon("code", 15.)
                .square(30.)
                .bare()
                .about("as it is written")
                .on_click(flip(true)),
        )
        .child(
            btn(("diagram-large", i))
                .icon("maximize", 15.)
                .square(30.)
                .bare()
                .about("seen large")
                .on_click(move |_, w, cx| diagram::large(wish.clone(), w, cx)),
        )
        .child(copy(("copy-diagram", i), source.clone()));
    sheet(l)
        .group(name)
        .bg(diagram::sheet(l))
        .border_1()
        .border_color(l.line)
        .opacity(1. - turned)
        .child(
            div()
                .id(("diagram", i))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .py(u(16.))
                .cursor_pointer()
                .on_click(move |_, w, cx| diagram::large(source.clone(), w, cx))
                .child(
                    // no smaller than it can be read
                    div().w_full().min_w(u(least + 32.)).px(u(16.)).child(plate),
                ),
        )
        .child(tools)
        .children(bar(&scroll, l))
        .into_any_element()
}

/// Code, and what there is to say about it.
struct Fence<'a> {
    i: usize,
    lang: &'a str,
    text: &'a str,
    group: u64,
    order: usize,
    note: Option<SharedString>,
    extra: Option<Btn>,
}
impl<'a> Fence<'a> {
    fn new(i: usize, lang: &'a str, text: &'a str, group: u64, order: usize) -> Self {
        Fence {
            i,
            lang,
            text,
            group,
            order,
            note: None,
            extra: None,
        }
    }
    /// why it is not what it could be
    fn note(mut self, why: SharedString) -> Self {
        self.note = Some(why);
        self
    }
    fn extra(mut self, b: Btn) -> Self {
        self.extra = Some(b);
        self
    }
}
fn fenced(f: Fence, l: &Look, window: &mut Window, cx: &mut App) -> Div {
    let Fence {
        i,
        lang,
        text,
        group,
        order,
        note,
        extra,
    } = f;
    let scroll = window
        .use_keyed_state(("code-scroll", i), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    let name = if lang.is_empty() { "code" } else { lang };
    sheet(l)
        .bg(if l.glass { l.bg.alpha(0.5) } else { l.bg_alt })
        .border_1()
        .border_color(l.line)
        .child(
            div()
                .h(u(38.))
                .pl(u(16.))
                .pr(u(6.))
                .flex()
                .items_center()
                .gap(u(10.))
                .child(
                    said(name.to_string())
                        .flex_none()
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
                .child(div().flex_1().min_w_0().children(note.map(|n| {
                    said(format!("cannot be drawn: {n}"))
                        .text_size(u(12.))
                        .text_color(l.amber)
                        .truncate()
                })))
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .children(extra)
                        .child(copy(("copy", i), text.to_string())),
                ),
        )
        .child(
            div()
                .id(("code", i))
                .mx(u(16.))
                .mb(u(14.))
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .font_family(l.mono.clone())
                .font_weight(FontWeight::NORMAL)
                .text_size(u(13.))
                .line_height(relative(1.45))
                .text_color(l.fg)
                .whitespace_nowrap()
                .child(
                    div().flex().child(
                        div().flex_none().child(
                            words(text.to_string(), group, order)
                                .within(&scroll)
                                .highlights(code::highlights(text, lang, l)),
                        ),
                    ),
                ),
        )
        .children(bar(&scroll, l))
}

#[allow(clippy::too_many_arguments)]
fn table(
    i: usize,
    rows: &[Vec<Line>],
    sides: &[Alignment],
    group: u64,
    order: usize,
    base: Hsla,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let scroll = window
        .use_keyed_state(("table-scroll", i), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
    // as wide as the words want, up to a limit; they share what is left
    let wide: Vec<f32> = (0..sides.len())
        .map(|c| {
            rows.iter()
                .enumerate()
                .filter_map(|(r, row)| {
                    let w = if r == 0 {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    };
                    let line = row.get(c)?;
                    let hand = Hand {
                        size: 13.,
                        weight: w,
                        ink: base,
                        live: false,
                    };
                    let drawn = laid(line, hand, l, window);
                    let t = drawn.as_ref().map_or(&line.text, |d| &d.0.text);
                    t.lines()
                        .map(|t| measure(t, 13., w, window))
                        .reduce(f32::max)
                })
                .fold(0., f32::max)
                + 32.
        })
        .collect();
    let least: f32 = wide.iter().map(|w| w.min(150.)).sum();
    let grid = col()
        .min_w(u(least))
        .w_full()
        .children(rows.iter().enumerate().map(|(r, row)| {
            div()
                .flex()
                .w_full()
                .when(r > 0, |d| d.border_t_1().border_color(l.line))
                .children(sides.iter().enumerate().map(|(c, side)| {
                    let w = wide[c].min(260.);
                    let cell = row.get(c).cloned().unwrap_or_default();
                    let (ink, weight) = if r == 0 {
                        (l.accent, FontWeight::BOLD)
                    } else {
                        (base, FontWeight::MEDIUM)
                    };
                    let hand = Hand {
                        size: 13.,
                        weight,
                        ink,
                        live: false,
                    };
                    let order = order + 1 + r * sides.len() + c;
                    let (words, high) = text(&cell, hand, 1.4, (group, order), l, window);
                    let mut d = div()
                        .flex_grow(w)
                        .flex_shrink(1.)
                        .flex_basis(u(w))
                        .min_w(u(wide[c].min(150.)))
                        .px(u(15.))
                        .py(u(9.))
                        .text_size(u(13.))
                        .line_height(high)
                        .child(words.within(&scroll));
                    d = match side {
                        Alignment::Right => d.text_right(),
                        Alignment::Center => d.text_center(),
                        _ => d,
                    };
                    d
                }))
        }));
    sheet(l)
        .bg(l.card)
        .child(
            div()
                .id(("table", i))
                .w_full()
                .overflow_x_scroll()
                .track_scroll(&scroll)
                .child(grid),
        )
        .children(bar(&scroll, l))
}

type Told = Rc<dyn Fn(&mut Window, &mut App)>;
/// printed text or a change in a box of its own: long ones scroll, or open whole
#[derive(IntoElement)]
pub struct Paper {
    id: ElementId,
    text: SharedString,
    lang: SharedString,
    most: f32,
    ink: Option<Hsla>,
    size: f32,
    grows: Option<Told>,
}
pub fn paper(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    lang: impl Into<SharedString>,
) -> Paper {
    Paper {
        id: id.into(),
        text: text.into(),
        lang: lang.into(),
        most: 340.,
        ink: None,
        size: 12.,
        grows: None,
    }
}
impl Paper {
    pub fn most(mut self, n: f32) -> Self {
        self.most = n;
        self
    }
    pub fn ink(mut self, c: Hsla, size: f32) -> Self {
        (self.ink, self.size) = (Some(c), size);
        self
    }
    /// before it opens: whoever scrolls may hold the place
    pub fn on_grow(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.grows = Some(Rc::new(f));
        self
    }
}
impl RenderOnce for Paper {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let full = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        // two of them stand below each other in a step, and each knows its own length
        let own_scroll = SharedString::from(format!("{}-scroll", self.id));
        let scroll = window
            .use_keyed_state(own_scroll, cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        let open = *full.read(cx);
        // how tall all of it is, known from the last time it was drawn
        let tall = f32::from(scroll.max_offset().y + scroll.bounds().size.height)
            / f32::from(at(1., window))
            + 20.;
        let long = tall > self.most + 1.;
        let high = motion::go(
            key((k, "high")),
            if open { tall.max(self.most) } else { self.most },
            260.,
            Ease::Out,
        );
        let turn = motion::turn(key((k, "turn")), open, 300., Ease::Back(1.7));
        let grows = self.grows;
        div()
            .id(self.id)
            .w_full()
            .min_w_0()
            .relative()
            .rounded(u(l.round(12.)))
            .bg(l.control)
            .child(
                div()
                    .id("paper")
                    .max_h(u(high))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .py(u(10.))
                    .pl(u(12.))
                    .pr(u(40.))
                    .font_family(l.mono.clone())
                    .font_weight(FontWeight::NORMAL)
                    .text_size(u(self.size))
                    .line_height(relative(1.45))
                    .text_color(self.ink.unwrap_or(l.muted))
                    .child(
                        words(self.text.clone(), k, 0)
                            .within(&scroll)
                            .highlights(code::highlights(&self.text, &self.lang, &l)),
                    ),
            )
            .child(
                col()
                    .absolute()
                    .top(u(3.))
                    .right(u(4.))
                    .child(copy("copy", self.text.clone()))
                    .when(long, |d| {
                        d.child(
                            btn("whole")
                                .icon("chevron-down", 15.)
                                .turned(180. * turn)
                                .square(30.)
                                .bare()
                                .about(if open {
                                    "make it small"
                                } else {
                                    "show all of it"
                                })
                                .on_click(move |_, w, cx| {
                                    if let Some(f) = &grows {
                                        f(w, cx)
                                    }
                                    full.update(cx, |x, cx| {
                                        *x = !*x;
                                        cx.notify()
                                    })
                                }),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn plain(b: &Block) -> String {
        match b {
            Block::Text {
                line, sign, depth, ..
            } => format!("{}{:?}{}", depth, sign, line.text),
            Block::Code { lang, text, .. } => format!("{lang}:{text}"),
            Block::Table { rows, .. } => rows
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| c.text.as_str())
                        .collect::<Vec<_>>()
                        .join("|")
                })
                .collect::<Vec<_>>()
                .join("/"),
            Block::Sum { tex, open, .. } => format!("sum{}:{tex}", if *open { "…" } else { "" }),
            Block::Rule => "---".into(),
        }
    }

    #[test]
    fn formulas_stand_in_lines_and_between_them() {
        let v: Vec<_> = parse(
            "так $x_1*y*$ и `$z$`\n\nthen\n$$\n- a\n+ b\n$$\nand on\n\n1. one \\[c\\] two\n\n| $|x|$ | b |\n|--|--|\n| 1 | 2 |\n\n```math\nq\n```\n$$ \\frac{1",
        )
        .iter()
        .map(plain)
        .collect();
        assert_eq!(
            v,
            [
                "0Noneтак $x_1*y*$ и $z$",
                "0Nonethen",
                "sum:- a\n+ b",
                "0Noneand on",
                "1Some(Number(1))one",
                "sum:c",
                "1Nonetwo",
                "$|x|$|b/1|2",
                "sum:q",
                "sum…:\\frac{1",
            ]
        );
        let Block::Text { line, .. } = &parse("**a $x$** b $y$")[0] else {
            panic!()
        };
        assert_eq!(line.text, "a $x$ b $y$");
        let sums: Vec<_> = line.sums.iter().map(|s| &line.text[s.0.clone()]).collect();
        assert_eq!(sums, ["$x$", "$y$"]);
    }

    #[test]
    fn a_formula_has_as_much_space_as_it_needs() {
        let f = Rc::new(Formula::new("a = b + c", false).unwrap());
        let (space, i) = inlay(f.clone(), (3, 5), 11, px(10.), px(3.), black());
        assert_eq!(i.at, 3..3 + space.len());
        assert_eq!(i.told, 5..16);
        let n = space.chars().count() as f32 * 3.;
        assert!(n >= f.wide * 10. && n < f.wide * 10. + 3.);
        assert_eq!(i.cells.len(), 3);
        // a line may end only right before a piece
        let ends: Vec<_> = space.match_indices(' ').map(|(n, _)| 3 + n + 1).collect();
        assert_eq!(ends, i.cells[1..]);
    }

    #[test]
    fn an_answer_is_read() {
        let v: Vec<_> = parse(
            "# Имя\nтекст **жирный** и `код`\n\n- one\n- two\n  1. in\n\n```rust\nfn a() {}\n```\n| a | b |\n|:-:|--:|\n| 1 | 2 |\n\n---\n- [x] done",
        )
        .iter()
        .map(plain)
        .collect();
        assert_eq!(
            v,
            [
                "0NoneИмя",
                "0Noneтекст жирный и код",
                "1Some(Dot)one",
                "1Some(Dot)two",
                "2Some(Number(1))in",
                "rust:fn a() {}",
                "a|b/1|2",
                "---",
                "1Some(Box(true))done",
            ]
        );
    }

    #[test]
    fn its_words_come_without_marks() {
        assert_eq!(
            super::plain("# a **b**\n\n| c | `d` |\n|--|--|\n| e | f |\n\n```\ng\n```\n---"),
            ["a b", "c", "d", "e", "f", "g"]
        );
    }

    #[test]
    fn half_an_answer_is_read_too() {
        assert_eq!(plain(&parse("```py\nx = 1")[0]), "py:x = 1");
        for s in [
            "",
            "**",
            "- ",
            "| a |\n|--",
            "[a](",
            "> ",
            "1. ",
            "<b>x",
            "```",
        ] {
            parse(s);
        }
    }

    #[test]
    fn a_picture_is_only_a_link() {
        let v = parse("![план](https://x.y/a.png) и [тут](https://x.y)");
        let Block::Text { line, .. } = &v[0] else {
            panic!()
        };
        assert_eq!(line.text, "план и тут");
        assert_eq!(line.links.len(), 2);
    }

    #[test]
    fn every_letter_is_dressed() {
        let l = Look::from(
            Default::default(),
            &Default::default(),
            &Default::default(),
            true,
        );
        for s in [
            "a **b *c* d** `e`",
            "[**x** `y`](z)",
            "~~a~~ b<br>c",
            "просто",
        ] {
            for b in parse(s) {
                let Block::Text { line, .. } = b else {
                    panic!()
                };
                let n: usize = dress(&line, l.fg, FontWeight::MEDIUM, &l)
                    .iter()
                    .map(|r| r.len)
                    .sum();
                assert_eq!(n, line.text.len(), "{s}");
            }
        }
    }
    #[test]
    fn what_is_read_aloud_is_where_it_is_drawn() {
        let a = aloud(
            "# Done\n\nIt is $x$ and $\\frac{a}{b}$, **so**.\n\n```rs\nlet a;\n```\n1. one\n2. two\n\n| a | b |\n|--|--|\n| c | d |",
        );
        let all: Vec<_> = a
            .iter()
            .map(|s| (s.order, s.text.trim(), s.number))
            .collect();
        assert_eq!(all[0], (0, "Done", None));
        assert!(a[0].head && !a[1].head);
        // the places stay, whatever is left out
        assert_eq!(a[1].order, 4096);
        assert_eq!(
            a[1].text.split_whitespace().collect::<Vec<_>>(),
            ["It", "is", "x", "and", ",", "so."]
        );
        assert_eq!(
            a[1].text.len(),
            super::plain("It is $x$ and $\\frac{a}{b}$, **so**.")[0].len()
        );
        assert_eq!(
            all[2..4],
            [(3 * 4096, "one", Some(1)), (4 * 4096, "two", Some(2))]
        );
        // the first cell of each line, without the one with the names
        let cells: Vec<_> = all[4..].iter().map(|c| (c.0 - 5 * 4096, c.1)).collect();
        assert_eq!(cells, [(3, "c")]);
        assert!(ends_aloud("so") && !ends_aloud("so\n```\nx"));
    }
}
