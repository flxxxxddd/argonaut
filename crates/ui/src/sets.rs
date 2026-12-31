//! Rows of settings: cards with a title, and in them names with something at their end. A row can open, and then the
//! others make room.
use std::{rc::Rc, time::Instant};

use gpui::{prelude::*, *};

use crate::area::{Area, AreaEvent};
use crate::folds::unfold;
use crate::kit::*;
use crate::look::tint;
use crate::marks::{badge, swap};
use crate::motion::{self, Ease, key};
use crate::scaled::{arrive, scaled};
use crate::scroll::Roll;

/// what is told a word, and what a click does
type Took = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type Flip = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The name of a part of something.
fn part_of(id: ElementId, name: &'static str) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(id), name.into())
}
/// How high a row is.
const HIGH: f32 = 54.;

// ── a card ──
#[derive(IntoElement)]
pub struct Set {
    title: SharedString,
    rows: Vec<AnyElement>,
    index: usize,
    enabled: bool,
}
/// A titled group of rows.
pub fn set(title: impl Into<SharedString>) -> Set {
    Set {
        title: title.into(),
        rows: vec![],
        index: 0,
        enabled: true,
    }
}
impl Set {
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows
            .extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }
    /// The first ones of a page come first.
    pub fn index(mut self, index: usize) -> Self {
        self.index = index;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
}
impl RenderOnce for Set {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let id = ElementId::from(SharedString::from(format!("set-{}", self.title)));
        let born = *window
            .use_keyed_state(id.clone(), cx, |_, _| motion::now())
            .read(cx);
        let (lit, seek) = aimed(&self.title, cx);
        let card = col()
            .w_full()
            .rounded(u(l.round(20.)))
            .bg(tint(l.card, l.accent.alpha(0.2 * lit)))
            .overflow_hidden()
            .children(self.rows.into_iter().enumerate().map(|(i, row)| {
                div().w_full().relative().child(row).when(i > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top_0()
                            .left(u(18.))
                            .right(u(18.))
                            .h(px(1.))
                            .bg(l.line),
                    )
                })
            }));
        let all = col()
            .id(id)
            .w_full()
            .relative()
            .children(seek.map(sought))
            .pb(u(14.))
            .opacity(if self.enabled { 1. } else { 0.5 })
            .when(!self.title.is_empty(), |d| {
                d.child(
                    label(self.title)
                        .h(u(22.))
                        .mb(u(6.))
                        .pl(u(6.))
                        .text_size(u(12.))
                        .text_color(l.accent),
                )
            })
            .child(card);
        arrive(born).from(26.).step(55.).index(self.index).wrap(all)
    }
}

// ── a row ──
#[derive(IntoElement)]
pub struct Entry {
    id: Option<ElementId>,
    title: SharedString,
    detail: SharedString,
    icon: SharedString,
    own: bool,
    own_detail: bool,
    danger: bool,
    enabled: bool,
    /// in the place of the words
    name: Option<AnyElement>,
    ends: Vec<AnyElement>,
    below: Vec<AnyElement>,
}
pub fn entry(title: impl Into<SharedString>) -> Entry {
    Entry {
        id: None,
        title: title.into(),
        detail: "".into(),
        icon: "".into(),
        own: false,
        own_detail: false,
        danger: false,
        enabled: true,
        name: None,
        ends: vec![],
        below: vec![],
    }
}
impl Entry {
    /// for one whose title is not the only one
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = text.into();
        self
    }
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = name.into();
        self
    }
    /// the title is a name that is not ours
    pub fn verbatim(mut self) -> Self {
        self.own = true;
        self
    }
    pub fn detail_verbatim(mut self) -> Self {
        self.own_detail = true;
        self
    }
    pub fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    /// before what is at its end
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn name(mut self, it: impl IntoElement) -> Self {
        self.name = Some(it.into_any_element());
        self
    }
    pub fn end(mut self, it: impl IntoElement) -> Self {
        self.ends.push(it.into_any_element());
        self
    }
    /// under the row, over its whole width
    pub fn below(mut self, it: impl IntoElement) -> Self {
        self.below.push(it.into_any_element());
        self
    }
    fn key(&self) -> ElementId {
        self.id.clone().unwrap_or_else(|| self.title.clone().into())
    }

    // ── what can be at its end ──
    pub fn switch(self, on: bool, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        let enabled = self.enabled;
        self.end(toggle("switch", on).enabled(enabled).on_flip(f))
    }
    pub fn seg(
        self,
        options: impl IntoIterator<Item = (&'static str, &'static str)>,
        value: impl Into<SharedString>,
        f: impl Fn(&'static str, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.end(seg("seg", options, value).on_pick(f))
    }
    /// One of many: a click opens them under the row.
    pub fn choice(
        self,
        choices: impl IntoIterator<Item = (impl Into<SharedString>, impl Into<SharedString>)>,
        value: impl Into<SharedString>,
        f: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> Choice {
        Choice {
            row: self,
            choices: choices
                .into_iter()
                .map(|(v, t)| (v.into(), t.into()))
                .collect(),
            value: value.into(),
            pick: Rc::new(f),
        }
    }
    /// A number with steps on both sides. Nothing is no limit, and a click on it takes any other.
    pub fn count(
        self,
        value: Option<u64>,
        ladder: &'static [u64],
        f: impl Fn(Option<u64>, &mut Window, &mut App) + 'static,
    ) -> Count {
        Count {
            row: self,
            value: value.filter(|n| *n > 0),
            ladder,
            pick: Rc::new(f),
        }
    }
    /// Something that is under it when it is open.
    pub fn opens(
        self,
        open: bool,
        flip: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        body: impl IntoElement,
    ) -> Opens {
        Opens {
            row: self,
            open,
            flip: Some(Box::new(flip)),
            body: body.into_any_element(),
        }
    }
    /// The same, but something else at its end opens it.
    pub fn holds(self, open: bool, body: impl IntoElement) -> Opens {
        Opens {
            row: self,
            open,
            flip: None,
            body: body.into_any_element(),
        }
    }
}

/// A row that the search has found: it comes into sight and lights up twice.
pub struct Aim {
    pub title: String,
    pub since: Instant,
    pub roll: Roll,
}
impl Global for Aim {}

/// How much light is on the row with this name, and what it has to be rolled into sight with.
fn aimed(title: &str, cx: &App) -> (f32, Option<Roll>) {
    let Some(a) = cx
        .try_global::<Aim>()
        .filter(|a| a.title.eq_ignore_ascii_case(title))
    else {
        return (0., None);
    };
    // twice: quickly up and slowly down
    let t = 1480. * motion::after(a.since, 0., 1480., Ease::Linear);
    let t = if t >= 1480. { 740. } else { t % 740. };
    let lit = if t < 220. {
        t / 220.
    } else {
        1. - (t - 220.) / 520.
    };
    let seeks = motion::after(a.since, 0., 120., Ease::Linear) < 1.;
    (lit, seeks.then(|| a.roll.clone()))
}
fn sought(roll: Roll) -> impl IntoElement {
    canvas(move |b, w, _| roll.show(b, at(80., w)), |_, _, _, _| {})
        .absolute()
        .inset_0()
}

impl RenderOnce for Entry {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let id = self.key();
        let (lit, seek) = aimed(&self.title, cx);
        let marked = !self.icon.is_empty();
        let words =
            match self.name {
                Some(n) => div().flex_1().min_w_0().child(n),
                None => {
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            if self.own {
                                said(one_line(&self.title))
                            } else {
                                label(self.title.clone())
                            }
                            .text_size(u(14.)),
                        )
                        .when(!self.detail.is_empty(), |d| {
                            d.child(
                                if self.own_detail {
                                    said(one_line(&self.detail))
                                } else {
                                    label(self.detail.clone())
                                }
                                .text_size(u(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if self.danger { l.danger } else { l.muted }),
                            )
                        })
                }
            };
        col()
            .id(id)
            .w_full()
            .relative()
            .when(lit > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset(u(4.))
                        .rounded(u(l.round(16.)))
                        .bg(l.accent.alpha(0.3 * lit)),
                )
            })
            .children(seek.map(sought))
            .child(
                row()
                    .w_full()
                    .h(u(HIGH))
                    .pl(u(if marked { 16. } else { 18. }))
                    .pr(u(14.))
                    .gap(u(12.))
                    .when(marked, |d| {
                        d.child(
                            badge(&self.icon, 32., l.accent, l.control).rounded(u(l.round(10.))),
                        )
                    })
                    .child(words)
                    .child(row().flex_none().gap(u(6.)).children(self.ends)),
            )
            .children(self.below)
    }
}

/// The colour of a button whose row is open.
fn pressed(open: bool, l: &crate::Look) -> Hsla {
    if open {
        tint(l.control, l.accent.alpha(0.25))
    } else {
        l.control
    }
}

#[derive(IntoElement)]
pub struct Choice {
    row: Entry,
    choices: Vec<(SharedString, SharedString)>,
    value: SharedString,
    pick: Took,
}
impl RenderOnce for Choice {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let id = part_of(self.row.key(), "choice");
        let k = own(&id, window);
        let opened = window.use_keyed_state(id.clone(), cx, |_, _| false);
        let open = *opened.read(cx) && self.row.enabled;
        let part = motion::turn(key((k, "part")), open, 220., Ease::Out);
        let now = self
            .choices
            .iter()
            .find(|c| c.0 == self.value)
            .map_or(self.value.clone(), |c| c.1.clone());
        let now: String = now.chars().take(30).collect();
        let list = (part > 0.).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(u(6.))
                .pl(u(18.))
                .pr(u(14.))
                .pb(u(14.))
                .children(self.choices.into_iter().enumerate().map(|(i, (v, t))| {
                    let (pick, opened) = (self.pick.clone(), opened.clone());
                    btn(("choice", i))
                        .high(30.)
                        .font(12.)
                        .text(t)
                        .selected(self.value == v)
                        .on_click(move |_, w, cx| {
                            opened.update(cx, |o, cx| {
                                *o = false;
                                cx.notify()
                            });
                            pick(&v, w, cx)
                        })
                }))
        });
        let enabled = self.row.enabled;
        self.row
            .end(
                btn("open")
                    .icon_after("chevron-down", 14., l.muted, 180. * part)
                    .text(now)
                    .enabled(enabled)
                    .base(pressed(open, &l))
                    .on_click(move |_, _, cx| {
                        opened.update(cx, |o, cx| {
                            *o = !*o;
                            cx.notify()
                        })
                    }),
            )
            .when_some(list, |d, list| d.below(unfold(id, part, list)))
    }
}

#[derive(IntoElement)]
pub struct Opens {
    row: Entry,
    open: bool,
    flip: Option<Flip>,
    body: AnyElement,
}
impl RenderOnce for Opens {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let id = part_of(self.row.key(), "opens");
        let k = own(&id, window);
        let part = motion::turn(key((k, "part")), self.open, 300., Ease::Quint);
        let turn = motion::turn(key((k, "turn")), self.open, 280., Ease::Back(1.7));
        let about = self.row.title.clone();
        self.row
            .when_some(self.flip, |d, f| {
                d.end(
                    btn("open")
                        .high(34.)
                        .wide(34.)
                        .icon("chevron-down", 15.)
                        .turned(180. * turn)
                        .about(about)
                        .base(pressed(self.open, &l))
                        .on_click(f),
                )
            })
            .when(part > 0., |d| {
                d.below(unfold(
                    id,
                    part,
                    div().px(u(14.)).pt(u(2.)).pb(u(14.)).child(self.body),
                ))
            })
    }
}
/// Rows that are there only while something is on.
pub fn shown(
    id: impl Into<ElementId>,
    on: bool,
    body: impl IntoElement,
    window: &mut Window,
) -> Option<impl IntoElement> {
    let id = id.into();
    let part = motion::turn(own(&id, window), on, 300., Ease::Quint);
    (part > 0.).then(|| unfold(id, part, body))
}

// ── a number ──
type Number = Rc<dyn Fn(Option<u64>, &mut Window, &mut App)>;
#[derive(IntoElement)]
pub struct Count {
    row: Entry,
    value: Option<u64>,
    ladder: &'static [u64],
    pick: Number,
}
/// The number of now, while another one is typed.
struct Typing {
    area: Entity<Area>,
    on: bool,
    pick: Number,
    _hears: Subscription,
}
/// `950`, `2000`, `12.5k`, `1m`
fn short(n: u64) -> String {
    let cut = |v: f64, unit: &str| {
        let t = format!("{v:.1}");
        format!("{}{unit}", t.strip_suffix(".0").unwrap_or(&t))
    };
    match n {
        0..10_000 => n.to_string(),
        10_000..1_000_000 => cut(n as f64 / 1e3, "k"),
        _ => cut(n as f64 / 1e6, "m"),
    }
}
/// The next one on the ladder. Behind its end there is no limit.
fn next(value: Option<u64>, ladder: &[u64], up: bool) -> Option<u64> {
    match value {
        None if up => None,
        None => ladder.last().copied(),
        Some(v) if up => ladder.iter().copied().find(|n| *n > v),
        Some(v) => Some(ladder.iter().rev().copied().find(|n| *n < v).unwrap_or(v)),
    }
}
impl RenderOnce for Count {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let Self {
            row: entry,
            value,
            ladder,
            pick,
        } = self;
        let id = part_of(entry.key(), "count");
        let typing = window.use_keyed_state(id, cx, |window, cx| {
            let area = cx.new(|cx| Area::new(window, cx).line());
            let hears = cx.subscribe_in(&area, window, |t: &mut Typing, area, e, window, cx| {
                match e {
                    AreaEvent::Submit => {
                        let n = area.read(cx).text().trim().parse::<u64>();
                        t.on = false;
                        window.blur(cx);
                        if let Ok(n) = n {
                            let pick = t.pick.clone();
                            window.defer(cx, move |w, cx| {
                                pick((n > 0).then_some(n.min(999_999_999)), w, cx)
                            })
                        }
                    }
                    AreaEvent::Escape => {
                        t.on = false;
                        window.blur(cx)
                    }
                    AreaEvent::Blur => t.on = false,
                    AreaEvent::Turn(by) => {
                        if *by > 0 {
                            window.focus_next(cx)
                        } else {
                            window.focus_prev(cx)
                        }
                    }
                    _ => {}
                }
                cx.notify()
            });
            Typing {
                area,
                on: false,
                pick: pick.clone(),
                _hears: hears,
            }
        });
        typing.update(cx, |t, _| t.pick = pick.clone());
        let (on, area) = {
            let t = typing.read(cx);
            (t.on, t.area.clone())
        };
        let enabled = entry.enabled;
        let title = entry.title.clone();
        let step = |id: &'static str, sign: &'static str, about: &str, up: bool, can: bool| {
            let pick = pick.clone();
            btn(id)
                .square(30.)
                .bare()
                .icon(sign, 15.)
                .about(format!("{title}, {about}"))
                .enabled(can && enabled)
                .on_click(move |_, w, cx| pick(next(value, ladder, up), w, cx))
        };
        let less = value.is_none_or(|v| ladder.first().is_some_and(|f| v > *f));
        let ink = if value.is_none() { l.muted } else { l.fg };
        let text = value.map_or("∞".into(), short);
        let middle = if on {
            row()
                .w(u(64.))
                .overflow_hidden()
                .justify_center()
                .child(area.clone())
                .into_any_element()
        } else {
            div()
                .id("number")
                .role(Role::SpinButton)
                .aria_label(title.clone())
                .w(u(64.))
                .cursor(CursorStyle::IBeam)
                .child(
                    swap("shown", text, ink)
                        .size(if value.is_none() { 17. } else { 13. })
                        .middle(),
                )
                .when(enabled, |d| {
                    d.on_click(move |_, window, cx| {
                        let now = value.map(|n| n.to_string()).unwrap_or_default();
                        area.update(cx, |a, cx| {
                            a.set(&now, cx);
                            a.pick_all(cx)
                        });
                        let focus = area.focus_handle(cx);
                        window.focus(&focus, cx);
                        typing.update(cx, |t, cx| {
                            t.on = true;
                            cx.notify()
                        })
                    })
                })
                .into_any_element()
        };
        let less = step("less", "minus", "less", false, less);
        let more = step("more", "plus", "more", true, value.is_some());
        entry.end(
            row()
                .w(u(132.))
                .h(u(34.))
                .px(u(2.))
                .justify_between()
                .rounded(u(l.round(12.)))
                .bg(l.control)
                .border_1()
                .border_color(if on { l.accent } else { transparent_black() })
                .child(less)
                .child(middle)
                .child(more),
        )
    }
}

// ── something new ──
/// A row to write something new in; the button comes when there is something to add.
#[derive(IntoElement)]
pub struct Write {
    id: ElementId,
    hint: SharedString,
    icon: &'static str,
    act: SharedString,
    /// what is typed counts at once, there is nothing to add
    seeks: bool,
    took: Took,
}
pub fn write(id: impl Into<ElementId>, hint: impl Into<SharedString>) -> Write {
    Write {
        id: id.into(),
        hint: hint.into(),
        icon: "plus",
        act: "".into(),
        seeks: false,
        took: Rc::new(|_, _, _| {}),
    }
}
impl Write {
    /// the word on the button
    pub fn act(mut self, word: impl Into<SharedString>) -> Self {
        self.act = word.into();
        self
    }
    pub fn on_done(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.took = Rc::new(f);
        self
    }
    /// A search: it hears every letter.
    pub fn on_seek(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.icon = "search";
        self.seeks = true;
        self.took = Rc::new(f);
        self
    }
}
struct Written {
    area: Entity<Area>,
    took: Took,
    seeks: bool,
    _hears: Subscription,
}
impl Written {
    fn done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.area.read(cx).text().trim().to_owned();
        if !self.seeks {
            if text.is_empty() {
                return;
            }
            self.area.update(cx, |a, cx| a.set("", cx))
        }
        let took = self.took.clone();
        window.defer(cx, move |w, cx| took(&text, w, cx))
    }
}
impl RenderOnce for Write {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let (hint, took, seeks) = (self.hint, self.took, self.seeks);
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let area = cx.new(|cx| Area::new(window, cx).line().size(14.));
            let hears = cx.subscribe_in(&area, window, |t: &mut Written, area, e, window, cx| {
                match e {
                    AreaEvent::Changed if t.seeks => t.done(window, cx),
                    AreaEvent::Submit if !t.seeks => t.done(window, cx),
                    AreaEvent::Escape if !area.read(cx).text().is_empty() => {
                        area.update(cx, |a, cx| a.set("", cx));
                        if t.seeks {
                            t.done(window, cx)
                        }
                    }
                    AreaEvent::Escape => window.blur(cx),
                    AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                    AreaEvent::Turn(_) => window.focus_prev(cx),
                    _ => {}
                }
                cx.notify()
            });
            Written {
                area,
                took: took.clone(),
                seeks,
                _hears: hears,
            }
        });
        state.update(cx, |s, cx| {
            s.took = took;
            s.area.update(cx, |a, _| a.hint(hint))
        });
        let area = state.read(cx).area.clone();
        let (on, some) = {
            let a = area.read(cx);
            (a.focused(window), !a.text().trim().is_empty())
        };
        let hot = motion::is_hot(k);
        let back = l.fg.alpha(match () {
            _ if on => 0.07,
            _ if hot => 0.045,
            _ => 0.,
        });
        let turn = if self.icon == "plus" {
            90. * motion::turn(key((k, "turn")), on, 320., Ease::Back(1.7))
        } else {
            0.
        };
        let come = motion::turn(key((k, "come")), some && !seeks, 260., Ease::Back(1.7));
        let focus = area.focus_handle(cx);
        let ink = if on { l.accent } else { l.muted };
        warmed(
            row()
                .id(self.id)
                .w_full()
                .h(u(52.))
                .relative()
                .pl(u(24.))
                .pr(u(14.))
                .gap(u(19.))
                .cursor(CursorStyle::IBeam),
            k,
        )
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            w.focus(&focus, cx);
            w.prevent_default()
        })
        .child(
            div()
                .absolute()
                .inset(u(5.))
                .rounded(u(l.round(15.)))
                .bg(motion::dye(key((k, "back")), back, 150.)),
        )
        .child(icon_as(self.icon, 17., ink, 1., turn))
        .child(div().flex_1().min_w_0().child(area))
        .when(come > 0., |d| {
            let b = btn("add")
                .selected(true)
                .about(if self.act.is_empty() {
                    "add it".into()
                } else {
                    self.act.clone()
                })
                .on_click(move |_, w, cx| state.update(cx, |s, cx| s.done(w, cx)));
            let b = if self.act.is_empty() {
                b.icon("check", 16.)
            } else {
                b.text(self.act)
            };
            d.child(div().opacity(come.min(1.)).child(scaled(come, b)))
        })
    }
}

/// There is nothing yet, or nothing like that.
pub fn empty(sign: &str, text: impl Into<SharedString>, l: &crate::Look) -> Div {
    col()
        .w_full()
        .h(u(92.))
        .items_center()
        .justify_center()
        .gap(u(8.))
        .child(icon(sign, 22., l.muted))
        .child(label(text).max_w_full().px(u(15.)).text_color(l.muted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_long_number_is_said_shortly() {
        assert_eq!(short(9999), "9999");
        assert_eq!(short(50_000), "50k");
        assert_eq!(short(1_500_000), "1.5m");
    }
    #[test]
    fn a_number_goes_up_and_down_its_ladder() {
        const L: [u64; 3] = [20, 40, 100];
        assert_eq!(next(Some(20), &L, true), Some(40));
        assert_eq!(next(Some(30), &L, false), Some(20));
        assert_eq!(next(Some(20), &L, false), Some(20));
        // over the last one there is no limit, and back it goes to the last one
        assert_eq!(next(Some(100), &L, true), None);
        assert_eq!(next(None, &L, false), Some(100));
        assert_eq!(next(None, &L, true), None);
    }
}
