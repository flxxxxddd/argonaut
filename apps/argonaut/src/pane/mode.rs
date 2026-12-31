//! How much the agent may do in this chat.
use std::time::Instant;

use argonaut_client::{
    protocol::{Command, Mode},
    words::tilde,
};
use argonaut_ui::{
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::hands::Hands;

const HIGH: f32 = 54.;
const WAYS: [(Mode, &str); 5] = [
    (Mode::Chat, "message"),
    (Mode::Ask, "eye"),
    (Mode::Plan, "list-check"),
    (Mode::Agent, "wand"),
    (Mode::Autonomous, "rocket"),
];
fn about(m: Mode, alone: bool) -> &'static str {
    match m {
        Mode::Chat => "talks, uses no tools",
        Mode::Ask => "reads files and git, changes nothing",
        Mode::Plan => "looks around and proposes a plan first",
        Mode::Agent => "does the work, asks before edits and commands",
        Mode::Autonomous if alone => "works by itself up to its limit",
        Mode::Autonomous => "needs a trusted chat with a time or token limit",
    }
}

pub struct Modes {
    to: Hands,
    focus: FocusHandle,
    born: Instant,
    _sub: Subscription,
}
impl Focusable for Modes {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Modes {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let chat = to.talk(cx).map(|t| t.current.clone()).unwrap_or_default();
        let ask = Command::Limits {
            chat: Some(chat),
            steps: None,
            minutes: None,
            tokens: None,
            reset: false,
        };
        to.tell(ask, cx);
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
            focus: cx.focus_handle(),
            born: motion::now(),
        }
    }
    /// It is trusted and there is an end to what it does.
    fn alone(&self, cx: &App) -> bool {
        self.to.talk(cx).is_some_and(|t| {
            let ends =
                |l: &argonaut_client::protocol::Limits| l.minutes.is_some() || l.tokens.is_some();
            t.trusted && t.limits.as_ref().is_some_and(|l| ends(&l.now))
        })
    }
    fn at(&self, cx: &App) -> usize {
        let mode = self.to.talk(cx).map(|t| t.mode).unwrap_or_default();
        WAYS.iter().position(|w| w.0 == mode).unwrap_or(0)
    }
    fn pick(&self, i: usize, cx: &mut Context<Self>) {
        self.to.act(cx, |t, d, now| t.set_mode(WAYS[i].0, d, now));
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let (at, last) = (self.at(cx), if self.alone(cx) { 4 } else { 3 });
        match e.keystroke.key.as_str() {
            "up" => self.pick(at.saturating_sub(1), cx),
            "down" => self.pick((at + 1).min(last), cx),
            "enter" => done(&self.to, window, cx),
            _ => return,
        }
        cx.stop_propagation()
    }
    fn way(
        &self,
        i: usize,
        alone: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (mode, sign) = WAYS[i];
        let chosen = self.at(cx) == i;
        let can = mode != Mode::Autonomous || alone;
        let plan = mode == Mode::Plan;
        let dye = if plan { l.amber } else { l.accent };
        let k = key(("way", i, cx.entity_id()));
        let back = match () {
            _ if chosen => dye,
            _ if motion::is_hot(k) && can => look::tint(l.control, dye.alpha(0.25)),
            _ => l.control,
        };
        let ink = match () {
            _ if !chosen => l.fg,
            _ if plan => l.amber_ink,
            _ => l.accent_fg,
        };
        let size = motion::go(
            key((k, "sign")),
            if chosen { 1.1 } else { 1. },
            380.,
            Ease::Back(4.),
        );
        let _ = window;
        let row = lively(
            row()
                .id(("way", i))
                .debug_selector(move || format!("mode-{}", mode.word()))
                .role(Role::RadioButton)
                .aria_label(format!("{}, {}", mode.word(), about(mode, alone)))
                .w_full()
                .h(u(HIGH))
                .pl(u(9.))
                .pr(u(12.))
                .gap(u(13.))
                .opacity(if can { 1. } else { 0.5 }),
            k,
        )
        .when(can, |d| d.cursor_pointer())
        .child(
            div()
                .size(u(36.))
                .flex_none()
                .rounded(u(l.round(12.)))
                .bg(motion::dye(k, back, 180.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon_as(sign, 18., ink, size, 0.)),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(label(mode.word()).text_size(u(14.)))
                .child(
                    label(about(mode, alone))
                        .text_size(u(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                ),
        )
        .on_click(cx.listener(move |m, _, window, cx| {
            if can {
                m.pick(i, cx);
                window.focus(&m.focus, cx)
            } else {
                m.more(window, cx)
            }
        }));
        arrive(self.born).index(i).from(14.).step(30.).wrap(row)
    }
    fn more(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.to.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.show("chat", w, cx)).ok();
        })
    }
}
impl Render for Modes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = key(("modes", cx.entity_id()));
        let (at, alone) = (self.at(cx), self.alone(cx));
        let Some(t) = self.to.talk(cx) else {
            return div().into_any_element();
        };
        let dye = if t.mode == Mode::Plan {
            l.amber
        } else {
            l.accent
        };
        let (project, begun) = (t.project.to_string(), !t.current.is_empty());
        // one light for all of them: it runs to the chosen one
        let y = motion::go(key((k, "y")), at as f32 * HIGH, 360., Ease::Back(1.1));
        let light = div()
            .absolute()
            .top(u(y))
            .left_0()
            .w_full()
            .h(u(HIGH))
            .rounded(u(l.round(17.)))
            .bg(motion::dye(key((k, "light")), dye.alpha(0.17), 240.))
            .when(self.focus.is_focused(window), |d| {
                d.border(px(1.5)).border_color(dye.alpha(0.7))
            });
        let rows: Vec<_> = (0..WAYS.len())
            .map(|i| self.way(i, alone, &l, window, cx))
            .collect();
        let choose = {
            let to = self.to.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| to.choose_project(cx)
        };
        let place = match () {
            _ if !project.is_empty() => said(tilde(&project)).text_ellipsis_middle(),
            _ if begun => label("no project, choose a folder").text_color(l.muted),
            _ => label("a project after the first message").text_color(l.muted),
        };
        let place = tile(
            "project",
            Tile::new(l.card, 14.).enabled(begun),
            window,
            cx,
            |d, _| {
                d.flex()
                    .items_center()
                    .px(u(13.))
                    .gap(u(10.))
                    .child(icon("folder", 17., l.accent))
                    .child(place.flex_1().text_size(u(12.)))
            },
        );
        col()
            .w_full()
            .gap(u(8.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .w_full()
                    .relative()
                    .child(light)
                    .child(col().children(rows)),
            )
            .child(div().px(u(10.)).child(rule(&l)))
            .child(
                row()
                    .w_full()
                    .gap(u(6.))
                    .child(
                        reached(place, 14., &l)
                            .flex_1()
                            .min_w_0()
                            .h(u(40.))
                            .when(begun, |d| d.on_click(choose)),
                    )
                    .child(
                        btn("more")
                            .high(40.)
                            .base(l.card)
                            .icon("adjustments", 16.)
                            .text("more")
                            .about("limits, permissions and helpers of this chat")
                            .on_click(cx.listener(|m, _, w, cx| m.more(w, cx))),
                    ),
            )
            .into_any_element()
    }
}
