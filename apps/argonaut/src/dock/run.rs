//! How far a long run is: a ring and the step that is done now. A click shows all of them.
use argonaut_client::{protocol::Todo, words::one_line};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands, parts::tall};

/// Why it has ended early, and whether another limit would help.
fn halted(why: &str) -> (&'static str, bool) {
    match why {
        "paused" => ("paused", false),
        "steps" => ("stopped at the limit of steps", true),
        "time" => ("stopped at the time limit", true),
        "tokens" => ("stopped at the token limit", true),
        "repeat" => ("stopped: it kept repeating the same step", false),
        _ => ("stopped", false),
    }
}

impl Column {
    pub(super) fn run(
        &mut self,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let l = look(cx);
        let host = self.host.read(cx);
        let t = host.desk.talk(self.id)?;
        let busy = t.busy(&host.desk);
        let (halt, pausing) = (t.halt(&host.desk), one_line(&t.pausing));
        let steps: Vec<Todo> = t.todo();
        let done = steps.iter().filter(|s| &*s.state == "done").count();
        let active = steps.iter().find(|s| &*s.state == "active");
        let stopped = !halt.is_empty();
        let (why, bounded) = halted(&halt);
        let wanted =
            host.desk.typed && (stopped || !pausing.is_empty() || busy && !steps.is_empty());
        let k = own(&"run".into(), window);
        let rise = motion::rise(k, wanted, (380., Ease::Back(1.1)), (180., Ease::In));
        if rise <= 0. {
            return None;
        }
        let some = !steps.is_empty();
        let open = self.dock.run_open && some;
        let reveal = motion::turn(key((k, "reveal")), open, 300., Ease::Quint);
        let arrow = 180. * motion::turn(key((k, "arrow")), !open, 300., Ease::Back(1.7));
        let text = match () {
            _ if stopped => why.into(),
            _ if !pausing.is_empty() => format!("pausing after {pausing}"),
            _ => active.map_or("working".into(), |s| one_line(&s.text)),
        };
        let part = done as f32 / steps.len().max(1) as f32;
        let list = (reveal > 0.).then(|| {
            let n = steps.len();
            col().px(u(14.)).pb(u(12.)).children(
                steps
                    .iter()
                    .enumerate()
                    .map(|(i, s)| todo(("run-step", i), &s.text, &s.state, i + 1 == n, &l)),
            )
        });
        let list = list.map(|list| {
            let (high, list) = tall("run-list", list, window, cx);
            div()
                .id("run-steps")
                .w_full()
                .h(u((high.min(220.) * reveal).round()))
                .opacity(reveal)
                .overflow_y_scroll()
                .child(list)
        });
        let head = row()
            .id("run-head")
            .w_full()
            .h(u(48.))
            .pl(u(14.))
            .pr(u(10.))
            .when(some, |d| {
                d.cursor_pointer().on_click(cx.listener(|c, _, _, cx| {
                    c.dock.run_open = !c.dock.run_open;
                    cx.notify()
                }))
            })
            .child(
                div()
                    .size(u(24.))
                    .flex_none()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(some, |d| {
                        d.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(ring("run-ring", part, 24.)),
                        )
                    })
                    .child(if stopped || !some {
                        icon("player-pause", if some { 11. } else { 18. }, l.accent)
                            .into_any_element()
                    } else {
                        label(done.to_string()).text_size(u(10.)).into_any_element()
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(u(12.))
                    .mr(u(10.))
                    .child(swap("run-word", text, l.fg).shines(busy && pausing.is_empty())),
            )
            .child(
                row()
                    .flex_none()
                    .gap(u(4.))
                    .when(some, |d| {
                        d.child(
                            label(format!("{done} of {}", steps.len()))
                                .pr(u(4.))
                                .text_size(u(12.))
                                .text_color(l.muted),
                        )
                    })
                    .when(stopped && bounded, |d| {
                        d.child(
                            btn("run-limits")
                                .text("limits")
                                .on_click(to.page(|p, w, cx| p.show("chat", w, cx))),
                        )
                    })
                    .when(stopped, |d| {
                        d.child(
                            btn("run-on")
                                .selected(true)
                                .icon("player-play", 13.)
                                .text("go on")
                                .on_click(to.column(|c, _, cx| c.go_on(cx))),
                        )
                    })
                    .when(busy && pausing.is_empty(), |d| {
                        d.child(
                            btn("run-pause")
                                .wide(32.)
                                .bare()
                                .icon("player-pause", 14.)
                                .about("pause at the next safe point")
                                .on_click(to.does(|t, d, _| t.pause(d))),
                        )
                    })
                    .when(some, |d| {
                        d.child(icon_as("chevron-down", 15., l.muted, 1., arrow))
                    }),
            );
        let body = col()
            .w_full()
            .rounded(u(l.round(18.)))
            .bg(l.waiting(l.accent))
            .border_1()
            .border_color(if stopped { l.accent.alpha(0.6) } else { l.line })
            .overflow_hidden()
            .child(head)
            .children(list);
        let (high, body) = tall("run-all", body, window, cx);
        Some(
            div()
                .w_full()
                .relative()
                .opacity((rise * 1.5).min(1.))
                .when(rise < 1., |d| d.h(u((high * rise).round())))
                .child(
                    div()
                        .w_full()
                        .when(rise < 1., |d| {
                            d.absolute().left_0().top(u(24. * (1. - rise)))
                        })
                        .child(body),
                )
                .into_any_element(),
        )
    }
}
