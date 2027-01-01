//! Models with a search: names of your own first, then the ones with a star, then the rest by server.
use argonaut_client::{
    names::{self, Row, Shown, Want},
    protocol::{Command, Text},
    race::SEVERAL,
    words::one_line,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    flow::{Flow, Line},
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, parts::faces, side::changes::tick};

/// Which of them are wanted.
#[derive(Clone, Default)]
pub struct Asks {
    /// the one that is chosen
    pub value: Text,
    /// names of your own too
    pub aliases: bool,
    /// one server only; what is missing there can be put there by hand
    pub only: Option<Text>,
    /// those that draw. servers do not say which: the names do, and what is typed looks through all
    pub images: bool,
    /// several can be chosen at once, and these are to begin with
    pub several: Option<Vec<Text>>,
}
#[derive(Clone, Debug)]
pub enum Picked {
    Model(Text),
    /// these, or none when it is one model again
    Several(Vec<Text>),
    Escape,
}
pub struct Models {
    /// how high it may get
    pub room: f32,
    host: Entity<Host>,
    asks: Asks,
    find: Entity<Area>,
    list: Flow<Row>,
    was: Vec<Row>,
    /// the one that the keyboard is at
    at: Option<usize>,
    /// those with a tick, while several are chosen
    ticked: Option<Vec<Text>>,
    _subs: [Subscription; 2],
}
impl EventEmitter<Picked> for Models {}
impl Focusable for Models {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}

impl Models {
    pub fn new(
        host: Entity<Host>,
        asks: Asks,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = match () {
            _ if asks.images => "an image model, or type to see all",
            _ if asks.only.is_some() => "find, or type an id to add",
            _ => "find a model",
        };
        let find = cx.new(|cx| Area::new(window, cx).line().hinted(hint));
        let _subs = [
            cx.observe(&host, |m, _, cx| m.follow(cx)),
            cx.subscribe_in(&find, window, |m, _, e, window, cx| m.hears(e, window, cx)),
        ];
        let mut m = Self {
            room: 460.,
            host,
            asks,
            find,
            list: Flow::new(2., 0.),
            was: vec![],
            at: None,
            ticked: None,
            _subs,
        };
        m.follow(cx);
        m
    }
    /// Another one is chosen, or another server is looked at.
    pub fn asks(&mut self, asks: Asks, cx: &mut Context<Self>) {
        if self.asks.only != asks.only {
            self.list = Flow::new(2., 0.);
            self.was.clear();
            self.find.update(cx, |f, cx| f.set("", cx))
        }
        self.asks = asks;
        self.follow(cx)
    }
    /// More than one is chosen, or one again.
    pub fn several(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.ticked.is_some() {
            return;
        }
        let first = self.asks.several.clone().unwrap_or_default();
        self.ticked = on.then(|| {
            let cfg = &self.host.read(cx).desk.config;
            let here = |m: &Text| cfg.route(m).is_some_and(|(s, _)| cfg.server(s).is_some());
            first.into_iter().filter(here).take(SEVERAL).collect()
        });
        cx.emit(Picked::Several(self.ticked.clone().unwrap_or_default()));
        cx.notify()
    }
    /// A click on one of them.
    fn take(&mut self, model: &Text, cx: &mut Context<Self>) {
        let Some(all) = &mut self.ticked else {
            return cx.emit(Picked::Model(model.clone()));
        };
        match all.iter().position(|m| m == model) {
            Some(i) => {
                all.remove(i);
            }
            None if all.len() < SEVERAL => all.push(model.clone()),
            None => return,
        }
        let all = all.clone();
        cx.emit(Picked::Several(all));
        // the next one is looked for from the start
        if !self.words(cx).is_empty() {
            self.find.update(cx, |f, cx| f.set("", cx));
            self.follow(cx)
        }
        cx.notify()
    }
    /// How high all of it would be.
    pub fn high(&self) -> f32 {
        let list = if self.was.is_empty() {
            50.
        } else {
            self.list.high()
        };
        let under = if self.asks.several.is_some() { 54. } else { 0. };
        56. + list + under
    }
    fn words(&self, cx: &App) -> String {
        self.find.read(cx).text().trim().to_owned()
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let words = self.words(cx);
        let want = Want {
            words: &words,
            aliases: self.asks.aliases,
            only: self.asks.only.as_deref(),
            images: self.asks.images,
        };
        let rows = names::rows(&self.host.read(cx).desk.config, &want);
        if rows == self.was {
            return;
        }
        let line = |r: &Row| {
            let (key, high) = match r {
                Row::Head(h) => (key(("head", h)), 32.),
                Row::Model(m) => (key(&m.model), if m.detail.is_empty() { 42. } else { 48. }),
            };
            Line {
                key,
                high,
                what: r.clone(),
            }
        };
        self.list.set(rows.iter().map(line).collect());
        let first = rows.iter().position(|r| matches!(r, Row::Model(_)));
        self.at = first.filter(|_| !words.is_empty());
        self.was = rows
    }
    fn hears(&mut self, e: &AreaEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            AreaEvent::Changed => {
                self.list.roll.to_top();
                self.follow(cx)
            }
            AreaEvent::Submit => match self.at.and_then(|i| self.was.get(i)) {
                Some(Row::Model(m)) => {
                    let model = m.model.clone();
                    self.take(&model, cx)
                }
                _ if self.ticked.is_some() => cx.emit(Picked::Escape),
                _ => self.add(cx),
            },
            AreaEvent::Escape if !self.words(cx).is_empty() => {
                self.find.update(cx, |f, cx| f.set("", cx));
                self.follow(cx)
            }
            AreaEvent::Escape => cx.emit(Picked::Escape),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => cx.notify(),
        }
    }
    /// What can be put there by hand.
    fn fresh(&self, cx: &App) -> Option<(Text, String)> {
        let (server, name) = (self.asks.only.clone()?, self.words(cx));
        let known = |r: &Row| matches!(r, Row::Model(m) if *m.id == *name);
        (!name.is_empty() && !self.was.iter().any(known)).then_some((server, name))
    }
    fn add(&mut self, cx: &mut Context<Self>) {
        if let Some((id, name)) = self.fresh(cx) {
            let add = Command::ModelAdd {
                id,
                model: name.as_str().into(),
            };
            self.host.update(cx, |h, cx| h.tell(add, cx));
            self.find.update(cx, |f, cx| f.set("", cx));
            self.follow(cx)
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let by: isize = match e.keystroke.key.as_str() {
            "down" => 1,
            "up" => -1,
            _ => return,
        };
        cx.stop_propagation();
        let mut i = self.at.map_or(-1, |i| i as isize) + by;
        while let Some(r) = usize::try_from(i).ok().and_then(|i| self.was.get(i)) {
            if matches!(r, Row::Model(_)) {
                self.at = Some(i as usize);
                self.list.bring(i as usize, window);
                return cx.notify();
            }
            i += by
        }
    }
    fn model(&self, m: &Shown, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let ticked = self.ticked.as_ref().map(|t| t.contains(&m.model));
        let full = self.ticked.as_ref().is_some_and(|t| t.len() >= SEVERAL);
        let chosen = ticked.is_none() && self.asks.value == m.model;
        let here = self
            .at
            .and_then(|i| self.was.get(i))
            .is_some_and(|r| matches!(r, Row::Model(x) if x.model == m.model));
        let base = match () {
            _ if here => l.accent.alpha(0.19),
            _ if ticked == Some(true) => l.accent.alpha(0.12),
            _ => transparent_black(),
        };
        let ink = if chosen { l.accent_fg } else { l.fg };
        let own = self.asks.only.is_some() && m.own;
        // it jumps up when it was given, and the row goes to its new place
        let shine = motion::since(key(("star", &m.model, cx.entity_id())), m.star);
        let (size, turn) = match shine {
            Some(t) if t < 460. => (
                0.3 + 0.7 * motion::part(t, 0., 460., Ease::Back(4.)),
                -72. * (1. - motion::part(t, 0., 460., Ease::Out)),
            ),
            _ => (1., 0.),
        };
        let star = |hot: bool| {
            let k = key(("star-shown", &m.model, cx.entity_id()));
            let shown = motion::turn(k, hot || m.star, 130., Ease::Linear);
            let ink = match () {
                _ if chosen => l.accent_fg,
                _ if m.star => l.accent,
                _ => l.muted,
            };
            let host = self.host.clone();
            let star = Command::Star {
                model: m.model.clone(),
                on: !m.star,
            };
            btn("star")
                .square(32.)
                .bare()
                .about(if m.star {
                    "take the star away"
                } else {
                    "keep it at the top"
                })
                .drawn(
                    icon_as(
                        if m.star { "star-filled" } else { "star" },
                        17.,
                        ink,
                        size,
                        turn,
                    )
                    .opacity(shown),
                )
                .on_click(move |_, _, cx| host.update(cx, |h, cx| h.tell(star.clone(), cx)))
        };
        let drop = || {
            let drop = Command::ModelDrop {
                id: self.asks.only.clone().unwrap_or_default(),
                model: m.id.clone(),
            };
            let host = self.host.clone();
            btn("drop")
                .square(32.)
                .bare()
                .icon("trash", 16.)
                .about("take it off the list")
                .on_click(move |_, _, cx| host.update(cx, |h, cx| h.tell(drop.clone(), cx)))
        };
        let model = m.model.clone();
        let tick = ticked.map(|on| {
            let k = key(("ticked", &m.model, cx.entity_id()));
            div().pr(u(8.)).child(tick(k, on, !full, &l))
        });
        tile(
            "model",
            Tile::new(base, l.round(15.)).selected(chosen),
            window,
            cx,
            |d, hot| {
                d.flex()
                    .items_center()
                    .pl(u(7.))
                    .pr(u(5.))
                    .gap(u(11.))
                    .child(
                        badge(
                            m.icon,
                            30.,
                            ink,
                            if chosen {
                                l.accent_fg.alpha(0.14)
                            } else {
                                l.control
                            },
                        )
                        .rounded(u(l.round(10.))),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                if m.alias {
                                    label(m.name.clone())
                                } else {
                                    said(one_line(&m.name))
                                }
                                .text_size(u(14.))
                                .text_color(ink),
                            )
                            .when(!m.detail.is_empty(), |d| {
                                d.child(
                                    said(one_line(&m.detail))
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(if chosen { l.accent_fg } else { l.muted }),
                                )
                            }),
                    )
                    .when(own && hot, |d| d.child(drop()))
                    .when(!m.alias && tick.is_none(), |d| d.child(star(hot)))
                    .children(tick)
            },
        )
        .size_full()
        .on_click(cx.listener(move |m, _, _, cx| m.take(&model, cx)))
        .into_any_element()
    }
    /// Under the list: from one model to several, and who they are.
    fn foot(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.asks.several.as_ref()?;
        let l = look(cx);
        let k = key(("several", cx.entity_id()));
        // one goes, the other comes
        let shown = motion::since(k, self.ticked.is_some())
            .map_or(1., |t| motion::part(t, 0., 260., Ease::Out));
        let inside = match &self.ticked {
            None => tile(
                "several",
                Tile::new(l.control, l.round(15.)),
                window,
                cx,
                |d, hot| {
                    let k = key((k, "spread"));
                    let apart = motion::turn(k, hot, 260., Ease::Back(2.));
                    d.flex()
                        .items_center()
                        .px(u(13.))
                        .gap(u(13.))
                        .child(icon_as("columns", 18., l.accent, 1. + 0.14 * apart, 0.))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(label("ask several at once").text_size(u(13.)))
                                .child(
                                    quiet("side by side, and you take the best answer", &l)
                                        .text_size(u(11.)),
                                ),
                        )
                        .child(icon("chevron-right", 15., l.muted))
                },
            )
            .size_full()
            .on_click(cx.listener(|m, _, _, cx| m.several(true, cx)))
            .into_any_element(),
            Some(all) => {
                let cfg = &self.host.read(cx).desk.config;
                let brands: Vec<_> = all.iter().map(|m| names::brand(cfg.target(m))).collect();
                let (word, more) = match all.len() {
                    0 => ("no model yet".into(), "tick two to four of them"),
                    1 => ("one model".into(), "tick one more at least"),
                    n if n < SEVERAL => (format!("{n} models"), "each of them is paid for"),
                    n => (format!("{n} models"), "that is as many as there can be"),
                };
                row()
                    .size_full()
                    .pl(u(10.))
                    .pr(u(6.))
                    .gap(u(10.))
                    .rounded(u(l.round(15.)))
                    .bg(l.accent.alpha(0.12))
                    .when(!brands.is_empty(), |d| {
                        d.child(faces("faces", &brands, 24., l.under(l.float), &l, window))
                    })
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(swap("count", word, l.fg))
                            .child(swap("more", more, l.muted).size(11.)),
                    )
                    .child(
                        btn("one")
                            .square(34.)
                            .bare()
                            .icon("x", 15.)
                            .about("one model again")
                            .on_click(cx.listener(|m, _, _, cx| m.several(false, cx))),
                    )
                    .child(
                        btn("done")
                            .high(34.)
                            .selected(true)
                            .text("done")
                            .enabled(all.len() > 1)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Picked::Escape))),
                    )
                    .into_any_element()
            }
        };
        Some(
            div()
                .flex_none()
                .mt(u(8.))
                .w_full()
                .h(u(46.))
                .opacity(shown)
                .child(inside)
                .into_any_element(),
        )
    }
}
impl Render for Models {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let color = l.under(l.float);
        // the list is drawn with what all of this knows
        let mut list = std::mem::replace(&mut self.list, Flow::new(0., 0.));
        let me = &*self;
        let drawn = list.draw("models", color, window, cx, |r, window, cx| match r {
            Row::Head(text) => row()
                .size_full()
                .items_end()
                .pl(u(12.))
                .pb(u(5.))
                .child(
                    label(text.to_string())
                        .text_size(u(12.))
                        .text_color(l.accent),
                )
                .into_any_element(),
            Row::Model(m) => me.model(m, window, cx),
        });
        self.list = list;
        let fresh = self.fresh(cx);
        let words = self.words(cx);
        let more = if fresh.is_some() { 42. } else { 0. };
        let high = (self.high() + more).min(self.room);
        let add = fresh.map(|(_, name)| {
            tile(
                "add",
                Tile::new(transparent_black(), l.round(15.)),
                window,
                cx,
                |d, _| {
                    d.flex()
                        .items_center()
                        .pl(u(13.))
                        .pr(u(12.))
                        .gap(u(18.))
                        .child(icon("plus", 17., l.accent))
                        .child(said(format!("add {name}")))
                },
            )
            .flex_none()
            .w_full()
            .h(u(40.))
            .on_click(cx.listener(|m, _, _, cx| m.add(cx)))
        });
        let nothing = self.was.is_empty() && add.is_none();
        let foot = self.foot(window, cx);
        col()
            .w_full()
            .h(u(high))
            .on_key_down(cx.listener(Self::key))
            .child(
                field(&self.find, "search", window, cx)
                    .h(u(42.))
                    .flex_none(),
            )
            .child(
                div()
                    .mt(u(10.))
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(drawn)
                    .when(nothing, |d| {
                        d.child(
                            label(if words.is_empty() {
                                "no models yet"
                            } else {
                                "nothing like that"
                            })
                            .absolute()
                            .top(u(10.))
                            .w_full()
                            .text_center()
                            .text_color(l.muted),
                        )
                    }),
            )
            .children(add)
            .children(foot)
    }
}
