//! The small window over everything: a question from wherever one is, and the answer under it. It has a chat of its own,
//! which goes over into the large window when one wants more of it.
use std::time::{Duration, Instant};

use argonaut_client::{
    Said, TalkId, names,
    protocol::{Idea, Text},
    words::one_line,
};
use argonaut_ui::{motion::Ease, motion::key, words, *};
use gpui::{prelude::*, *};

use crate::{
    column::{Column, Stand},
    composer::{
        files::{self, Remove},
        send,
        slash::{LINE, lit},
        way,
    },
    hands::Hands,
    host::Host,
    menus,
    models::{Asks, Models, Picked},
    page::pressed,
    parts::{caps, tall},
    run,
    spots::Spots,
    start,
    voice::Ear,
};

/// How wide it is, and how much is free around it for its shadow where the window ends with it.
pub const WIDE: f32 = 680.;
pub const AROUND: f32 = 56.;
/// The field with what stands beside it, and the line under everything.
const HEAD: f32 = 64.;
const FOOT: f32 = 50.;
/// So many lines of a talk are drawn. Who wants to see what was before opens it as a chat.
const LAST: usize = 60;
const IDEAS: usize = 4;
/// It opens as a chat with this, whatever else the key does in the large window.
const OVER: &str = "main-o";

/// What stands under the field.
#[derive(Clone, Copy, PartialEq, Hash)]
enum Under {
    Nothing,
    /// what could be asked
    Ideas,
    /// own commands, and files
    Offers,
    Models,
    Trouble,
    Talk,
}

pub struct Small {
    host: Entity<Host>,
    column: Entity<Column>,
    id: TalkId,
    models: Option<Entity<Models>>,
    /// it is on its way out when it is not
    open: bool,
    /// the window is as large as the screen
    over: bool,
    /// a picture of the screen is taken, and it is not to be seen there
    aside: bool,
    /// it had the keyboard once
    had: bool,
    roll: Roll,
    /// the wheel was turned
    wheel: bool,
    /// the idea that the keyboard is at
    at: Option<usize>,
    focus: FocusHandle,
    pulse: Pulse,
    scope: u64,
    _subs: Vec<Subscription>,
}

impl Small {
    /// `over`: the window lies over all of the screen.
    pub fn new(
        host: Entity<Host>,
        id: TalkId,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let ear = cx.new(|_| Ear::default());
        let column = cx.new(|cx| {
            let page = WeakEntity::new_invalid();
            let mut c = Column::new(id, host.clone(), page, ear, Spots::default(), window, cx);
            c.small = true;
            c.stand = Stand {
                wide: WIDE,
                front: true,
                alone: true,
                ..Default::default()
            };
            c.focus_in(window, cx);
            c
        });
        let subs = vec![
            cx.observe(&host, |_, _, cx| cx.notify()),
            cx.observe(&column, |_, _, cx| cx.notify()),
            cx.subscribe_in(&host, window, |s, _, e, window, cx| s.said(e, window, cx)),
            look::follow(window, cx),
            cx.observe_window_activation(window, |s, window, cx| {
                // who goes on somewhere else does not need it any more
                match window.is_window_active() {
                    true => s.had = true,
                    false if s.had && !s.aside => s.leave(window, cx),
                    false => {}
                }
            }),
        ];
        Self {
            host,
            column,
            id,
            models: None,
            open: true,
            over,
            aside: false,
            had: false,
            roll: Roll::default(),
            wheel: false,
            at: None,
            focus: cx.focus_handle(),
            pulse: Pulse::default(),
            scope: cx.entity_id().as_u64(),
            _subs: subs,
        }
    }
    fn said(&mut self, e: &Said, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            Said::StepAside(id) if *id == self.id => self.aside = true,
            Said::StepBack(id) if *id == self.id => self.aside = false,
            Said::PasteText(id) if *id == self.id => self.column.update(cx, |c, cx| {
                c.foot.area.update(cx, |a, cx| a.paste(cx));
            }),
            Said::Answered(id, _) if *id == self.id => self.home(window, cx),
            _ => return,
        }
        cx.notify()
    }
    /// It goes. What was asked goes on, and a notice comes when it is done.
    pub fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.open, false) {
            return;
        }
        let ear = self.column.read(cx).ear.clone();
        ear.update(cx, |e, cx| {
            if e.on() {
                e.cancel(cx)
            }
        });
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.small_goes()));
        run::left(cx);
        // a window that is not seen is not drawn either, and it has to go all the same
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            cx.update(|window, _| window.remove_window()).ok();
        })
        .detach();
        cx.notify()
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    fn home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.column.update(cx, |c, cx| c.focus_in(window, cx))
    }
    fn act(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut argonaut_client::Talk, &mut argonaut_client::Shared, Instant),
    ) {
        self.host.update(cx, |h, cx| h.with_talk(self.id, cx, f));
    }

    // ── keys ──
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.host.read(cx).keys.clone();
        let chord = pressed(&e.keystroke, keys.mac());
        let id = match &*chord {
            OVER => Some("over"),
            c => keys.find(c),
        };
        if id.is_some_and(|id| !e.is_held && self.does(id, window, cx)) {
            return cx.stop_propagation();
        }
        if self.models.is_some() {
            return;
        }
        let writes = self.column.read(cx).foot.area.read(cx).focused(window);
        if writes && !e.keystroke.modifiers.modified() && self.walk(&e.keystroke.key, window, cx) {
            return cx.stop_propagation();
        }
        if self.column.update(cx, |c, cx| c.steer(e, window, cx)) {
            return;
        }
        match &*e.keystroke.key {
            "escape" if self.column.read(cx).voice_on(cx).is_some() => {
                let ear = self.column.read(cx).ear.clone();
                ear.update(cx, |e, cx| e.cancel(cx))
            }
            // first out of what asks something, and then out of everything
            "escape" if !writes => self.home(window, cx),
            "escape" => self.leave(window, cx),
            "tab" if !writes => match e.keystroke.modifiers.shift {
                true => window.focus_prev(cx),
                false => window.focus_next(cx),
            },
            k @ ("pageup" | "pagedown") => {
                let by = f32::from(self.roll.handle.bounds().size.height) * 0.8;
                let now = -f32::from(self.roll.handle.offset().y);
                self.column.update(cx, |c, _| c.hold());
                self.roll
                    .to(if k == "pageup" { now - by } else { now + by });
                cx.notify()
            }
            _ => return,
        }
        cx.stop_propagation()
    }
    /// What a shortcut means here. False when it means nothing.
    fn does(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let desk = &self.host.read(cx).desk;
        let Some(t) = desk.talk(self.id) else {
            return false;
        };
        match id {
            "over" => run::over(cx, |_, _, _| {}),
            "small" | "close" => self.leave(window, cx),
            "new" | "beside" | "below" => self.fresh(window, cx),
            "model" => self.flip(window, cx),
            "speak" => self.column.update(cx, |c, cx| c.speak(window, cx)),
            "read" => self
                .column
                .update(cx, |c, cx| c.read_aloud(None, window, cx)),
            "talk" => run::over(cx, |p, w, cx| p.command("talk", "", w, cx)),
            "allow" | "deny" => {
                let free = id == "allow" || t.draft.is_empty();
                let Some(step) = t.waiting().filter(|_| free).map(|p| p.id.clone()) else {
                    return false;
                };
                let yes = id == "allow";
                self.act(cx, |t, d, _| t.allow(&step, yes, false, d))
            }
            "stop" if t.busy(desk) => self.act(cx, |t, d, _| t.stop(d)),
            "retry" if !t.busy(desk) => {
                if let Some(id) = t.answered().map(|m| m.id.clone()) {
                    self.column.update(cx, |c, cx| c.retry(&id, cx))
                }
            }
            "settings" => run::over(cx, |p, w, cx| p.settings("models", w, cx)),
            _ => return false,
        }
        true
    }
    /// From idea to idea. False when none are there.
    fn walk(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.under(window, cx) != Under::Ideas {
            self.at = None;
            return false;
        }
        let ideas = self.ideas(cx);
        let n = ideas.len();
        self.at = match (k, self.at) {
            ("down", None) => Some(0),
            ("down", Some(i)) => Some((i + 1) % n),
            ("up", Some(0)) => None,
            ("up", Some(i)) => Some(i - 1),
            ("enter", Some(i)) if i < n => {
                self.take(&ideas[i], cx);
                None
            }
            _ => return false,
        };
        cx.notify();
        true
    }
    fn take(&mut self, idea: &Idea, cx: &mut Context<Self>) {
        self.at = None;
        self.column.update(cx, |c, cx| {
            c.stick();
            c.act(cx, |t, d, now| t.take_up(idea, d, now));
        })
    }
    fn fresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.models = None;
        self.at = None;
        self.act(cx, |t, d, now| {
            t.fresh(d, now);
            t.write("", now)
        });
        self.roll.to_top();
        self.home(window, cx);
        cx.notify()
    }
    /// The models come, or go again.
    fn flip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.models.take().is_some() {
            return self.home(window, cx);
        }
        let desk = &self.host.read(cx).desk;
        let asks = Asks {
            value: desk
                .talk(self.id)
                .map_or(Text::default(), |t| t.model.clone()),
            aliases: true,
            ..Asks::default()
        };
        let host = self.host.clone();
        let models = cx.new(|cx| Models::new(host, asks, window, cx));
        cx.subscribe_in(&models, window, |s, _, e, window, cx| {
            if let Picked::Model(model) = e {
                s.act(cx, |t, d, now| t.pick(model, d, now))
            }
            if s.models.take().is_some() {
                s.home(window, cx)
            }
            cx.notify()
        })
        .detach();
        let focus = models.focus_handle(cx);
        self.models = Some(models);
        // it is not on the screen yet
        window.defer(cx, move |w, cx| w.focus(&focus, cx));
        cx.notify()
    }

    // ── what is shown ──
    /// A chat is no question: who wants to go on with one does it in the large window.
    fn ideas(&self, cx: &App) -> Vec<Idea> {
        let host = self.host.read(cx);
        let mut all = start::ideas(&host.desk, host.met);
        all.retain(|i| i.chat.is_empty());
        all.truncate(IDEAS);
        all
    }
    fn under(&self, window: &Window, cx: &App) -> Under {
        let host = self.host.read(cx);
        let Some(t) = host.desk.talk(self.id) else {
            return Under::Nothing;
        };
        let c = self.column.read(cx);
        match () {
            _ if self.models.is_some() => Under::Models,
            _ if !c.offers(window, cx).is_empty() => Under::Offers,
            _ if !t.messages.is_empty() => Under::Talk,
            _ if host.met && !t.trouble(&host.desk).is_empty() => Under::Trouble,
            _ if t.draft.is_empty() && !t.sent() && !self.ideas(cx).is_empty() => Under::Ideas,
            _ => Under::Nothing,
        }
    }
    /// What could be asked, one under the other.
    fn offer(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let k = own(&"ideas".into(), window);
        let on = self.at.is_some();
        let seen = motion::turn(key((k, "on")), on, 140., Ease::Linear);
        let top = self.at.unwrap_or(0) as f32 * LINE;
        let glide = motion::go(key((k, "at")), top, if on { 170. } else { 0. }, Ease::Out);
        let rows = self.ideas(cx).into_iter().enumerate().map(|(i, idea)| {
            let now = self.at == Some(i);
            let sign = match assets::has(&idea.icon) {
                true => idea.icon.to_string(),
                false => "sparkles".into(),
            };
            let (title, detail) = (idea.title.to_string(), idea.detail.to_string());
            row()
                .id(("idea", i))
                .h(u(LINE))
                .w_full()
                .px(u(14.))
                .gap(u(12.))
                .cursor_pointer()
                .on_mouse_move(cx.listener(move |s, _, _, cx| {
                    if s.at != Some(i) {
                        s.at = Some(i);
                        cx.notify()
                    }
                }))
                .on_click(cx.listener(move |s, _, _, cx| s.take(&idea, cx)))
                .child(icon(&sign, 18., if now { l.accent } else { l.muted }))
                .child(
                    said(title)
                        .flex_none()
                        .max_w(relative(0.6))
                        .text_size(u(14.)),
                )
                .child(
                    said(detail)
                        .flex_1()
                        .text_right()
                        .text_size(u(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id("ideas")
            .w_full()
            .relative()
            .on_hover(cx.listener(|s, hot: &bool, _, cx| {
                if !hot {
                    s.at = None;
                    cx.notify()
                }
            }))
            .child(lit(glide, LINE, l).opacity(seen))
            .child(col().w_full().children(rows))
            .into_any_element()
    }
    /// The server has to be set up first, and that is done in the large window.
    fn trouble(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let desk = &self.host.read(cx).desk;
        let why = desk
            .talk(self.id)
            .map_or(String::new(), |t| t.trouble(desk));
        tile(
            "trouble",
            Tile::new(l.accent.alpha(0.16), l.round(16.)),
            window,
            cx,
            |d, _| {
                d.flex()
                    .items_center()
                    .px(u(13.))
                    .gap(u(12.))
                    .child(icon("server", 18., l.accent))
                    .child(said(format!("{why}, open settings")).flex_1())
                    .child(icon("chevron-right", 15., l.muted))
            },
        )
        .w_full()
        .h(u(LINE))
        .on_click(|_, _, cx| run::over(cx, |p, w, cx| p.settings("models", w, cx)))
        .into_any_element()
    }
    /// The talk in a place of `room`, with its end in sight for as long as nobody has scrolled away from it.
    fn talk(
        &mut self,
        k: u64,
        whole: f32,
        room: f32,
        body: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let one = f32::from(at(1., window));
        let end = ((whole - room) * one).max(0.);
        let now = -f32::from(self.roll.handle.offset().y);
        let list = self.column.read(cx).list.clone();
        if std::mem::take(&mut self.wheel) {
            match now >= end - 2. {
                true => list.set_follow_mode(FollowMode::Tail),
                false => list.pause_following_tail(),
            }
        }
        // a sentence that is read aloud is somewhere else
        let spot = self.column.update(cx, |c, _| c.spot.take());
        if let Some(at) = spot {
            let seen = self.roll.handle.bounds();
            let (top, low) = (seen.top() + px(8. * one), seen.bottom() - px(20. * one));
            if (at.top() < top || at.bottom() > low) && seen.size.height > px(0.) {
                list.pause_following_tail();
                let by = f32::from(at.top() - top) - 12. * one;
                self.roll.to((now + by).clamp(0., end))
            }
        }
        // it goes on from where the wheel has left it
        let to = if list.is_following_tail() { end } else { now };
        let ms = if list.is_following_tail() { 240. } else { 0. };
        let to = motion::go(key((k, "end")), to, ms, Ease::Out);
        if list.is_following_tail() {
            self.roll.handle.set_offset(point(px(0.), px(-to)))
        }
        div()
            .size_full()
            .on_scroll(cx.listener(|s, _, _, cx| {
                s.wheel = true;
                s.column.update(cx, |c, cx| c.wheeled(cx));
                cx.notify()
            }))
            .child(scroller(
                "small-talk",
                &self.roll,
                l.under(l.float),
                body,
                window,
            ))
            .into_any_element()
    }
    /// Which model, what goes along, and the way into the large window.
    fn foot(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let k = own(&"small-foot".into(), window);
        let host = self.host.read(cx);
        let desk = &host.desk;
        let Some(t) = desk.talk(self.id) else {
            return div();
        };
        let cfg = &desk.config;
        let (mac, some) = (host.keys.mac(), !t.messages.is_empty());
        let note = one_line(&t.note);
        let (model, extra) = (t.model.clone(), t.extra.clone());
        let name = names::label(cfg, &model);
        let brand = names::brand(cfg.target(&model));
        let up = self.models.is_some();
        let arrow = 180. * motion::turn(key((k, "arrow")), up, 280., Ease::Back(1.7));
        let which = btn("model")
            .high(34.)
            .icon(brand, 16.)
            .text(match model.starts_with("alias:") {
                true => name.to_lowercase(),
                false => name.clone(),
            })
            .verbatim()
            .icon_after("chevron-down", 13., l.muted, arrow)
            .most(230.)
            .base(if up { l.control } else { transparent_black() })
            .about(format!("model: {name}"))
            .on_click(cx.listener(|s, _, w, cx| s.flip(w, cx)));
        let with = |name: &'static str, sign: &'static str, word: &'static str, about| {
            let on = extra.iter().any(|e| &**e == name);
            btn(name)
                .high(34.)
                .icon(sign, 16.)
                .text(word)
                .bare()
                .selected(on)
                .about(about)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.act(cx, |t, _, now| t.flip(name, now));
                    s.home(w, cx)
                }))
        };
        let clip = with(
            "clipboard",
            "clipboard",
            "clipboard",
            "the clipboard goes along",
        );
        let shot = with(
            "screenshot",
            "photo",
            "screen",
            "a picture of the screen goes along",
        );
        // there is more to say once something was asked
        let rise = motion::turn(key((k, "some")), some, 300., Ease::Out);
        let fresh = btn("fresh")
            .square(34.)
            .bare()
            .icon("plus", 17.)
            .about("a new question")
            .on_click(cx.listener(|s, _, w, cx| s.fresh(w, cx)));
        let over = tile("over", Tile::new(l.control, 12.), window, cx, |d, _| {
            d.flex()
                .items_center()
                .pl(u(12.))
                .pr(u(6.))
                .gap(u(9.))
                .child(label("open as a chat"))
                .child(caps(OVER, mac, l))
        })
        .h(u(34.))
        .flex_none()
        .on_click(|_, _, cx| run::over(cx, |_, _, _| {}));
        row()
            .w_full()
            .h(u(FOOT))
            .flex_none()
            .px(u(8.))
            .gap(u(2.))
            .child(which)
            .child(clip)
            .child(shot)
            .child(
                said(note)
                    .flex_1()
                    .px(u(10.))
                    .text_right()
                    .text_size(u(12.))
                    .text_color(l.accent),
            )
            .when(rise > 0., |d| {
                d.child(
                    row()
                        .flex_none()
                        .gap(u(6.))
                        .opacity(rise)
                        .relative()
                        .left(u(14. * (1. - rise)))
                        .child(fresh)
                        .child(over),
                )
            })
    }
    /// All of it, as high as it may get.
    fn sheet(
        &mut self,
        wide: f32,
        most: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = own(&"small".into(), window);
        let to = self.column.update(cx, |c, cx| c.hands(cx));
        let (head, busy) = self.column.update(cx, |c, cx| {
            let busy = c.talk(cx).is_some_and(|t| t.busy(&c.host.read(cx).desk));
            (c.small_head(&to, l, window, cx), busy)
        });
        let (head_high, head) = tall("small-head", head, window, cx);
        let head_high = head_high.max(HEAD);
        let dock = self.column.update(cx, |c, cx| {
            let room = (most - head_high - FOOT - 60.).max(160.);
            c.docked(room, wide - 24., &to, window, cx)
        });
        let (dock_high, dock) = match dock {
            Some(d) => tall("small-dock", d, window, cx),
            None => (0., div()),
        };

        // ── what stands under the field ──
        let under = self.under(window, cx);
        let room = (most - head_high - FOOT - dock_high - 24.).max(80.);
        let pad = match under {
            Under::Nothing => 0.,
            Under::Talk => 10.,
            _ => 8.,
        };
        let inside = (under != Under::Nothing).then(|| match under {
            Under::Models => {
                let m = self.models.clone().expect("it is open");
                let high = m.update(cx, |m, _| {
                    m.room = (room - 2. * pad).min(420.);
                    m.high().min(m.room)
                });
                (high, m.into_any_element())
            }
            Under::Offers => self.column.update(cx, |c, cx| {
                c.offered = c.offers(window, cx);
                let high = (c.offered.len() as f32 * LINE).min(LINE * 6.).min(room);
                let list = c.offer_list(k, high, &to, window, cx);
                (high, list.into_any_element())
            }),
            Under::Talk => {
                let rows = self.column.update(cx, |c, cx| c.small_rows(window, cx));
                let (whole, rows) = tall("small-rows", rows, window, cx);
                let high = whole.min(room - 2. * pad);
                (high, self.talk(k, whole, high, rows, window, cx))
            }
            Under::Trouble => (LINE, self.trouble(l, window, cx)),
            _ => {
                let high = self.ideas(cx).len() as f32 * LINE;
                (high, self.offer(l, window, cx))
            }
        });
        let want = inside.as_ref().map_or(0., |i| i.0 + 2. * pad);
        let high = motion::go(key((k, "under")), want, 320., Ease::Quint);
        // one goes at once, the other comes in
        let shown = motion::since(key((k, "kind")), under)
            .map_or(1., |t| motion::part(t, 30., 240., Ease::Out));
        let under = (high > 0.5).then(|| {
            div()
                .w_full()
                .h(u(high))
                .flex_none()
                .relative()
                .overflow_hidden()
                .child(rule(l).absolute().top_0().left_0().right_0())
                .children(inside.map(|(natural, i)| {
                    div()
                        .absolute()
                        .top(u(pad + 10. * (1. - shown)))
                        .left(u(8.))
                        .right(u(8.))
                        .h(u(natural))
                        .opacity(shown)
                        .child(i)
                }))
        });
        let foot = self.foot(l, window, cx);
        let round = l.round(26.);
        col()
            .w_full()
            .relative()
            .child(
                frost(l)
                    .absolute()
                    .inset_0()
                    .rounded(u(round))
                    .bg(l.under(l.float)),
            )
            // light from above, and only there: a talk thins out into one colour
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(px(1.))
                    .right(px(1.))
                    .h(u(HEAD - 1.))
                    .rounded_t(u(round - 1.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(l.accent.alpha(0.11), 0.),
                        linear_color_stop(l.accent.alpha(0.), 1.),
                    )),
            )
            .child(edge("small-edge", round).busy(busy))
            .child(head)
            .children(under)
            .when(dock_high > 0. || busy, |d| d.child(dock.px(u(12.))))
            .child(rule(l))
            .child(foot)
            .into_any_element()
    }
}

impl Column {
    /// The last lines of the talk, as high as they are.
    fn small_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let n = self.rows.len();
        let rows: Vec<_> = (n.saturating_sub(LAST)..n)
            .map(|i| self.row(i, window, cx))
            .collect();
        // the last one has its own air under it
        col().w_full().px(u(4.)).mb(u(-10.)).children(rows)
    }
    /// The field, large, with the microphone and the arrow beside it.
    fn small_head(
        &mut self,
        to: &Hands,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let k = own(&"small-line".into(), window);
        let text = self.foot.area.read(cx).text().to_owned();
        let shell = self.by_hand(&text, cx).is_some();
        let desk = &self.host.read(cx).desk;
        let Some(t) = desk.talk(self.id) else {
            return div().into_any_element();
        };
        let (busy, sets_off) = (t.busy(desk), t.sets_off());
        let full = !text.trim().is_empty() || !t.extra.is_empty() || !t.files.is_empty();
        let files: Vec<(Text, Option<Text>)> = t.files.iter().map(|f| (f.clone(), None)).collect();
        let queued: Vec<String> = t
            .messages
            .last()
            .filter(|_| busy)
            .map(|m| m.queued.iter().map(|m| one_line(&m.text)).collect())
            .unwrap_or_default();
        let (_, mut dye, mut face) = way(t.mode, l);
        if shell {
            (dye, face) = (l.fg, l.bg.alpha(1.))
        }
        let ear = self.voice_on(cx);
        let hint = match () {
            _ if busy => "write the next one, it waits for its turn",
            _ if !t.messages.is_empty() => "reply",
            _ => "ask anything",
        };
        self.foot.area.update(cx, |a, _| {
            a.sized(18.);
            a.types(shell);
            a.hint(hint);
            a.most(150.)
        });
        let voice = motion::turn(key((k, "voice")), ear.is_some(), 260., Ease::Out);
        let sign = match busy {
            true => mark("small-runs", Kind::Run)
                .size(20.)
                .ink(l.accent)
                .into_any_element(),
            false => {
                let sign = if shell { "terminal-2" } else { "sparkles" };
                // it comes in with the window
                let size = motion::go_from(key((k, "sign", sign)), 0.4, 1., 420., Ease::Back(2.4));
                icon_as(sign, 21., dye, size, 0.).into_any_element()
            }
        };
        let go = send::send(
            full && !sets_off,
            busy && !sets_off,
            dye,
            face,
            self.foot.flown,
            to,
            window,
            cx,
        );
        let mic = self.mic(true, to, window, cx);
        let remove: Remove = {
            let to = to.clone();
            std::rc::Rc::new(move |p: &Text, _: &mut Window, cx: &mut App| {
                let p = p.clone();
                to.act(cx, |t, d, now| t.remove(&p, d, now));
            })
        };
        col()
            .w_full()
            .child(
                div()
                    .w_full()
                    .relative()
                    .pl(u(20.))
                    .pr(u(13.))
                    .py(u(13.))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_end()
                            .gap(u(4.))
                            .when(voice > 0., |d| d.opacity(1. - voice))
                            .child(
                                div()
                                    .self_start()
                                    .flex_none()
                                    .size(u(24.))
                                    .mt(u(7.))
                                    .mr(u(10.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(sign),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .py(u(2.))
                                    .child(self.foot.area.clone()),
                            )
                            .children(mic)
                            .child(go),
                    )
                    .when(voice > 0., |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(u(13.))
                                .right(u(13.))
                                .bottom(u(13.))
                                .h(u(38.))
                                .child(self.voice(voice, l, window, cx)),
                        )
                    }),
            )
            .when(!files.is_empty(), |d| {
                let tray = files::tray("small-files", &files, Some(remove), l, window, cx);
                d.child(div().w_full().px(u(16.)).pb(u(12.)).child(tray))
            })
            .when(!queued.is_empty(), |d| {
                d.child(
                    row()
                        .px(u(22.))
                        .pb(u(10.))
                        .gap(u(8.))
                        .child(icon("clock", 14., l.accent))
                        .child(
                            said(format!("next · {}", queued.join(" · ")))
                                .text_size(u(12.))
                                .text_color(l.accent),
                        ),
                )
            })
            .into_any_element()
    }
}

impl Render for Small {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        window.set_rem_size(px(16. * l.zoom));
        motion::begin(self.scope, l.speed);
        if window.focused(cx).is_none() && self.open {
            self.home(window, cx)
        }
        let one = f32::from(at(1., window));
        let size = window.viewport_size();
        let (wide, high) = (f32::from(size.width) / one, f32::from(size.height) / one);
        let k = key(("small", cx.entity_id()));
        let root = div()
            .id("small")
            .size_full()
            .track_focus(&self.focus)
            .key_context("Small")
            .text_color(l.fg)
            .font_family(l.ui.clone())
            .font_features(letters())
            .text_size(u(14.));
        // the desktop has not said yet how large it is
        if wide < 200. || high < 200. {
            return root.child(self.pulse.end());
        }
        let rise = motion::rise(
            key((k, "rise")),
            self.open,
            (280., Ease::Back(1.2)),
            (130., Ease::In),
        );
        if !self.open && rise <= 0. {
            window.defer(cx, |w, _| w.remove_window());
            return root;
        }
        let w = WIDE.min(wide - 24.);
        let (top, most) = match self.over {
            true => {
                let top = (high * 0.19).min(230.);
                (top, (high - top - 40.).min(high * 0.66))
            }
            false => (AROUND * 0.7, high - AROUND * 1.7),
        };
        let sheet = self.sheet(w, most, &l, window, cx);
        let scale = 0.95 + 0.05 * rise;
        root.on_action(cx.listener(|s, _: &menus::Quit, w, cx| s.leave(w, cx)))
            .capture_key_down(cx.listener(Self::key))
            .on_key_down(|e, _, cx| {
                if words::copies(e, cx) {
                    cx.stop_propagation()
                }
            })
            // beside it there is nothing of ours
            .on_mouse_down(MouseButton::Left, cx.listener(|s, _, w, cx| s.leave(w, cx)))
            .child(
                div()
                    .id("small-sheet")
                    .absolute()
                    .left(u((wide - w * scale) / 2.))
                    .top(u(top - 14. * (1. - rise)))
                    .w(u(w * scale))
                    .opacity(if self.aside {
                        0.
                    } else {
                        (rise * 1.5).clamp(0., 1.)
                    })
                    .occlude()
                    .child(scaled(scale, sheet)),
            )
            .child(self.pulse.end())
    }
}
