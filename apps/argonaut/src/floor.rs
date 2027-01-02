//! The middle of the page: how the open chats stand there, and how they are moved. One is taken by its name and the
//! others make room while it is held; the lines between them are pulled; one can have all of the room for a while.
use std::{cell::Cell, rc::Rc};

use argonaut_client::{
    grid::{Area, GAP, Grid, LEAST, Laid, Place, Seat, Side},
    protocol::Text,
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{
    column::Stand,
    page::{EDGE, LISTING, Page, TOP},
};

/// A press becomes a pull when it has moved so far.
const SLACK: f32 = 6.;
/// The line between two can be taken so far from it.
const GRIP: f32 = 9.;

/// What is held.
#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    Seat(Seat),
    /// a chat of the list
    Chat(Text),
}
#[derive(Clone, Debug)]
pub struct Held {
    pub load: Load,
    title: SharedString,
    from: Point<Pixels>,
    at: Point<Pixels>,
    /// it has left its place
    pub live: bool,
    over: Option<(Seat, Side)>,
}
impl Held {
    fn seat(&self) -> Seat {
        match &self.load {
            Load::Seat(s) => *s,
            Load::Chat(_) => Seat::Hole,
        }
    }
}
/// A line that is pulled: where that began, and how large the two beside it were.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pull {
    pile: usize,
    row: Option<usize>,
    from: Point<Pixels>,
    one: f32,
    two: f32,
}
#[derive(Default)]
pub struct Floor {
    pub held: Option<Held>,
    pull: Option<Pull>,
    /// this one has all of the room
    pub whole: Option<Seat>,
    /// the one that had it last, while it goes back
    was: Option<Seat>,
    /// as all of them stand when nothing is held
    laid: Laid,
    /// on the screen
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// the first of the columns that are seen, and how many there is room for
    from: usize,
    fits: usize,
    /// how they stood in the last frame, and since when they stand in another way
    shape: u64,
    moves: Option<std::time::Instant>,
}
impl Floor {
    pub fn hidden(&self) -> usize {
        self.laid.places.iter().filter(|p| !p.seen).count()
    }
    /// All go to their places from here on, they do not jump.
    fn stir(&mut self) {
        self.moves = Some(motion::now())
    }
    fn point(&self, at: Point<Pixels>, one: f32) -> (f32, f32) {
        let b = self.bounds.get();
        (
            f32::from(at.x - b.left()) / one,
            f32::from(at.y - b.top()) / one,
        )
    }
}

impl Page {
    fn grid<'a>(&self, cx: &'a App) -> &'a Grid {
        &self.host.read(cx).desk.grid
    }
    pub fn several(&self, cx: &App) -> bool {
        self.grid(cx).len() > 1
    }

    // ── by the keys ──
    /// To the one on that side.
    pub fn go(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(window, cx);
        if let Some(seat) = self.grid(cx).next(here, side) {
            self.floor.whole = None;
            self.enter(seat, window, cx)
        }
    }
    /// The one that is written in goes a step to that side.
    pub fn carry(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.here(window, cx);
        self.floor.whole = None;
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.grid.shift(here, side)));
        self.enter(here, window, cx)
    }
    /// All of the room for one, and back.
    pub fn whole(&mut self, seat: Seat, window: &mut Window, cx: &mut Context<Self>) {
        self.floor.whole = (self.floor.whole != Some(seat) && self.several(cx)).then_some(seat);
        self.enter(seat, window, cx)
    }

    // ── by the mouse ──
    pub fn hold(&mut self, load: Load, title: SharedString, at: Point<Pixels>) {
        self.floor.held = Some(Held {
            load,
            title,
            from: at,
            at,
            live: false,
            over: None,
        })
    }
    /// A chat of the list, which may be open already.
    pub fn hold_chat(&mut self, chat: &Text, title: SharedString, at: Point<Pixels>, cx: &App) {
        let load = match self.host.read(cx).desk.at(chat) {
            Some(id) => Load::Seat(Seat::Talk(id)),
            None => Load::Chat(chat.clone()),
        };
        self.hold(load, title, at)
    }
    pub fn holds(&self) -> bool {
        self.floor.held.as_ref().is_some_and(|h| h.live)
    }
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.floor.held = None;
        cx.notify()
    }
    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let one = f32::from(at(1., window));
        if e.pressed_button != Some(MouseButton::Left) {
            // it was let go where nobody could see it
            if self.floor.held.take().is_some() || self.floor.pull.take().is_some() {
                cx.notify()
            }
            return;
        }
        if let Some(p) = self.floor.pull {
            let by = match p.row {
                None => e.position.x - p.from.x,
                Some(_) => e.position.y - p.from.y,
            };
            let least = if p.row.is_none() { LEAST.0 } else { LEAST.1 };
            let all = p.one + p.two;
            let first = (p.one + f32::from(by) / one).clamp(least, (all - least).max(least));
            self.host.update(cx, |h, cx| {
                h.with_desk(cx, |d| d.grid.pull(p.pile, p.row, first, all - first))
            });
            return cx.notify();
        }
        let (x, y) = self.floor.point(e.position, one);
        let Some(mut held) = self.floor.held.take() else {
            return;
        };
        held.at = e.position;
        let far = (e.position - held.from).magnitude() as f32 / one;
        if !held.live && far > SLACK {
            held.live = true;
            self.drawer = false;
            self.floor.whole = None;
            self.close_pane(cx)
        }
        if held.live {
            held.over = self
                .grid(cx)
                .under(&self.floor.laid, held.seat(), x, y)
                // a chat that is not open has no place the other could go to
                .filter(|o| held.seat() != Seat::Hole || o.1 != Side::Middle || self.another(cx));
            cx.notify()
        }
        self.floor.held = Some(held)
    }
    fn dropped_at(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.floor.pull = None;
        let Some(held) = self.floor.held.take().filter(|h| h.live) else {
            return;
        };
        cx.notify();
        if let Some((by, side)) = held.over {
            match &held.load {
                Load::Seat(s) => {
                    let s = *s;
                    self.host
                        .update(cx, |h, cx| h.with_desk(cx, |d| d.grid.put(s, by, side)));
                    return self.enter(s, window, cx);
                }
                Load::Chat(chat) => self.bring(chat, by, side, window, cx),
            }
        }
        self.home(window, cx)
    }
    /// A chat of the list comes to this place.
    fn bring(
        &mut self,
        chat: &str,
        by: Seat,
        side: Side,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.host.update(cx, |h, cx| {
            h.with_desk(cx, |d| match (d.at(chat), by) {
                (Some(id), _) => {
                    d.grid.put(Seat::Talk(id), by, side);
                    d.face(id)
                }
                // in the place of the other
                (None, Seat::Talk(id)) if side == Side::Middle => {
                    d.face(id);
                    d.open(chat)
                }
                _ => {
                    let side = if side == Side::Middle {
                        Side::Right
                    } else {
                        side
                    };
                    d.add(chat, by, side);
                }
            })
        });
        self.follow(window, cx)
    }

    // ── how it looks ──
    /// `wide` is what the chats have now, `least` what they will have when nothing moves any more.
    pub fn floor(
        &mut self,
        k: u64,
        wide: f32,
        high: f32,
        least: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let front = Seat::Talk(self.front(cx));
        // what is written in is always seen
        let here = self.here(window, cx);
        let grid = self.grid(cx).clone();
        if self.floor.whole.is_some_and(|s| grid.find(s).is_none()) || grid.len() < 2 {
            self.floor.whole = None
        }
        // as many of the columns as there is room for, and always the one in front
        let sight = |g: &Grid, from: usize, seat: Seat| {
            let fits = g.fits(least, 400.);
            let from = from.min(g.piles.len() - fits);
            let at = g.find(seat).map_or(from, |f| f.0);
            (from.min(at).max((at + 1).saturating_sub(fits)), fits)
        };
        let (from, fits) = sight(&grid, self.floor.from, here);
        (self.floor.from, self.floor.fits) = (from, fits);
        self.floor.laid = grid.lay(wide, high, from, fits, here);

        // while something is held they already stand as they will when it is let go
        let live = self.floor.held.clone().filter(|h| h.live);
        let target = live.as_ref().and_then(|h| h.over.map(|o| (h.seat(), o)));
        let (shown, from, fits) = match target {
            Some((seat, (by, side))) => {
                let mut g = grid.clone();
                if seat == Seat::Hole && side == Side::Middle {
                    if let Some((i, j)) = g.find(by) {
                        g.piles[i].cells[j].seat = Seat::Hole
                    }
                } else {
                    g.put(seat, by, side)
                }
                let (from, fits) = sight(&g, from, seat);
                (g.lay(wide, high, from, fits, seat), from, fits)
            }
            None => (self.floor.laid.clone(), from, fits),
        };
        let whole = self.floor.whole;
        let places: Vec<_> = shown
            .places
            .iter()
            .map(|p| (p.seat, p.pile, p.row))
            .collect();
        let shape = key((places, whole, from, fits));
        if self.floor.shape != shape {
            if self.floor.shape != 0 {
                self.floor.stir()
            }
            self.floor.shape = shape
        }
        // only what changes its place moves, not the first look and not the width of the window
        let moving = self
            .floor
            .moves
            .is_some_and(|t| motion::after(t, 0., 420., Ease::Linear) < 1.);
        let ms = if moving { 380. } else { 0. };
        if whole.is_some() {
            self.floor.was = whole
        } else if !moving {
            self.floor.was = None
        }

        let held = live.as_ref().map(Held::seat);
        let last = (from + fits).saturating_sub(1);
        let mut low = vec![];
        let mut top = vec![];
        for p in &shown.places {
            let all = whole == Some(p.seat);
            let to = if all {
                Area {
                    x: 0.,
                    y: 0.,
                    w: wide,
                    h: high,
                }
            } else {
                p.at
            };
            let go = |what: &str, to: f32| motion::go(key((k, what, p.seat)), to, ms, Ease::Quint);
            let now = Area {
                x: go("x", to.x),
                y: go("y", to.y),
                w: go("w", to.w),
                h: go("h", to.h),
            };
            if now.x <= -now.w || now.x >= wide || now.h < 1. {
                continue;
            }
            // under one that has all of the room nothing is to be seen
            if whole.is_some() && !all && !moving {
                continue;
            }
            let mut stand = Stand {
                wide: now.w,
                high: now.h,
                front: p.seat == front || p.seat == here,
                alone: grid.len() == 1,
                whole: all,
                // under one that grows nobody shows the buttons of the page a second time
                first: all || whole.is_none() && p.pile == from && p.row == 0,
                last: all || whole.is_none() && p.pile == last && p.row == 0,
                edges: (true, true),
            };
            stand.edges = (all || p.pile == from, all || p.pile == last);
            let lifted = held == Some(p.seat);
            let over = self.floor.was == Some(p.seat);
            let line = (p.pile > from, p.row > 0);
            let more = shown
                .places
                .iter()
                .any(|q| q.pile == p.pile && q.row > p.row);
            let cell = self.cell(
                p.seat,
                now,
                stand,
                line,
                more,
                (lifted, over, moving),
                window,
                cx,
            );
            if lifted || over {
                top.push(cell)
            } else {
                low.push(cell)
            }
        }
        let quiet = live.is_none() && whole.is_none() && !moving;
        let seams: Vec<_> = self.floor.laid.seams.clone();
        let seams = quiet.then(|| {
            seams
                .into_iter()
                .map(|s| self.seam(k, s, &l, cx))
                .collect::<Vec<_>>()
        });
        let bounds = self.floor.bounds.clone();
        div()
            .size_full()
            .relative()
            .when(grid.len() > 1 || live.is_some(), |d| d.overflow_hidden())
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(low)
            .children(top)
            .children(seams.into_iter().flatten())
            .into_any_element()
    }
    #[allow(clippy::too_many_arguments)]
    fn cell(
        &mut self,
        seat: Seat,
        at: Area,
        stand: Stand,
        (left, above): (bool, bool),
        more: bool,
        (lifted, over, moving): (bool, bool, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let id = key(seat);
        let inside = match seat {
            Seat::Talk(id) => self.column(id, cx).map(|c| {
                let shown = if stand.front { self.pane_kind(cx) } else { "" };
                c.update(cx, |c, _| (c.stand, c.shown) = (stand, shown));
                c.into_any_element()
            }),
            Seat::Shell(n) => self.shell(n, cx).map(|t| {
                t.update(cx, |t, _| t.stand = stand);
                t.into_any_element()
            }),
            Seat::Stage => self.stage.clone().map(|s| {
                s.update(cx, |s, _| s.stand = stand);
                s.into_any_element()
            }),
            Seat::Hole => None,
        };
        let came = window.use_keyed_state(("came", id), cx, |_, _| motion::now());
        let grown = if moving {
            motion::after(*came.read(cx), 0., 420., Ease::Back(1.4))
        } else {
            1.
        };
        let lift = motion::go(key((id, "lift")), lifted as u8 as f32, 200., Ease::Out);
        let free = lift > 0. || stand.whole || over;
        div()
            .absolute()
            .left(u(at.x))
            .top(u(at.y))
            .w(u(at.w))
            .h(u(at.h))
            .overflow_hidden()
            // nothing shines through what goes over the others
            .when(moving && (over || lift > 0.), |d| {
                d.bg(look::tint(l.bg.alpha(1.), l.panel))
            })
            .when(left && !free, |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(u(if above { 0. } else { 6. }))
                        .bottom(u(if more { 0. } else { 6. }))
                        .w(px(1.))
                        .bg(l.line),
                )
            })
            .child(div().size_full().opacity(1. - 0.6 * lift).child(scaled(
                0.97 + 0.03 * grown,
                div().size_full().children(inside),
            )))
            // here it will stand
            .when(lift > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .inset(u(3. + 9. * (1. - lift)))
                        .rounded(u(l.round(20.)))
                        .border_2()
                        .border_color(l.accent.alpha(0.9 * lift))
                        .bg(l.accent.alpha(0.1 * lift)),
                )
            })
            .into_any_element()
    }
    /// What is between two: a line that lights up and can be pulled.
    fn seam(
        &self,
        k: u64,
        s: argonaut_client::grid::Seam,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let upright = s.row.is_none();
        let name = key((s.pile, s.row));
        let pulled = self
            .floor
            .pull
            .is_some_and(|p| (p.pile, p.row) == (s.pile, s.row));
        let k = key((k, "seam", name));
        let lit = motion::go(
            key((k, "lit")),
            (pulled || motion::is_hot(k)) as u8 as f32,
            180.,
            Ease::Out,
        );
        let thick = 1. + 2. * lit;
        let long = s.long * (0.3 + 0.7 * lit);
        let line = div()
            .rounded_full()
            .bg(l.accent.alpha(if pulled { 1. } else { 0.75 * lit }))
            .flex_none();
        let d = div()
            .id(("seam", name))
            .absolute()
            .flex()
            .items_center()
            .justify_center();
        let d = if upright {
            d.left(u(s.x - GRIP / 2.))
                .top(u(s.y))
                .w(u(GRIP))
                .h(u(s.long))
                .cursor_col_resize()
                .child(line.w(u(thick)).h(u(long)))
        } else {
            d.left(u(s.x))
                .top(u(s.y - GAP / 2.))
                .w(u(s.long))
                .h(u(GAP))
                .cursor_row_resize()
                // the line that is there always
                .child(
                    div()
                        .absolute()
                        .left(u(6.))
                        .right(u(6.))
                        .top(u(GAP / 2.))
                        .h(px(1.))
                        .bg(l.line),
                )
                .child(line.w(u(long)).h(u(thick)))
        };
        let (pile, row) = (s.pile, s.row);
        lively(d, k)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        p.floor.pull = None;
                        p.floor.stir();
                        p.host.update(cx, |h, cx| {
                            h.with_desk(cx, |d| d.grid.even(Some((pile, row))))
                        });
                        return cx.notify();
                    }
                    let size = |i: usize| {
                        let of = |p: &&Place| match row {
                            None => p.pile == pile + i,
                            Some(j) => p.pile == pile && p.row == j + i,
                        };
                        let at = p.floor.laid.places.iter().find(of).map(|p| p.at);
                        let at = at.unwrap_or_default();
                        if row.is_none() { at.w } else { at.h }
                    };
                    p.floor.pull = Some(Pull {
                        pile,
                        row,
                        from: e.position,
                        one: size(0),
                        two: size(1),
                    });
                    cx.notify()
                }),
            )
            .into_any_element()
    }
    /// Over everything while something is pulled: it hears the mouse wherever it goes, and the held one hangs on it.
    pub fn hanging_on(
        &mut self,
        k: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pulls = self.floor.pull.map(|p| p.row.is_none());
        if self.floor.held.is_none() && pulls.is_none() {
            return None;
        }
        let me = cx.weak_entity();
        let ears = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let page = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture {
                        page.update(cx, |p, cx| p.moved(e, w, cx)).ok();
                    }
                });
                let page = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        page.update(cx, |p, cx| p.dropped_at(w, cx)).ok();
                    }
                })
            },
        )
        .absolute()
        .size_0();
        let live = self.floor.held.as_ref().filter(|h| h.live);
        let over = div().id("held").absolute().inset_0().child(ears);
        let over = match (pulls, live) {
            (Some(true), _) => over.occlude().cursor_col_resize(),
            (Some(false), _) => over.occlude().cursor_row_resize(),
            (_, Some(_)) => over.occlude().cursor_grabbing(),
            // a press that may still be a click
            _ => over.size_0(),
        };
        let card = live.map(|h| {
            let l = look(cx);
            let (x, y) = self.floor.point(h.at, f32::from(at(1., window)));
            let (x, y) = (x + EDGE + LISTING * self.slide, y + TOP);
            // it does not hang out of the window
            let wide = measure(&h.title, 14., FontWeight::BOLD, window).min(240.) + 62.;
            let x = x.min(crate::frame::room(window).0 - wide + 20.).max(36.);
            let grown = motion::go_from(key((k, "card")), 0.6, 1., 260., Ease::Back(1.6));
            let soft = |what: &str, to: f32| motion::go(key((k, what)), to, 70., Ease::Out);
            let (x, y) = (soft("card-x", x), soft("card-y", y));
            let there = h.over.is_some();
            let sign = match h.over {
                Some((_, Side::Middle)) => "refresh",
                Some(_) => "layout-columns",
                None if matches!(h.load, Load::Seat(Seat::Shell(_))) => "terminal-2",
                None if h.load == Load::Seat(Seat::Stage) => "devices",
                None => "message",
            };
            div()
                .absolute()
                .left(u(x - 28. * grown))
                .top(u(y - 22. * grown))
                .opacity(((grown - 0.6) * 4.).clamp(0., 1.))
                .child(scaled(
                    grown,
                    frost(&l)
                        .flex()
                        .items_center()
                        .gap(u(10.))
                        .h(u(44.))
                        .px(u(16.))
                        .max_w(u(300.))
                        .rounded(u(l.round(16.)))
                        .border_color(if there { l.accent } else { l.border })
                        .child(icon(sign, 18., l.accent).flex_none())
                        .child(said(h.title.clone()).font_weight(FontWeight::BOLD)),
                ))
        });
        Some(over.children(card).into_any_element())
    }
}
