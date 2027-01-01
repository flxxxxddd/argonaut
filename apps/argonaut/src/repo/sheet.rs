//! The right side: how one file has changed, line by line. A press on a line begins a note, a drag takes more of them.
use std::{ops::Range, sync::Arc, time::Instant};

use argonaut_client::{
    diff::{Diff, Kind, Line, Row},
    protocol::{Changed, Text},
    review::Note,
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    code::highlights,
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::{Repo, tree};

/// The letters of the code, and how high a line is.
const LETTERS: f32 = 12.;
const HIGH: f32 = 20.;

#[derive(Clone, Copy, PartialEq)]
enum Item {
    /// of the diff
    Row(usize),
    Note(u64),
    /// the note that is written
    Edit,
    /// room for what hangs over the end
    End,
}
pub struct Sheet {
    list: ListState,
    items: Vec<(Item, u64)>,
    diff: Option<Arc<Diff>>,
    whole: bool,
    since: Instant,
    /// it is another file, which begins at its top
    anew: bool,
    /// the lines under the pointer while it is pressed: where it began, and where it is
    picks: Option<(usize, usize)>,
    edit: Option<Edit>,
}
struct Edit {
    note: Note,
    area: Entity<Area>,
    _hears: Subscription,
}
impl Default for Sheet {
    fn default() -> Self {
        Self {
            list: ListState::new(0, ListAlignment::Top, px(300.)),
            items: vec![],
            diff: None,
            whole: false,
            since: motion::now(),
            anew: true,
            picks: None,
            edit: None,
        }
    }
}
impl Sheet {
    /// Another file is looked at.
    pub fn fresh(&mut self) {
        self.anew = true;
        self.picks = None
    }
    fn of(&self, what: Item) -> Option<usize> {
        self.items.iter().position(|i| i.0 == what)
    }
    /// A line by its number, the one in sight that is the nearest to the top.
    fn first(&self) -> Option<(bool, u32)> {
        let d = self.diff.as_ref()?;
        let top = self.list.logical_scroll_top().item_ix;
        self.items.iter().skip(top).find_map(|i| match i.0 {
            Item::Row(n) => d.line(n).map(|l| match l.new {
                0 => (true, l.old),
                n => (false, n),
            }),
            _ => None,
        })
    }
}
/// What lies under a file: its rows, and the notes each behind the last line that it is about.
fn laid(d: &Diff, notes: &[&Note], edit: Option<&Note>) -> Vec<(Item, u64)> {
    let mut after: Vec<(Option<usize>, Item)> = vec![];
    for n in notes {
        if edit.is_none_or(|e| e.id != n.id) {
            after.push((n.row(d), Item::Note(n.id)))
        }
    }
    after.extend(edit.map(|e| (e.row(d), Item::Edit)));
    let mut out = vec![];
    let mut put = |out: &mut Vec<_>, at: Option<usize>| {
        for (_, i) in after.extract_if(.., |a| a.0 == at) {
            let k = match i {
                Item::Note(id) => key(("note", id)),
                _ => key("edit"),
            };
            out.push((i, k))
        }
    };
    // those whose lines are not there any more come first
    put(&mut out, None);
    for (i, r) in d.rows.iter().enumerate() {
        let k = match r {
            Row::Gap(n, title) => key((n, title)),
            Row::Line(l) => key((l.kind, l.old, l.new, &l.text)),
        };
        out.push((Item::Row(i), k));
        put(&mut out, Some(i))
    }
    out.push((Item::End, 0));
    out
}
/// What is no longer the same: from where, how many before, and how many now.
fn change(old: &[(Item, u64)], new: &[(Item, u64)]) -> Option<(Range<usize>, usize)> {
    let same = |a: &(&(Item, u64), &(Item, u64))| a.0.1 == a.1.1;
    let from = old.iter().zip(new).take_while(same).count();
    let rest = old[from..].iter().rev().zip(new[from..].iter().rev());
    let end = rest.take_while(same).count();
    let (a, b) = (old.len() - from - end, new.len() - from - end);
    (a + b > 0).then_some((from..from + a, b))
}
/// The name of a language as the painter of code knows it.
pub(crate) fn lang(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    match name.rsplit_once('.') {
        Some((_, end)) => end.to_owned(),
        None => name,
    }
}
/// A tab is as wide as four spaces, and what is marked goes along.
pub(crate) fn untabbed(text: &str, bits: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let tabs = |to: usize| text[..to].matches('\t').count() * 3;
    let bits = bits
        .iter()
        .map(|r| r.start + tabs(r.start)..r.end + tabs(r.end));
    (text.replace('\t', "    "), bits.collect())
}

impl Repo {
    /// The rows as they are now; what one looks at stays where it is.
    pub(super) fn lay(&mut self, cx: &App) {
        let seen = self
            .review(cx)
            .and_then(|r| r.diff(&self.at, self.whole))
            .cloned();
        let Some((diff, of)) = seen else {
            if self.sheet.anew {
                self.sheet.items.clear();
                self.sheet.diff = None;
                self.sheet.list.reset(0)
            }
            return;
        };
        let edit = self.sheet.edit.as_ref().map(|e| &e.note);
        let edit = edit.filter(|n| n.path == self.at);
        let notes: Vec<&Note> = self
            .review(cx)
            .map(|r| r.notes_on(&self.at).collect())
            .unwrap_or_default();
        let items = laid(&diff, &notes, edit);
        let s = &mut self.sheet;
        // more or fewer lines around the same ones
        let hold = (s.whole != of.whole && !s.anew)
            .then(|| s.first())
            .flatten();
        if s.anew || hold.is_some() {
            s.list.reset(items.len());
            if s.anew {
                s.since = motion::now()
            }
        } else if let Some((old, new)) = change(&s.items, &items) {
            s.list.splice(old, new)
        }
        (s.items, s.diff, s.whole, s.anew) = (items, Some(diff), of.whole, false);
        if let (Some((old, n)), Some(d)) = (hold, &s.diff) {
            let is = |l: &Line| if old { l.old == n } else { l.new >= n };
            let row = (0..d.rows.len()).find(|i| d.line(*i).is_some_and(is));
            if let Some(item_ix) = row.and_then(|r| s.of(Item::Row(r))) {
                s.list.scroll_to(ListOffset {
                    item_ix,
                    offset_in_item: px(0.),
                })
            }
        }
    }
    /// All lines of the file, or only what has changed in it.
    pub(super) fn all_lines(&mut self, cx: &mut Context<Self>) {
        self.whole = !self.whole;
        self.follow(cx)
    }

    // ── notes ──
    fn press(&mut self, row: usize, cx: &mut Context<Self>) {
        self.leave(cx);
        self.sheet.picks = Some((row, row));
        cx.notify()
    }
    fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((from, to)) = self.sheet.picks.take() else {
            return;
        };
        let note = self
            .sheet
            .diff
            .as_ref()
            .and_then(|d| self.review(cx)?.about(&self.at, d, from, to));
        if let Some(n) = note {
            self.edit(n, window, cx)
        }
        cx.notify()
    }
    fn edit(&mut self, note: Note, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(cx);
        let area = cx.new(|cx| {
            Area::new(window, cx)
                .size(13.5)
                .hinted("what should be different here?")
                .with(&note.text)
        });
        let hears = cx.subscribe_in(&area, window, |r, _, e, window, cx| match e {
            AreaEvent::Submit => {
                r.leave(cx);
                window.focus(&r.focus.clone(), cx)
            }
            AreaEvent::Escape => {
                // as it was before
                r.sheet.edit = None;
                window.focus(&r.focus.clone(), cx);
                r.follow(cx)
            }
            AreaEvent::Changed => {
                if let Some(i) = r.sheet.of(Item::Edit) {
                    r.sheet.list.remeasure_items(i..i + 1)
                }
                cx.notify()
            }
            _ => cx.notify(),
        });
        window.focus(&area.focus_handle(cx), cx);
        self.sheet.edit = Some(Edit {
            note,
            area,
            _hears: hears,
        });
        self.lay(cx);
        if let Some(i) = self.sheet.of(Item::Edit) {
            self.sheet.list.scroll_to_reveal_item(i)
        }
        cx.notify()
    }
    /// What is written in a note is kept when one goes on.
    pub(super) fn leave(&mut self, cx: &mut Context<Self>) {
        let Some(e) = self.sheet.edit.take() else {
            return;
        };
        let mut note = e.note;
        note.text = e.area.read(cx).text().trim().to_owned();
        self.with(cx, |d, _, project| d.reviewing(project).note(note));
        self.follow(cx)
    }
    fn drop_note(&mut self, id: u64, cx: &mut Context<Self>) {
        self.with(cx, |d, _, project| {
            d.reviewing(project).notes.retain(|n| n.id != id)
        });
        self.follow(cx)
    }
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave(cx);
        self.page(window, cx, |p, w, cx| p.send_notes(w, cx))
    }

    // ── how it looks ──
    pub(super) fn paper(
        &self,
        slim: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(r) = self.review(cx).cloned() else {
            return div();
        };
        let file = r.files().iter().find(|f| f.path == self.at).cloned();
        let card = div()
            .size_full()
            .relative()
            .rounded(u(l.round(18.)))
            .bg(l.card)
            .overflow_hidden()
            .flex()
            .flex_col();
        let Some(f) = file else {
            let past = r.git.clone().filter(|g| !g.log.is_empty());
            let past = past.filter(|_| r.now().is_some());
            return card.children(past.map(|g| {
                div().size_full().child(scroller(
                    "past",
                    &self.files,
                    l.under(l.card),
                    self.history(&g, l),
                    window,
                ))
            }));
        };
        let got = r.diff(&self.at, self.whole).map(|d| d.1.clone());
        let word = match &got {
            None => "",
            Some(g) if !g.problem.is_empty() => &g.problem,
            Some(g) if g.binary => "this is no text",
            Some(g) if g.diff.is_empty() => "only its name or its rights have changed",
            _ => "",
        };
        let count = r.notes.len();
        let body = if word.is_empty() {
            let shown = motion::after(self.sheet.since, 0., 200., Ease::Out);
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .opacity(shown)
                .child(
                    list(self.sheet.list.clone(), cx.processor(Self::item))
                        .size_full()
                        .pt(u(6.)),
                )
        } else {
            div()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(l.muted)
                .child(SharedString::from(word.to_owned()))
        };
        card.child(self.title(&f, slim, l, cx))
            .child(rule(l))
            .child(body)
            .children(self.pill(count, l, window, cx))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|r, _, window, cx| r.release(window, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|r, _, window, cx| r.release(window, cx)),
            )
    }
    fn title(&self, f: &Changed, slim: bool, l: &Look, cx: &mut Context<Self>) -> Div {
        let (folder, name) = match f.path.rsplit_once('/') {
            Some((a, b)) => (format!("{a}/"), b.to_owned()),
            None => (String::new(), f.path.to_string()),
        };
        let (sign, ink) = tree::sign(f, l);
        let was = (!f.from.is_empty()).then(|| {
            said(format!("was {}", f.from))
                .min_w_0()
                .text_size(u(12.))
                .text_color(l.muted)
        });
        row()
            .w_full()
            .flex_none()
            .h(u(54.))
            .pl(u(if slim { 8. } else { 18. }))
            .pr(u(10.))
            .gap(u(10.))
            .when(slim, |d| {
                d.child(
                    btn("to-list")
                        .square(36.)
                        .bare()
                        .icon("chevron-left", 18.)
                        .about("back to the files")
                        .on_click(cx.listener(|r, _, _, cx| {
                            r.leave(cx);
                            r.deep = false;
                            cx.notify()
                        })),
                )
            })
            .child(icon(sign, 16., ink))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(u(10.))
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .text_size(u(14.))
                            .child(
                                said(folder)
                                    .min_w_0()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(l.muted),
                            )
                            .child(said(name).flex_none().font_weight(FontWeight::BOLD)),
                    )
                    .children(was),
            )
            .child(
                btn("whole")
                    .high(34.)
                    .icon("file-code", 16.)
                    .text(if slim { "" } else { "all lines" })
                    .selected(self.whole)
                    .about("all lines of the file, or only what has changed")
                    .on_click(cx.listener(|r, _, _, cx| r.all_lines(cx))),
            )
    }
    /// The notes wait here until they are sent.
    fn pill(
        &self,
        count: usize,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let k = key((cx.entity_id(), "pill"));
        let on = count > 0;
        let rise = motion::rise(k, on, (420., Ease::Back(1.5)), (200., Ease::In));
        if rise <= 0. {
            return None;
        }
        let sure = self.sure.is("notes");
        let told = match count {
            0 | 1 => "1 note".to_owned(),
            n => format!("{n} notes"),
        };
        let told = swap("count", told, l.fg)
            .size(13.5)
            .weight(FontWeight::BOLD);
        let wide = told.width(window);
        let pill = frost(l)
            .rounded_full()
            .h(u(54.))
            .pl(u(20.))
            .pr(u(8.))
            .flex()
            .items_center()
            .gap(u(12.))
            .child(icon("message", 18., l.accent))
            .child(div().w(u(wide)).child(told))
            .child(
                btn("drop")
                    .high(38.)
                    .round(19.)
                    .bare()
                    .icon("trash", 16.)
                    .text(if sure { "really?" } else { "" })
                    .face(if sure { l.danger } else { l.muted })
                    .about("throw all notes away")
                    .on_click(cx.listener(|r, _, _, cx| {
                        if r.sure.ask("notes", |r: &mut Self| &mut r.sure, cx) {
                            r.sheet.edit = None;
                            r.with(cx, |d, _, project| d.reviewing(project).notes.clear());
                            r.follow(cx)
                        }
                    })),
            )
            .child(
                btn("send")
                    .high(38.)
                    .round(19.)
                    .pad(28.)
                    .icon("send", 16.)
                    .text("send to the agent")
                    .selected(true)
                    .enabled(on)
                    .on_click(cx.listener(|r, _, window, cx| r.send(window, cx))),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(u(18. - 50. * (1. - rise)))
                .opacity(rise.clamp(0., 1.))
                .flex()
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }
    fn item(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let Some(d) = self.sheet.diff.clone() else {
            return div().into_any_element();
        };
        let digits = d.most.max(10).ilog10() as f32 + 1.;
        let gutter = digits * 7.4 + 12.;
        let aside = gutter * 2. + 12.;
        match self.sheet.items.get(i).map(|i| i.0) {
            Some(Item::Row(n)) => match &d.rows[n] {
                Row::Gap(hidden, title) => self.gap(n, *hidden, title, aside, &l, cx),
                Row::Line(line) => self.line(n, line, gutter, &l, cx),
            },
            Some(Item::Note(id)) => {
                let note = self
                    .review(cx)
                    .and_then(|r| r.notes.iter().find(|n| n.id == id))
                    .cloned();
                note.map_or(div().into_any_element(), |n| {
                    self.note(&n, aside, &l, window, cx)
                })
            }
            Some(Item::Edit) => self.editor(aside, &l, cx),
            _ => div().h(u(96.)).into_any_element(),
        }
    }
    fn gap(
        &self,
        n: usize,
        hidden: u32,
        title: &Text,
        aside: f32,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = if hidden == 1 { "line" } else { "lines" };
        row()
            .id(("gap", n))
            .w_full()
            .h(u(34.))
            .pr(u(16.))
            .gap(u(10.))
            .bg(l.accent.alpha(0.045))
            .text_color(l.muted)
            .cursor_pointer()
            .hover(|d| d.bg(l.accent.alpha(0.11)))
            .on_click(cx.listener(|r, _, _, cx| r.all_lines(cx)))
            .child(
                div()
                    .w(u(aside - 10.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(icon("maximize", 13., l.muted)),
            )
            .child(
                label(format!("{hidden} {lines}"))
                    .flex_none()
                    .text_size(u(11.5)),
            )
            .child(
                said(title.to_string())
                    .flex_1()
                    .min_w_0()
                    .font_family(l.mono.clone())
                    .text_size(u(11.5))
                    .font_weight(FontWeight::NORMAL),
            )
            .into_any_element()
    }
    fn line(
        &self,
        n: usize,
        line: &Line,
        gutter: f32,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (base, sign) = match line.kind {
            Kind::Same => (None, ""),
            Kind::Old => (Some(l.danger), "−"),
            Kind::New => (Some(l.accent), "+"),
        };
        let taken = self.sheet.picks.is_some_and(|(a, b)| {
            let old = self.sheet.diff.as_ref().and_then(|d| Some(d.line(a)?.kind));
            // only the side that it began on
            let side = match old {
                Some(Kind::Old) => line.old > 0,
                _ => line.new > 0,
            };
            (a.min(b)..=a.max(b)).contains(&n) && side
        });
        let noted = taken
            || self
                .review(cx)
                .is_some_and(|r| r.notes_on(&self.at).any(|n| n.has(line)))
            || self
                .sheet
                .edit
                .as_ref()
                .is_some_and(|e| e.note.path == self.at && e.note.has(line));
        let back = match base {
            _ if taken => Some(l.accent.alpha(0.26)),
            b => b.map(|b| b.alpha(if l.dark { 0.11 } else { 0.10 })),
        };
        let (text, bits) = untabbed(&line.text, &line.bits);
        let ink = highlights(&text, &lang(&self.at), l);
        let lit = base.map(|b| HighlightStyle {
            background_color: Some(b.alpha(if l.dark { 0.3 } else { 0.24 })),
            ..Default::default()
        });
        let lit = bits.into_iter().filter_map(|r| Some((r, lit?)));
        let all: Vec<_> = combine_highlights(ink, lit).collect();
        let number = |n: u32| {
            div()
                .w(u(gutter))
                .flex_none()
                .pr(u(6.))
                .text_right()
                .text_color(l.muted.alpha(0.75))
                .when(n > 0, |d| d.child(n.to_string()))
        };
        div()
            .id(("line", n))
            .group("line")
            .relative()
            .w_full()
            .min_h(u(HIGH))
            .flex()
            .items_start()
            .font_family(l.mono.clone())
            .font_weight(FontWeight::NORMAL)
            .text_size(u(LETTERS))
            .line_height(u(HIGH))
            .when_some(back, |d, b| d.bg(b))
            .cursor_pointer()
            .child(number(line.old))
            .child(number(line.new))
            .child(
                div()
                    .w(u(22.))
                    .flex_none()
                    .text_center()
                    .text_color(base.unwrap_or(l.muted))
                    .child(sign),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pr(u(16.))
                    .child(StyledText::new(text).with_highlights(all))
                    .when(line.open, |d| {
                        d.child(
                            label("the file ends here without a new line")
                                .text_size(u(10.5))
                                .text_color(l.muted),
                        )
                    }),
            )
            .when(noted, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(u(3.))
                        .bg(l.accent),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(u(gutter * 2. + 2.))
                    .top(u(1.))
                    .size(u(18.))
                    .rounded(u(6.))
                    .bg(l.accent)
                    .flex()
                    .items_center()
                    .justify_center()
                    .invisible()
                    .group_hover("line", |d| d.visible())
                    .child(icon("plus", 13., l.accent_fg)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |r, _, _, cx| r.press(n, cx)),
            )
            .on_mouse_move(cx.listener(move |r, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left)
                    && let Some(p) = &mut r.sheet.picks
                    && p.1 != n
                {
                    p.1 = n;
                    cx.notify()
                }
            }))
            .into_any_element()
    }
    fn note(
        &self,
        n: &Note,
        aside: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = n.id;
        let k = own(&("note", id as usize).into(), window);
        let come = motion::go_from(k, 0., 1., 320., Ease::Back(1.3));
        let (edit, drop) = (n.clone(), id);
        div()
            .w_full()
            .pl(u(aside))
            .pr(u(16.))
            .py(u(8.))
            .child(
                div()
                    .id(("note", id as usize))
                    .group("note")
                    .relative()
                    .top(u(-8. * (1. - come)))
                    .opacity(come.clamp(0., 1.))
                    .max_w(u(720.))
                    .rounded(u(l.round(15.)))
                    .bg(look::tint(l.panel, l.accent.alpha(0.16)))
                    .pl(u(14.))
                    .pr(u(8.))
                    .py(u(8.))
                    .flex()
                    .items_start()
                    .gap(u(10.))
                    .child(div().pt(u(6.)).child(icon("message", 15., l.accent)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(u(4.))
                            .text_size(u(13.5))
                            .line_height(relative(1.45))
                            .child(SharedString::from(n.text.clone())),
                    )
                    .child(
                        row()
                            .flex_none()
                            .child(
                                label(n.place())
                                    .pr(u(6.))
                                    .text_size(u(11.))
                                    .text_color(l.muted),
                            )
                            .child(
                                btn(("edit", id as usize))
                                    .square(30.)
                                    .bare()
                                    .icon("pencil", 14.)
                                    .about("write it anew")
                                    .on_click(cx.listener(move |r, _, window, cx| {
                                        r.edit(edit.clone(), window, cx)
                                    })),
                            )
                            .child(
                                btn(("drop", id as usize))
                                    .square(30.)
                                    .bare()
                                    .icon("x", 14.)
                                    .about("away with it")
                                    .on_click(
                                        cx.listener(move |r, _, _, cx| r.drop_note(drop, cx)),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
    fn editor(&self, aside: f32, l: &Look, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = &self.sheet.edit else {
            return div().into_any_element();
        };
        let empty = e.area.read(cx).text().trim().is_empty();
        let focus = e.area.focus_handle(cx);
        div()
            .w_full()
            .pl(u(aside))
            .pr(u(16.))
            .py(u(8.))
            .child(
                div()
                    .max_w(u(720.))
                    .rounded(u(l.round(16.)))
                    .bg(l.panel.alpha(1.))
                    .border(u(1.5))
                    .border_color(l.accent)
                    .p(u(12.))
                    .child(
                        div()
                            .w_full()
                            .min_h(u(40.))
                            .px(u(4.))
                            .cursor(CursorStyle::IBeam)
                            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                                cx.stop_propagation();
                                w.focus(&focus, cx)
                            })
                            .child(e.area.clone()),
                    )
                    .child(
                        row()
                            .pt(u(8.))
                            .gap(u(8.))
                            .child(
                                label(e.note.place())
                                    .flex_1()
                                    .pl(u(4.))
                                    .text_size(u(11.5))
                                    .text_color(l.muted),
                            )
                            .child(btn("not").bare().text("never mind").on_click(cx.listener(
                                |r, _, window, cx| {
                                    r.sheet.edit = None;
                                    window.focus(&r.focus.clone(), cx);
                                    r.follow(cx)
                                },
                            )))
                            .child(
                                btn("keep")
                                    .text(if e.note.id > 0 {
                                        "keep it"
                                    } else {
                                        "add the note"
                                    })
                                    .selected(true)
                                    .enabled(!empty)
                                    .on_click(cx.listener(|r, _, window, cx| {
                                        r.leave(cx);
                                        window.focus(&r.focus.clone(), cx)
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn notes_lie_under_their_lines() {
        let d = Diff::read("@@ -1,2 +1,2 @@\n one\n-two\n+three\n");
        let note = |id, to, old| Note {
            id,
            from: to,
            to,
            old,
            ..Default::default()
        };
        let (a, b, lost) = (note(1, 1, false), note(2, 2, true), note(3, 40, false));
        let items = |notes: &[&Note], edit| {
            let all = laid(&d, notes, edit);
            (all.iter().map(|i| i.0).collect::<Vec<_>>(), all)
        };
        let (bare, old) = items(&[], None);
        assert!(bare == [Item::Row(0), Item::Row(1), Item::Row(2), Item::End]);
        let (all, new) = items(&[&a, &b, &lost], None);
        assert!(
            all == [
                Item::Note(3),
                Item::Row(0),
                Item::Note(1),
                Item::Row(1),
                Item::Note(2),
                Item::Row(2),
                Item::End
            ]
        );
        assert_eq!(change(&old, &new), Some((0..2, 5)));
        assert_eq!(change(&new, &new), None);
        // the one that is written stands in the place of itself
        let (edit, _) = items(&[&a], Some(&a));
        assert!(
            edit == [
                Item::Row(0),
                Item::Edit,
                Item::Row(1),
                Item::Row(2),
                Item::End
            ]
        );
    }
    #[test]
    fn a_tab_has_room() {
        let (text, bits) = untabbed("\tif x\t{", &[1..3, 6..7]);
        assert_eq!(text, "    if x    {");
        assert_eq!(bits, [4..6, 12..13]);
        assert_eq!(
            (lang("a/b.RS"), lang("Makefile")),
            ("rs".into(), "makefile".into())
        );
    }
}
