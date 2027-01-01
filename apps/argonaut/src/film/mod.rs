//! How the work of a chat has gone, as a film: every file it has changed and every command, one after the other. It
//! plays by itself, it is drawn by hand to any moment, and the project can be put back to each of them.
mod back;
mod list;
mod stage;
mod strip;

use std::{cell::Cell, rc::Rc, sync::Arc, time::Instant};

use argonaut_client::{
    film::{Reel, SPEEDS},
    protocol::{Shot, Text},
    words::one_line,
};
use argonaut_ui::{
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, usage::Spots};

/// A way to another moment takes so long, in milliseconds.
const GLIDE: f32 = 520.;
/// It is only gone when no more scenes than that are on it. Over more of them one jumps.
const FEW: usize = 4;
/// The page is there before the film begins.
const FIRST: f32 = 650.;
/// How wide the files are beside the picture.
const LIST: f32 = 276.;

pub struct Film {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    focus: FocusHandle,
    came: Instant,
    /// what was last known of it
    reel: Arc<Reel>,
    /// the moment one sees, in seconds from the start
    t: f32,
    /// when that was
    since: Instant,
    plays: bool,
    speed: Option<f32>,
    /// on the way to another moment: since when, from where and to where
    goes: Option<(Instant, f32, f32)>,
    /// the answer that it begins with, until one knows where that is
    opens: Option<Text>,
    /// the hand is on the strip, and whether it played before
    held: Option<bool>,
    /// where the pointer is over the strip, as a part of it
    over: Option<f32>,
    /// the project may go back to after so many steps
    back: Option<usize>,
    files: Roll,
    /// the file that was brought into sight in the list
    shown: Text,
    returns: Roll,
    spots: Spots,
    stage: Rc<Cell<Bounds<Pixels>>>,
    _sub: Subscription,
}
impl Focusable for Film {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// What is said of a step: the words of the agent before it, or why it was done.
fn says(s: &Shot, steps: &[Shot]) -> String {
    let words = prose::plain(&s.say).join(" ");
    match &*s.kind {
        "back" => match steps.iter().position(|b| b.id == s.to) {
            Some(i) => format!(
                "you put the project back to how it was after step {}",
                i + 1
            ),
            None => "you put the project back to how it was before all of this".into(),
        },
        "undo" => "you took this back".into(),
        "race" => "you took the best of several answers".into(),
        "helper" => "a helper did this, and it was brought in".into(),
        "other" if words.is_empty() => "this was done beside the steps of the agent".into(),
        _ if words.is_empty() => s.why.to_string(),
        _ => one_line(&words),
    }
}

impl Film {
    /// It begins with the answer that is named, or at the start.
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        answer: Option<Text>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let chat = host.read(cx).desk.front().current.clone();
        host.update(cx, |h, cx| h.with_desk(cx, |d| d.watch_film(&chat)));
        Self {
            _sub: cx.observe(&host, |f, _, cx| f.follow(cx)),
            host,
            page,
            focus,
            came: motion::now(),
            reel: Arc::new(Reel::new(chat)),
            t: 0.,
            since: motion::now(),
            plays: false,
            speed: None,
            goes: None,
            opens: Some(answer.unwrap_or_default()),
            held: None,
            over: None,
            back: None,
            files: Roll::default(),
            shown: "".into(),
            returns: Roll::default(),
            spots: Spots::default(),
            stage: Rc::default(),
        }
    }

    // ── what is known ──
    /// The engine has said something.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let now = self.host.read(cx).desk.film.clone();
        // it is another one, or nobody looks any more: the picture stays while the page goes
        let Some(now) = now.filter(|r| r.chat == self.reel.chat) else {
            return cx.notify();
        };
        let was = std::mem::replace(&mut self.reel, now);
        let r = self.reel.clone();
        if r.came
            && let Some(answer) = self.opens.take()
        {
            let first = r.of(&answer).map(|s| r.span(s).start);
            self.t = first.unwrap_or(0.);
            self.plays = motion::moves()
        }
        let done = |r: &Reel| r.back.as_ref().is_some_and(|b| b.done);
        if done(&r) && !done(&was) && self.back.take().is_some() {
            // the way back is a step as well, and one sees it happen
            self.goes = None;
            self.t = r.span(was.shots.len()).start.max(was.long.min(r.long));
            self.plays = true;
            self.since = motion::now()
        }
        self.t = self.t.min(r.long);
        self.ask(cx);
        cx.notify()
    }
    /// What comes soon has to be here by then.
    fn ask(&self, cx: &mut Context<Self>) {
        let t = self.goes.map_or(self.t, |g| g.2);
        self.host.update(cx, |h, cx| {
            let lacks = h.desk.film.as_ref().is_some_and(|f| f.lacks(t));
            if h.desk.up && lacks {
                h.with_desk(cx, |d| d.film_at(t))
            }
        })
    }
    fn speed(&self) -> f32 {
        self.speed.unwrap_or_else(|| self.reel.pace())
    }
    fn ends(&self) -> bool {
        self.t >= self.reel.long
    }
    /// The picture of this moment is still on its way.
    fn waits(&self) -> bool {
        let now = self.reel.at(self.t).map(|(n, _)| n);
        now.is_some_and(|n| self.reel.turn(n).is_some() && self.reel.seen(n).is_none())
    }
    /// The answer of this chat is not done yet.
    fn busy(&self, cx: &App) -> bool {
        let all = &self.host.read(cx).desk.chats;
        all.iter().any(|c| c.id == self.reel.chat && c.busy)
    }

    // ── moments ──
    /// The moment of this frame.
    fn goes_on(&mut self) {
        let now = motion::now();
        let gone = now.saturating_duration_since(self.since).as_secs_f32();
        self.since = now;
        if let Some((at, from, to)) = self.goes {
            let part = motion::after(at, 0., GLIDE, Ease::InOut);
            self.t = from + (to - from) * part;
            if part >= 1. {
                self.goes = None
            }
            return;
        }
        if !self.plays || self.waits() {
            return;
        }
        if motion::after(self.came, 0., FIRST, Ease::Linear) < 1. {
            return;
        }
        motion::steady();
        // a window that was not drawn for a while has missed nothing
        self.t += gone.min(0.1) * self.speed();
        if self.ends() {
            (self.t, self.plays) = (self.reel.long, false)
        }
    }
    /// At once, for a hand that draws.
    fn set(&mut self, t: f32, cx: &mut Context<Self>) {
        (self.goes, self.back) = (None, None);
        self.t = t.clamp(0., self.reel.long);
        self.ask(cx);
        cx.notify()
    }
    /// What lies between here and there goes by quickly.
    fn to(&mut self, t: f32, cx: &mut Context<Self>) {
        let t = t.clamp(0., self.reel.long);
        let scene = |t: f32| self.reel.at(t).map_or(0, |(n, _)| n);
        (self.plays, self.back) = (false, None);
        self.goes = None;
        if motion::moves() && scene(self.t).abs_diff(scene(t)) < FEW {
            self.goes = Some((motion::now(), self.t, t))
        } else {
            self.t = t
        }
        self.ask(cx);
        cx.notify()
    }
    fn play(&mut self, cx: &mut Context<Self>) {
        (self.goes, self.back) = (None, None);
        self.plays = !self.plays && self.reel.long > 0.;
        if self.plays && self.ends() {
            self.t = 0.
        }
        self.since = motion::now();
        self.ask(cx);
        cx.notify()
    }
    fn step(&mut self, by: i32, cx: &mut Context<Self>) {
        // the next one counts from where one is going to
        let t = self.goes.map_or(self.t, |g| g.2);
        self.to(self.reel.step(t, by), cx)
    }
    /// To where the next question begins, or this one, or the one before.
    fn leap(&mut self, by: i32, cx: &mut Context<Self>) {
        let t = self.goes.map_or(self.t, |g| g.2);
        let mut all = strip::parts(&self.reel).into_iter().map(|p| p.1.start);
        let to = match by > 0 {
            true => all.find(|s| *s > t + 0.02).unwrap_or(self.reel.long),
            false => all.take_while(|s| *s < t - 0.6).last().unwrap_or(0.),
        };
        self.to(to, cx)
    }
    fn faster(&mut self, by: i32, cx: &mut Context<Self>) {
        let now = self.speed();
        let i = SPEEDS.iter().position(|s| *s >= now).unwrap_or(0) as i32;
        self.speed = Some(SPEEDS[(i + by).clamp(0, SPEEDS.len() as i32 - 1) as usize]);
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if m.control || m.platform || m.alt || m.function {
            return;
        }
        match &*e.keystroke.key {
            "space" => self.play(cx),
            "left" if m.shift => self.leap(-1, cx),
            "right" if m.shift => self.leap(1, cx),
            "left" => self.step(-1, cx),
            "right" => self.step(1, cx),
            "up" => self.faster(1, cx),
            "down" => self.faster(-1, cx),
            "home" => self.to(0., cx),
            "end" => self.to(self.reel.long, cx),
            "enter" if self.back.is_some() => self.goes_back(cx),
            "enter" if self.reel.done(self.t) < self.reel.shots.len() && !self.busy(cx) => {
                self.asks_back(self.reel.done(self.t), cx)
            }
            "escape" if self.back.is_some() => {
                self.back = None;
                cx.notify()
            }
            _ => return,
        }
        cx.stop_propagation()
    }
    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.uncover(w, cx)).ok();
        })
    }

    fn head(&self, l: &Look, cx: &mut Context<Self>) -> Div {
        let r = &self.reel;
        let ask = r.ask(self.t).and_then(|i| Some((i, r.asks.get(i)?)));
        let about = match ask {
            Some((_, a)) if r.asks.len() < 2 => one_line(&a.text),
            Some((i, a)) => format!("{} of {}: {}", i + 1, r.asks.len(), one_line(&a.text)),
            None => "every file and every command, one after the other".into(),
        };
        row()
            .w_full()
            .flex_none()
            .mb(u(14.))
            .gap(u(12.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .pl(u(4.))
                    .child(
                        label("how it was made")
                            .text_size(u(27.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(swap("about", about, l.muted).weight(FontWeight::SEMIBOLD)),
            )
            .child(
                btn("shut")
                    .square(42.)
                    .base(l.card)
                    .icon("x", 20.)
                    .turns(90.)
                    .about("back to the chat")
                    .on_click(cx.listener(|f, _, w, cx| f.leave(w, cx))),
            )
    }
}

impl Render for Film {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.goes_on();
        if self.host.read(cx).desk.up && self.reel.lacks(self.t) {
            // not while it is drawn
            let me = cx.weak_entity();
            cx.defer(move |cx| {
                me.update(cx, |f, cx| f.ask(cx)).ok();
            })
        }
        let l = look(cx);
        let room = crate::frame::room(window).0;
        let (wide, slim) = ((room - 40.).min(1680.), room < 900.);
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        let came = self.came;
        let shows = |i: usize, d: Div| {
            let part = motion::after(came, i as f32 * 70., 420., Ease::Quint);
            d.relative().top(u(20. * (1. - part))).opacity(part)
        };
        let list = (!slim).then(|| {
            shows(0, div().flex_none().h_full().w(u(LIST))).child(self.list(&l, window, cx))
        });
        let (stage, strip) = (
            self.stage(slim, &l, window, cx),
            self.strip(wide, slim, &l, cx),
        );
        let card = self.returns(&l, window, cx);
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Film")
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(Self::drawn))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::let_go))
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .items_center()
                    .px(u(20.))
                    .pt(u(20. + top))
                    .pb(u(18.))
                    .child(div().w(u(wide)).flex_none().child(self.head(&l, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w(u(wide))
                            .flex()
                            .gap(u(14.))
                            .children(list)
                            .child(shows(1, div().flex_1().min_w_0().h_full()).child(stage)),
                    )
                    .child(
                        shows(2, div().w(u(wide)).flex_none().mt(u(14.)))
                            .child(strip)
                            .children(card),
                    ),
            )
    }
}

/// The colour of what a step is.
fn ink(s: &Shot, l: &Look) -> Hsla {
    match &*s.kind {
        "command" if s.code.is_some_and(|c| c != 0) => l.danger,
        "command" => l.muted,
        "back" | "undo" => l.amber,
        _ => l.accent,
    }
}
fn sign(s: &Shot) -> &'static str {
    match &*s.kind {
        "command" => "terminal-2",
        "back" | "undo" => "arrow-back-up",
        "helper" => "users",
        "race" => "columns",
        _ => "pencil",
    }
}
/// The last part of a path, and what is before it.
fn parted(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}
fn k(what: &str, cx: &mut Context<Film>) -> u64 {
    key((cx.entity_id(), what))
}
