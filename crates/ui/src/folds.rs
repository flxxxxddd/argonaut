//! things that open: a line of work, a row of a panel, and the room they take while they do
use gpui::prelude::*;
use gpui::*;

use crate::kit::{col, icon, icon_as, label, line, lively, look, own, row, said, toggle, u};
use crate::look::tint;
use crate::marks::{Kind, mark, shine};
use crate::motion::{self, Ease, key};

/// The upper part of what is in it. It is as high as that part, and what is below follows.
#[derive(IntoElement)]
pub struct Unfold {
    id: ElementId,
    part: f32,
    child: AnyElement,
}
pub fn unfold(id: impl Into<ElementId>, part: f32, child: impl IntoElement) -> Unfold {
    Unfold {
        id: id.into(),
        part,
        child: child.into_any_element(),
    }
}
impl RenderOnce for Unfold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // how high it was the last time it could be seen
        let high = window.use_keyed_state(self.id, cx, |_, _| px(0.));
        let known = *high.read(cx);
        let measure = canvas(
            move |b, w, cx| {
                if *high.read(cx) != b.size.height {
                    high.update(cx, |h, _| *h = b.size.height);
                    w.refresh()
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let inside = div().w_full().relative().child(self.child).child(measure);
        if self.part >= 1. {
            return div().w_full().child(inside);
        }
        div()
            .w_full()
            .relative()
            .h((known * self.part).round())
            .overflow_hidden()
            .opacity(self.part)
            .child(inside.absolute().top_0().left_0())
    }
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Flip = Box<dyn Fn(bool, &mut Window, &mut App)>;
type Body = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

/// One line of the work between the texts of an answer: a mark, what it was, and on the right how it went. A click
/// opens what is behind it. Lines that follow each other hang on one thread.
#[derive(IntoElement)]
pub struct Work {
    id: ElementId,
    mark: AnyElement,
    text: SharedString,
    detail: SharedString,
    code: bool,
    side: SharedString,
    bad: bool,
    shines: bool,
    can: bool,
    open: bool,
    card: Option<bool>,
    threaded: bool,
    body: Option<Body>,
    flip: Option<Click>,
}
pub fn work(
    id: impl Into<ElementId>,
    mark: impl IntoElement,
    text: impl Into<SharedString>,
) -> Work {
    Work {
        id: id.into(),
        mark: mark.into_any_element(),
        text: text.into(),
        detail: "".into(),
        code: false,
        side: "".into(),
        bad: false,
        shines: false,
        can: true,
        open: false,
        card: None,
        threaded: false,
        body: None,
        flip: None,
    }
}
impl Work {
    /// in small letters after the text, when there is room
    pub fn detail(mut self, text: impl Into<SharedString>, code: bool) -> Self {
        (self.detail, self.code) = (text.into(), code);
        self
    }
    pub fn side(mut self, text: impl Into<SharedString>, bad: bool) -> Self {
        (self.side, self.bad) = (text.into(), bad);
        self
    }
    pub fn shines(mut self, on: bool) -> Self {
        self.shines = on;
        self
    }
    /// there is something to open
    pub fn can(mut self, on: bool) -> Self {
        self.can = on;
        self
    }
    pub fn open(mut self, on: bool) -> Self {
        self.open = on;
        self
    }
    /// whether it looks like a card, when that is not the same as being open
    pub fn card(mut self, on: bool) -> Self {
        self.card = Some(on);
        self
    }
    /// the next line belongs to it
    pub fn threaded(mut self, on: bool) -> Self {
        self.threaded = on;
        self
    }
    /// made only when some of it can be seen
    pub fn body<E: IntoElement>(
        mut self,
        f: impl FnOnce(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.body = Some(Box::new(move |w, cx| f(w, cx).into_any_element()));
        self
    }
    pub fn on_flip(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.flip = Some(Box::new(f));
        self
    }
}
impl RenderOnce for Work {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let card = motion::turn(
            key((k, "card")),
            self.card.unwrap_or(self.open),
            240.,
            Ease::Out,
        );
        let reveal = motion::turn(key((k, "reveal")), self.open, 300., Ease::Quint);
        let hot = motion::is_hot(k) && self.can;
        let force = motion::go(
            key((k, "force")),
            if hot { 0.75 } else { 0. },
            140.,
            Ease::Linear,
        )
        .max(card);
        let ink = if card > 0.5 || self.shines {
            l.fg
        } else {
            tint(l.muted, l.fg.alpha(0.45))
        };
        let arrow = motion::go(
            key((k, "arrow")),
            if hot || self.open { 1. } else { 0.35 },
            140.,
            Ease::Linear,
        );
        let name = self.id.to_string();
        let head = lively(
            div()
                .id(self.id.clone())
                .debug_selector(move || name)
                .role(Role::Button)
                .aria_label(self.text.clone()),
            k,
        )
        .h(u(36.))
        .w_full()
        .flex()
        .items_center()
        .pl(u(12.))
        .pr(u(12.))
        .when(self.can, |d| d.cursor_pointer())
        .child(div().size(u(18.)).flex_none().child(self.mark))
        .child(
            line()
                .child(shine(crate::one_line(&self.text), self.shines, ink, cx))
                .ml(u(12.))
                .text_color(motion::dye(key((k, "ink")), ink, 150.)),
        )
        .child(
            said(crate::one_line(&self.detail))
                .flex_1()
                .ml(u(12.))
                .mr(u(10.))
                .text_size(u(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(l.muted.alpha(0.75))
                .when(self.code, |d| d.font_family(l.mono.clone()))
                .opacity(1. - card),
        )
        .when(!self.side.is_empty(), |d| {
            d.child(
                label(self.side)
                    .flex_none()
                    .text_size(u(12.))
                    .text_color(if self.bad { l.danger } else { l.muted }),
            )
        })
        .when(self.can, |d| {
            d.child(div().ml(u(6.)).opacity(arrow).child(icon_as(
                "chevron-right",
                14.,
                l.muted,
                1.,
                90. * reveal,
            )))
        })
        .when_some(self.flip.filter(|_| self.can), |d, f| {
            d.on_click(move |e, w, cx| {
                cx.stop_propagation();
                f(e, w, cx)
            })
        });
        let body = self.body.filter(|_| reveal > 0.).map(|f| f(window, cx));
        div()
            .w_full()
            .relative()
            .rounded(u(l.round(16.)))
            .bg(l.card.alpha(l.card.a * force))
            .when(self.threaded, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(u(20.))
                        .top(u(29.))
                        .bottom(u(-14.))
                        .w(u(1.5))
                        .rounded(u(1.))
                        .bg(l.fg.alpha(0.13 * (1. - card))),
                )
            })
            .child(head)
            .when_some(body, |d, body| {
                d.child(unfold(
                    ElementId::from(("work", k)),
                    reveal,
                    div().pl(u(42.)).pr(u(14.)).pb(u(14.)).child(body),
                ))
            })
    }
}

/// A row of a panel that opens: its name and state, and under it the text and what can be done.
#[derive(IntoElement)]
pub struct Fold {
    id: ElementId,
    title: SharedString,
    detail: SharedString,
    words: SharedString,
    icon: SharedString,
    mark: Option<Kind>,
    danger: bool,
    open: bool,
    first: bool,
    on: Option<bool>,
    flip: Option<Click>,
    switch: Option<Flip>,
    body: Vec<AnyElement>,
    acts: Vec<AnyElement>,
}
pub fn fold(id: impl Into<ElementId>, title: impl Into<SharedString>, open: bool) -> Fold {
    Fold {
        id: id.into(),
        title: title.into(),
        detail: "".into(),
        words: "".into(),
        icon: "".into(),
        mark: None,
        danger: false,
        open,
        first: false,
        on: None,
        flip: None,
        switch: None,
        body: vec![],
        acts: vec![],
    }
}
impl Fold {
    pub fn detail(mut self, text: impl Into<SharedString>) -> Self {
        self.detail = text.into();
        self
    }
    /// shown as it is, never as markup
    pub fn words(mut self, text: impl Into<SharedString>) -> Self {
        self.words = text.into();
        self
    }
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = name.into();
        self
    }
    pub fn mark(mut self, kind: Kind) -> Self {
        self.mark = Some(kind);
        self
    }
    pub fn danger(mut self, on: bool) -> Self {
        self.danger = on;
        self
    }
    /// nothing is above it
    pub fn first(mut self, on: bool) -> Self {
        self.first = on;
        self
    }
    pub fn on_flip(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.flip = Some(Box::new(f));
        self
    }
    /// it has a switch at its end
    pub fn switch(mut self, on: bool, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on = Some(on);
        self.switch = Some(Box::new(f));
        self
    }
    /// what is above its buttons, over the whole width
    pub fn body(mut self, child: impl IntoElement) -> Self {
        self.body.push(child.into_any_element());
        self
    }
    pub fn act(mut self, child: impl IntoElement) -> Self {
        self.acts.push(child.into_any_element());
        self
    }
    pub fn acts(mut self, all: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.acts
            .extend(all.into_iter().map(|a| a.into_any_element()));
        self
    }
}
impl RenderOnce for Fold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let reveal = motion::turn(key((k, "reveal")), self.open, 300., Ease::Quint);
        let back = motion::go(
            key((k, "back")),
            if self.open {
                0.07
            } else if motion::is_hot(k) {
                0.09
            } else {
                0.
            },
            150.,
            Ease::Linear,
        );
        let name = self.id.to_string();
        let leads = self.mark.is_some() || !self.icon.is_empty();
        let head = lively(
            div()
                .id(self.id.clone())
                .debug_selector(move || name)
                .role(Role::Button)
                .aria_label(self.title.clone()),
            k,
        )
        .w_full()
        .min_h(u(54.))
        .py(u(10.))
        .pl(u(if leads { 16. } else { 18. }))
        .pr(u(18.))
        .flex()
        .items_center()
        .gap(u(12.))
        .cursor_pointer()
        .when_some(self.mark, |d, kind| {
            d.child(
                div()
                    .w(u(32.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(mark(("fold-mark", k), kind).size(20.)),
            )
        })
        .when(self.mark.is_none() && !self.icon.is_empty(), |d| {
            d.child(
                div()
                    .size(u(32.))
                    .flex_none()
                    .rounded(u(10.))
                    .bg(l.control)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(
                        &self.icon,
                        17.,
                        if self.danger { l.danger } else { l.accent },
                    )),
            )
        })
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(said(crate::one_line(&self.title)).text_size(u(14.)))
                .when(!self.detail.is_empty(), |d| {
                    d.child(
                        said(self.detail.clone())
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if self.danger { l.danger } else { l.muted })
                            .when(self.open, |d| d.whitespace_normal().line_clamp(6)),
                    )
                }),
        )
        .map(|d| match (self.on, self.switch) {
            (Some(on), Some(f)) => d.child(toggle(("fold-switch", k), on).on_flip(f)),
            _ => d.child(icon_as("chevron-right", 15., l.muted, 1., 90. * reveal)),
        })
        .when_some(self.flip, |d, f| {
            d.on_click(move |e, w, cx| {
                cx.stop_propagation();
                f(e, w, cx)
            })
        });
        let words = self.words;
        let inside = (reveal > 0.).then(|| {
            col()
                .px(u(18.))
                .pb(u(14.))
                .gap(u(8.))
                .when(!words.is_empty(), |d| {
                    d.child(
                        div()
                            .id(("fold-words", k))
                            .max_h(u(240.))
                            .overflow_y_scroll()
                            .p(u(10.))
                            .rounded(u(13.))
                            .bg(l.control)
                            .font_family(l.mono.clone())
                            .text_size(u(12.))
                            .line_height(relative(1.4))
                            .child(crate::words::words(words, key((k, "words")), 0)),
                    )
                })
                .children(self.body)
                .when(!self.acts.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap(u(6.)).children(self.acts))
                })
        });
        div()
            .w_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset(u(4.))
                    .rounded(u(16.))
                    .bg(l.accent.alpha(back)),
            )
            .when(!self.first, |d| {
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
            .child(head)
            .when_some(inside, |d, inside| {
                d.child(unfold(ElementId::from(("fold", k)), reveal, inside))
            })
    }
}

/// One step of a list of steps, on a thread with the next one.
pub fn todo(id: impl Into<ElementId>, text: &str, state: &str, last: bool, l: &crate::Look) -> Div {
    let kind = match state {
        "active" => Kind::Run,
        "done" => Kind::Done,
        "failed" => Kind::Fail,
        _ => Kind::Open,
    };
    row()
        .relative()
        .items_start()
        .min_h(u(30.))
        .py(u(5.))
        .gap(u(12.))
        .when(!last, |d| {
            d.child(
                div()
                    .absolute()
                    .left(u(8.25))
                    .top(u(26.))
                    .bottom(u(-4.))
                    .w(u(1.5))
                    .rounded(u(1.))
                    .bg(l.fg.alpha(0.13)),
            )
        })
        .child(mark(id, kind).size(18.))
        .child(
            said(text.to_owned())
                .flex_1()
                .whitespace_normal()
                .font_weight(if state == "active" {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(match state {
                    "active" => l.fg,
                    "done" => l.muted,
                    "failed" => l.danger,
                    _ => tint(l.muted, l.fg.alpha(0.45)),
                }),
        )
}
