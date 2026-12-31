//! A look at servers, tools and files. It lists models and asks nothing that costs.
use std::time::Instant;

use argonaut_ui::{
    motion,
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use crate::hands::Hands;

pub struct Health {
    to: Hands,
    born: Instant,
    _sub: Subscription,
}
impl Health {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        to.act(cx, |_, d, _| d.diagnose(false));
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
            born: motion::now(),
        }
    }
}
impl Render for Health {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let (rows, busy) = {
            let h = self.to.host.read(cx).desk.health.as_ref();
            (
                h.map(|h| h.rows.clone()).unwrap_or_default(),
                h.is_some_and(|h| h.busy),
            )
        };
        let bad = rows
            .iter()
            .filter(|r| matches!(&*r.state, "failed" | "warning"))
            .count();
        let fine = rows.iter().filter(|r| &*r.state == "ok").count();
        let title = match bad {
            _ if busy => "looking".into(),
            0 => "all is well".into(),
            1 => "1 thing needs a look".into(),
            n => format!("{n} things need a look"),
        };
        let ask = {
            let to = self.to.clone();
            btn("ask")
                .selected(true)
                .enabled(!busy)
                .text(if busy { "asking" } else { "ask the servers" })
                .about("ask every server for its model list, free")
                .on_click(move |_, _, cx| {
                    to.act(cx, |_, d, _| d.diagnose(true));
                })
        };
        // no names of servers, addresses, answers, keys or paths
        let report: Vec<String> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let name = if r.provider.is_empty() {
                    r.name.to_string()
                } else {
                    format!("provider {}", i + 1)
                };
                let models = r.models.map_or(String::new(), |n| format!(" · {n} models"));
                format!("{name}: {}{models}", r.state)
            })
            .collect();
        let list = rows.iter().enumerate().map(|(i, r)| {
            let (kind, ink) = match &*r.state {
                "ok" => (Kind::Done, l.accent),
                "warning" => (Kind::Wait, l.amber),
                "missing" => (Kind::Off, l.muted),
                "failed" => (Kind::Fail, l.danger),
                _ => (Kind::Open, l.muted),
            };
            let models = r.models.map_or(String::new(), |n| format!(" · {n} models"));
            let line = row()
                .w_full()
                .min_h(u(50.))
                .py(u(10.))
                .pl(u(18.))
                .pr(u(16.))
                .gap(u(14.))
                .child(mark(("health", i), kind).size(20.).ink(ink))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(said(format!("{}{models}", one_line(&r.name))).text_size(u(14.)))
                        .when(!r.text.is_empty(), |d| {
                            d.child(
                                quiet(r.text.to_string(), &l)
                                    .text_size(u(11.))
                                    .line_clamp(4),
                            )
                        }),
                );
            arrive(self.born).index(i).from(14.).step(28.).wrap(line)
        });
        let list = (!rows.is_empty()).then(|| set("one by one").index(1).rows(list));
        let to = self.to.clone();
        col()
            .w_full()
            .child(
                set("in short").row(
                    entry(title)
                        .id("short")
                        .icon("heartbeat")
                        .detail(format!("{fine} of {} are fine", rows.len()))
                        .end(ask),
                ),
            )
            .children(list)
            .child(
                btn("report")
                    .bare()
                    .icon("copy", 14.)
                    .text("copy a report without names")
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(report.join("\n")));
                        to.act(cx, |t, _, now| t.hint("copied", now));
                    }),
            )
    }
}
