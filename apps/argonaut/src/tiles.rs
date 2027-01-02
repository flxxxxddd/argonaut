//! All chats at once: who works and on what, who is done, and who waits for a yes, which can be said from here.
use std::time::Duration;

use argonaut_client::{
    protocol::{Command, Does, Row, Text, Tile as Told},
    words::{one_line, span},
};
use argonaut_ui::{
    marks::Kind,
    motion::{Ease, key},
    prose::plain,
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, palette::folder, time};

const HIGH: f32 = 190.;
const LEAST: f32 = 290.;
const GAP: f32 = 14.;
/// The rest is found by its name.
const MANY: usize = 29;

pub struct Tiles {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    focus: FocusHandle,
    roll: Roll,
    came: std::time::Instant,
    /// the one the keys are for, by its chat; empty for the new one
    at: Text,
    /// the keys were used, so it is shown which one it is
    keyed: bool,
    cols: usize,
    was: Vec<(Text, bool, bool)>,
    _asks: Task<()>,
    _sub: Subscription,
}
impl Focusable for Tiles {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
/// Who wants something comes first, then who works, then who is done.
fn rank(c: &Row, done: bool) -> u8 {
    match () {
        _ if c.asks => 0,
        _ if c.busy => 1,
        _ if done => 2,
        _ => 3,
    }
}
fn place(i: usize, cols: usize, wide: f32) -> (f32, f32) {
    let (x, y) = ((i % cols) as f32, (i / cols) as f32);
    (x * (wide + GAP), y * (HIGH + GAP))
}

impl Tiles {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let asks = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |t: &mut Self, cx| t.ask(cx)).is_err() {
                    break;
                }
                let wait = Duration::from_millis(700);
                cx.background_executor().timer(wait).await;
            }
        });
        let at = host.read(cx).desk.front().current.clone();
        Self {
            _sub: cx.observe(&host, |t, _, cx| t.follow(cx)),
            host,
            page,
            focus,
            roll: Roll::default(),
            came: motion::now(),
            at,
            keyed: false,
            cols: 1,
            was: vec![],
            _asks: asks,
        }
    }
    fn chats(&self, cx: &App) -> Vec<Row> {
        let desk = &self.host.read(cx).desk;
        let mut all: Vec<_> = desk.chats.clone();
        all.sort_by_key(|c| {
            (
                rank(c, desk.done.contains(&c.id)),
                std::cmp::Reverse(c.updated),
            )
        });
        all.truncate(MANY);
        all
    }
    /// What is asked for is asked at once, the rest as time goes by.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let now: Vec<_> = self
            .chats(cx)
            .into_iter()
            .map(|c| (c.id, c.busy, c.asks))
            .collect();
        if now != self.was {
            self.was = now;
            self.ask(cx)
        }
        cx.notify()
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        let chats: Vec<_> = self.chats(cx).into_iter().map(|c| c.id).collect();
        if self.host.read(cx).desk.thinks && !chats.is_empty() {
            self.host
                .update(cx, |h, cx| h.tell(Command::Tiles { chats }, cx))
        }
    }
    fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }
    fn open(&self, id: &Text, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.clone();
        self.page(window, cx, move |p, w, cx| {
            p.uncover(w, cx);
            match () {
                _ if beside && p.another(cx) => p.more(&id, w, cx),
                _ if id.is_empty() => p.command("new", "", w, cx),
                _ => p.open(&id, cx),
            }
        })
    }
    /// A yes or a no to the chosen one, when it can be said without reading more.
    pub fn answer(&mut self, yes: bool, cx: &mut Context<Self>) -> bool {
        let desk = &self.host.read(cx).desk;
        let tile = desk
            .tiles
            .iter()
            .find(|t| t.chat == self.at && t.does == Does::Asks && (t.brief || !yes));
        let Some((chat, step)) = tile.map(|t| (t.chat.clone(), t.step.clone())) else {
            return false;
        };
        self.says(chat, step, yes, cx);
        true
    }
    fn says(&mut self, chat: Text, step: Text, allow: bool, cx: &mut Context<Self>) {
        let c = Command::Allow {
            chat,
            step,
            allow,
            terminal: false,
            follow: false,
        };
        self.host.update(cx, |h, cx| h.tell(c, cx));
        self.ask(cx)
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        let mut ids: Vec<_> = self.chats(cx).into_iter().map(|c| c.id).collect();
        ids.push("".into());
        let i = ids.iter().position(|id| *id == self.at).unwrap_or(0);
        let to = match &*e.keystroke.key {
            "left" => i.saturating_sub(1),
            "right" => i + 1,
            "up" => i.saturating_sub(self.cols),
            "down" => i + self.cols,
            "home" => 0,
            "end" => ids.len() - 1,
            "enter" => {
                self.open(&self.at.clone(), m.control || m.platform, window, cx);
                return cx.stop_propagation();
            }
            _ => return,
        };
        let to = to.min(ids.len() - 1);
        self.at = ids[to].clone();
        self.keyed = true;
        let one = f32::from(argonaut_ui::at(1., window));
        let seen = f32::from(self.roll.handle.bounds().size.height);
        let y = (to / self.cols) as f32 * (HIGH + GAP) * one;
        let now = -f32::from(self.roll.handle.offset().y);
        if y < now {
            self.roll.to(y)
        } else if y + (HIGH + GAP) * one > now + seen {
            self.roll.to(y + (HIGH + GAP) * one - seen)
        }
        cx.stop_propagation();
        cx.notify()
    }

    // ── how it looks ──
    fn tile(
        &self,
        c: &Row,
        t: Option<&Told>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let desk = &self.host.read(cx).desk;
        let done = desk.done.contains(&c.id);
        let rank = rank(c, done);
        let here = self.keyed && self.at == c.id;
        let ink = [l.amber, l.accent, l.accent, l.muted][rank as usize];
        let base = match rank {
            0 => look::tint(l.card, l.amber.alpha(0.06)),
            2 => look::tint(l.card, l.accent.alpha(0.07)),
            _ => l.card,
        };
        // it breathes while it wants something
        let breath = if rank == 0 && motion::moves() {
            motion::dozes();
            0.45 + 0.55 * motion::breath(2200.)
        } else {
            1.
        };
        let rim = match rank {
            _ if here => l.accent,
            0 => l.amber.alpha(0.8 * breath),
            1 => l.accent.alpha(0.4),
            2 => l.accent.alpha(0.28),
            _ => l.line,
        };
        let does = t.map_or(Does::Nothing, |t| t.does);
        let when = match t.and_then(|t| t.at) {
            Some(at) if rank == 1 => span(time::now().saturating_sub(at) as f64 / 1000.),
            _ => time::ago(c.updated),
        };
        let sign = match rank {
            0 => mark("sign", Kind::Wait)
                .size(17.)
                .ink(ink)
                .into_any_element(),
            1 => mark("sign", Kind::Run)
                .size(17.)
                .ink(ink)
                .into_any_element(),
            2 => mark("sign", Kind::Done)
                .size(17.)
                .ink(ink)
                .into_any_element(),
            _ => icon("message", 16., l.muted).into_any_element(),
        };
        let title = match one_line(&c.title) {
            t if t.is_empty() => "new chat".into(),
            t => t,
        };
        let mut about = vec![];
        if !c.project.is_empty() {
            about.push(folder(&c.project).to_owned())
        }
        if let Some(t) = t.filter(|t| t.steps > 0 && rank < 3) {
            let s = if t.steps == 1 { "" } else { "s" };
            about.push(format!("{} step{s}", t.steps))
        }
        about.push(when);
        let body = t.map(|t| self.body(c, t, does, &l, window, cx));
        let id = c.id.clone();
        tile("tile", Tile::new(base, l.round(18.)), window, cx, |d, _| {
            d.border(u(if here { 2. } else { 1. }))
                .border_color(rim)
                .p(u(14.))
                .flex()
                .flex_col()
                .child(
                    row().flex_none().gap(u(9.)).child(sign).child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(said(title).text_size(u(14.)).font_weight(FontWeight::BOLD))
                            .child(
                                said(about.join(" · "))
                                    .text_size(u(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(l.muted),
                            ),
                    ),
                )
                .child(col().flex_1().min_h_0().w_full().pt(u(10.)).children(body))
        })
        .size_full()
        .on_click(cx.listener(move |t, e: &ClickEvent, w, cx| {
            t.open(&id, e.modifiers().secondary(cx), w, cx)
        }))
        .into_any_element()
    }
    fn body(
        &self,
        c: &Row,
        t: &Told,
        does: Does,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let waits = matches!(does, Does::Asks | Does::Question | Does::Plan);
        let id = c.id.clone();
        let open = |name: &'static str, text: &'static str| {
            let id = id.clone();
            btn(name)
                .high(32.)
                .font(12.)
                .text(text)
                .on_click(cx.listener(move |t, _, w, cx| t.open(&id, false, w, cx)))
        };
        if waits {
            let why = match does {
                Does::Question => "it asks you".to_owned(),
                Does::Plan => "a plan waits for you".into(),
                _ if t.why.is_empty() => "it wants to run".into(),
                _ => one_line(&t.why),
            };
            let code = does == Does::Asks;
            let says = |yes: bool| {
                let (chat, step) = (t.chat.clone(), t.step.clone());
                cx.listener(move |x, _: &ClickEvent, _, cx| {
                    x.says(chat.clone(), step.clone(), yes, cx)
                })
            };
            let ends = match does {
                Does::Asks if t.brief => vec![
                    btn("yes")
                        .high(32.)
                        .font(12.)
                        .icon("check", 15.)
                        .text("run")
                        .selected(true)
                        .on_click(says(true)),
                    btn("no")
                        .high(32.)
                        .font(12.)
                        .icon("x", 14.)
                        .text("no")
                        .on_click(says(false)),
                ],
                // it is too long or too far reaching to be allowed at a glance
                Does::Asks => vec![open("look", "look at it").selected(true)],
                Does::Plan => vec![open("look", "read it").selected(true)],
                _ => vec![open("look", "answer").selected(true)],
            };
            return col()
                .size_full()
                .child(said(why).flex_none().text_size(u(12.)).text_color(l.amber))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .mt(u(6.))
                        .mb(u(8.))
                        .overflow_hidden()
                        .text_size(u(if code { 12. } else { 13. }))
                        .line_height(relative(1.4))
                        .when(code, |d| {
                            d.font_family(l.mono.clone())
                                .font_weight(FontWeight::NORMAL)
                        })
                        .child(t.what.to_string()),
                )
                .child(row().flex_none().gap(u(6.)).children(ends))
                .into_any_element();
        }
        let now = match does {
            Does::Thinks => Some(("bulb", "it thinks".to_owned(), String::new())),
            Does::Writes => Some(("pencil", "it writes".into(), String::new())),
            Does::Runs => Some((
                "terminal-2",
                match &*t.why {
                    "" => "it runs".into(),
                    why => one_line(why),
                },
                one_line(&t.what),
            )),
            _ => None,
        };
        let (text, ink) = match &*t.error {
            "" => (plain(&t.last).join("\n"), l.muted),
            wrong => (wrong.to_owned(), l.danger),
        };
        let writes = does == Does::Writes;
        let _ = window;
        col()
            .size_full()
            .gap(u(8.))
            // the end of what was said, and it goes up when more comes
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(now.is_some(), |d| d.justify_end())
                    .text_size(u(12.5))
                    .line_height(relative(1.45))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if writes { l.fg } else { ink })
                    .child(div().flex_none().w_full().child(text)),
            )
            .children(now.map(|(sign, what, detail)| {
                row()
                    .flex_none()
                    .gap(u(7.))
                    .child(icon(sign, 15., l.accent))
                    .child(
                        line()
                            .flex_none()
                            .max_w(relative(0.6))
                            .text_size(u(12.))
                            .child(shine(what, true, l.accent, cx)),
                    )
                    .child(
                        said(detail)
                            .flex_1()
                            .text_size(u(11.))
                            .font_family(l.mono.clone())
                            .font_weight(FontWeight::NORMAL)
                            .text_color(l.muted),
                    )
            }))
            .into_any_element()
    }
    /// How many of each there are, in a few words.
    fn sum(&self, chats: &[Row], cx: &App) -> String {
        let desk = &self.host.read(cx).desk;
        let n = |r: u8| {
            let is = |c: &&Row| rank(c, desk.done.contains(&c.id)) == r;
            chats.iter().filter(is).count()
        };
        let one = |n: usize, one: &str, many: &str| match n {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {many}")),
        };
        let all: Vec<_> = [
            one(n(0), "waits for you", "wait for you"),
            one(n(1), "works", "work"),
            one(n(2), "is done", "are done"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if all.is_empty() {
            "nobody works right now".into()
        } else {
            all.join(" · ")
        }
    }
}
impl Render for Tiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let chats = self.chats(cx);
        let k = key(("tiles", cx.entity_id()));
        let room = crate::frame::room(window).0 - 2. * 24. - 14.;
        self.cols = (((room + GAP) / (LEAST + GAP)) as usize).clamp(1, 5);
        let wide = (room - GAP * (self.cols - 1) as f32) / self.cols as f32;
        let told = self.host.read(cx).desk.tiles.clone();
        let rows = (chats.len() + 1).div_ceil(self.cols) as f32;
        let sum = self.sum(&chats, cx);
        let ids: Vec<Option<Row>> = chats.into_iter().map(Some).chain([None]).collect();
        let cards = ids.into_iter().enumerate().map(|(i, c)| {
            let id = c.as_ref().map_or(Text::default(), |c| c.id.clone());
            let (x, y) = place(i, self.cols, wide);
            // one that begins to ask goes to the front before one's eyes
            let x = motion::go(key((k, &id, "x")), x, 420., Ease::Quint);
            let y = motion::go(key((k, &id, "y")), y, 420., Ease::Quint);
            let name = SharedString::from(format!("tile-{id}"));
            let card = window.with_id(name.clone(), |window| match &c {
                Some(c) => {
                    let t = told.iter().find(|t| t.chat == c.id);
                    self.tile(c, t, window, cx)
                }
                None => {
                    let here = self.keyed && self.at.is_empty();
                    let how = Tile::new(l.accent.alpha(0.07), l.round(18.));
                    tile("new", how, window, cx, |d, _| {
                        d.border(u(if here { 2. } else { 1. }))
                            .border_color(if here { l.accent } else { l.line })
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(u(8.))
                            .child(icon("plus", 24., l.accent))
                            .child(label("a new chat").text_color(l.accent))
                    })
                    .size_full()
                    .on_click(cx.listener(|t, _, w, cx| t.open(&"".into(), false, w, cx)))
                    .into_any_element()
                }
            });
            div()
                .id(name)
                .absolute()
                .left(u(x))
                .top(u(y))
                .w(u(wide))
                .h(u(HIGH))
                .child(
                    arrive(self.came)
                        .index(i.min(14))
                        .from(26.)
                        .small(0.93)
                        .wrap(div().w(u(wide)).h(u(HIGH)).child(card)),
                )
        });
        let grid = div()
            .w_full()
            .h(u(rows * (HIGH + GAP) + 10.))
            .relative()
            .children(cards.collect::<Vec<_>>());
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Tiles")
            .on_key_down(cx.listener(Self::key))
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .px(u(24.))
                    .pt(u(20. + top))
                    .child(
                        row()
                            .w_full()
                            .flex_none()
                            .mb(u(16.))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(4.))
                                    .child(
                                        label("all chats")
                                            .text_size(u(27.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        swap("sum", sum, l.muted)
                                            .size(13.)
                                            .weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .child(
                                btn("shut")
                                    .square(42.)
                                    .base(l.card)
                                    .icon("x", 20.)
                                    .turns(90.)
                                    .about("back to the chat")
                                    .on_click(cx.listener(|t, _, w, cx| {
                                        t.page(w, cx, |p, w, cx| p.uncover(w, cx))
                                    })),
                            ),
                    )
                    .child(div().flex_1().min_h_0().w_full().child(scroller(
                        "tiles",
                        &self.roll,
                        l.under(l.panel),
                        div().pr(u(14.)).child(grid),
                        window,
                    ))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn who_wants_something_is_the_first() {
        let c = |asks, busy| Row {
            asks,
            busy,
            ..Default::default()
        };
        let all = [
            rank(&c(true, true), false),
            rank(&c(false, true), true),
            rank(&c(false, false), true),
            rank(&c(false, false), false),
        ];
        assert_eq!(all, [0, 1, 2, 3]);
        assert_eq!(place(4, 3, 300.), (314., HIGH + GAP));
    }
}
