//! an answer of a model: markdown, tables, code with its colours and a copy button
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::*;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::kit::{at, col, icon, look, measure, own, said, u};
use crate::look::Look;
use crate::marks::copy;
use crate::motion::{self, Ease, key};
use crate::words::{Words, words};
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
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for e in Parser::new_ext(source, options) {
        if let Some((_, text)) = &mut fence {
            match e {
                Event::Text(t) => text.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, mut text) = fence.take().unwrap();
                    if text.ends_with('\n') {
                        text.pop();
                    }
                    out.push(Block::Code {
                        lang,
                        text,
                        depth: lists.len(),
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
                    link = Some(dest_url.to_string().into())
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
            Event::Text(t) => line.push(&t, style, link.as_ref()),
            Event::Code(t) => line.push(
                &t,
                Style {
                    code: true,
                    ..style
                },
                link.as_ref(),
            ),
            Event::Html(t) | Event::InlineHtml(t) => match t.trim() {
                "<br>" | "<br/>" | "<br />" => line.push("\n", style, None),
                _ => line.push(&t, style, None),
            },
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
            Block::Rule => vec![],
        })
        .collect()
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

fn text(line: &Line, base: Hsla, weight: FontWeight, group: u64, order: usize, l: &Look) -> Words {
    words(line.text.clone(), group, order)
        .runs(dress(line, base, weight, l))
        .links(line.links.clone(), open)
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
                    let words = text(line, ink, weight, group, order, &l).pen(pen);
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
                                .line_height(relative(1.5));
                            d.child(match sign {
                                Some(Sign::Dot) => c.child(
                                    div()
                                        .mt(u(self.size * 0.75 - 2.5))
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
                                        .mt(u(self.size * 0.75 - 7.))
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
                                .line_height(relative(if *head > 0 { 1.3 } else { 1.5 }))
                                .child(words),
                        )
                        .into_any_element()
                }
                Block::Rule => div().h(px(1.)).w_full().bg(l.line).into_any_element(),
                Block::Code { lang, text, depth } => div()
                    .pl(u(22. * *depth as f32))
                    .child(fenced(i, lang, text, group, order, &l, window, cx))
                    .into_any_element(),
                Block::Table { rows, sides } => {
                    table(i, rows, sides, group, order, base, &l, window, cx).into_any_element()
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

#[allow(clippy::too_many_arguments)]
fn fenced(
    i: usize,
    lang: &str,
    text: &str,
    group: u64,
    order: usize,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let scroll = window
        .use_keyed_state(("code-scroll", i), cx, |_, _| ScrollHandle::new())
        .read(cx)
        .clone();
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
                .justify_between()
                .child(
                    said(if lang.is_empty() {
                        "code".into()
                    } else {
                        lang.to_string()
                    })
                    .text_size(u(12.))
                    .text_color(l.muted),
                )
                .child(copy(("copy", i), text.to_string())),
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
                    let t = &row.get(c)?.text;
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
                    let mut d = div()
                        .flex_grow(w)
                        .flex_shrink(1.)
                        .flex_basis(u(w))
                        .min_w(u(wide[c].min(150.)))
                        .px(u(15.))
                        .py(u(9.))
                        .text_size(u(13.))
                        .line_height(relative(1.4))
                        .child(
                            text(
                                &cell,
                                ink,
                                weight,
                                group,
                                order + 1 + r * sides.len() + c,
                                l,
                            )
                            .within(&scroll),
                        );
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
            Block::Rule => "---".into(),
        }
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
}
