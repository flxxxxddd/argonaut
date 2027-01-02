//! What a screen says: its console, what it asks from servers, and what the server of the project prints. It lies under
//! the picture as one line, and a click opens it.
use std::collections::HashSet;

use argonaut_client::{
    protocol::{SceneAct, SceneRow, Text},
    stage::{Shown, bad},
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use super::Stage;

const LINE: f32 = 36.;
const OPEN: f32 = 232.;
/// So many lines of it are drawn, the newest ones.
const LAST: usize = 140;
/// And so many go to the agent.
const TOLD: usize = 24;

#[derive(Default)]
pub struct Log {
    /// what of it is open: `console`, `network` or `server`
    pub open: Option<&'static str>,
    roll: Roll,
    /// lines that are read in full
    long: HashSet<u64>,
}
/// Under which name a line stands.
fn part(r: &SceneRow) -> &'static str {
    match &*r.kind {
        "net" => "network",
        "server" => "server",
        _ => "console",
    }
}
/// The last part of where it comes from.
fn short(from: &str) -> &str {
    let from = from.trim_end_matches('/');
    let (rest, last) = from.rsplit_once('/').unwrap_or(("", from));
    // a page that is the first of its site has no name, only the line in it
    match last.starts_with(':') {
        true => &from[rest.len()..],
        false => last,
    }
}
fn size(bytes: u64) -> String {
    match bytes {
        b if b < 1000 => format!("{b} b"),
        b if b < 1_000_000 => format!("{:.1} kb", b as f64 / 1e3),
        b => format!("{:.1} mb", b as f64 / 1e6),
    }
}
/// How a line is told to the agent.
fn told(r: &SceneRow) -> String {
    let mut out = match r.status {
        Some(s) => format!("{s} "),
        None => String::new(),
    };
    out += r.text.trim();
    if !r.from.is_empty() && !r.text.contains(&*r.from) {
        out += &format!("  ({})", r.from)
    }
    out
}
pub fn question(name: &str, id: &str, rows: &[&SceneRow]) -> String {
    let all: Vec<String> = rows.iter().map(|r| told(r)).collect();
    let text = all.join("\n");
    let text: String = text.chars().take(6000).collect();
    format!(
        "Screen {id} ({name}) says this:\n\n```\n{text}\n```\n\nFind out why, fix it, and look at the screen again."
    )
}

impl Log {
    pub fn flip(&mut self, name: &'static str) {
        self.open = (self.open != Some(name)).then_some(name)
    }
    /// How high it is, with the space over it.
    pub fn high(&self, _: &Shown, k: u64) -> f32 {
        let open = motion::turn(key((k, "log")), self.open.is_some(), 300., Ease::Quint);
        LINE + OPEN * open
    }
}
impl Stage {
    fn repair(&mut self, s: &Shown, rows: &[&SceneRow], cx: &mut Context<Self>) {
        let name = match s.scene.place.is_empty() {
            true => super::title(&s.scene),
            false => s.scene.place.to_string(),
        };
        let text = question(&name, &s.scene.id, rows);
        self.asks(text, vec![], cx)
    }
    /// The bad lines of it go to the agent.
    pub(super) fn repair_all(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.front(cx) else { return };
        let rows: Vec<&SceneRow> = s.rows.iter().filter(|r| bad(r)).collect();
        let from = rows.len().saturating_sub(TOLD);
        if !rows.is_empty() {
            self.repair(&s, &rows[from..], cx)
        }
    }
    pub(super) fn console(
        &mut self,
        s: &Shown,
        wide: f32,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let high = self.log.high(s, k);
        let open = self.log.open;
        let parts = [
            ("console", "terminal-2", "log-console"),
            ("network", "route", "log-network"),
            ("server", "server", "log-server"),
        ];
        let count = |name: &str| {
            let of = s.rows.iter().filter(|r| part(r) == name);
            of.fold((0, 0), |n, r| (n.0 + 1, n.1 + bad(r) as usize))
        };
        let all: Vec<_> = parts
            .into_iter()
            .map(|(name, sign, id)| (name, sign, id, count(name)))
            .filter(|(name, .., n)| n.0 > 0 || *name == "console")
            .collect();
        let errors: usize = all.iter().map(|a| a.3.1).sum();
        let slim = wide < 460.;
        let head = row()
            .w_full()
            .h(u(LINE))
            .flex_none()
            .gap(u(4.))
            .children(all.into_iter().map(|(name, sign, id, (n, bad))| {
                let on = open == Some(name);
                let text = match n {
                    _ if slim => String::new(),
                    0 => name.into(),
                    n => format!("{name} {n}"),
                };
                btn(id)
                    .high(32.)
                    .font(12.)
                    .pad(20.)
                    .icon(sign, 14.)
                    .text(text)
                    .base(if on { l.card } else { transparent_black() })
                    .face(if bad > 0 {
                        l.danger
                    } else if on {
                        l.fg
                    } else {
                        l.muted
                    })
                    .about(format!("{name}: {n} lines, {bad} of them are errors"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.log.flip(name);
                        s.log.roll.to_top();
                        if let Some(f) = s.front(cx) {
                            s.turned(&f.scene.id, cx)
                        }
                        cx.notify()
                    }))
            }))
            .child(div().flex_1())
            .when(errors > 0, |d| {
                d.child(
                    btn("fix-all")
                        .high(32.)
                        .font(12.)
                        .icon("wand", 14.)
                        .text(match errors {
                            1 => "fix it".into(),
                            n => format!("fix {n}"),
                        })
                        .base(l.accent.alpha(0.16))
                        .about("the agent gets these errors, and looks for the reason")
                        .on_click(cx.listener(|s, _, _, cx| s.repair_all(cx))),
                )
            })
            .when(open.is_some() && !s.rows.is_empty(), |d| {
                let id = s.scene.id.clone();
                d.child(
                    btn("log-clear")
                        .square(32.)
                        .bare()
                        .icon("trash", 14.)
                        .about("empty it")
                        .on_click(self.acts(move || SceneAct::Clear { id: id.clone() }, cx)),
                )
            })
            .when(open.is_some(), |d| {
                d.child(
                    btn("log-shut")
                        .square(32.)
                        .bare()
                        .icon("chevron-down", 14.)
                        .about("close it")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.log.open = None;
                            cx.notify()
                        })),
                )
            });
        // what it shows stays while it goes
        let kept = window.use_keyed_state("log-kept", cx, |_, _| "console");
        if let Some(o) = open {
            kept.update(cx, |k, _| *k = o)
        }
        let shown = *kept.read(cx);
        let rows = (high > LINE + 1.).then(|| {
            let rows: Vec<_> = s
                .rows
                .iter()
                .rev()
                .filter(|r| part(r) == shown)
                .take(LAST)
                .cloned()
                .collect();
            let none = rows.is_empty();
            let lines: Vec<_> = rows
                .into_iter()
                .map(|r| self.line(s, r, wide, l, window, cx))
                .collect();
            let body = col().w_full().p(u(6.)).children(lines).when(none, |d| {
                d.child(sets::empty("check", "it has said nothing", l))
            });
            div()
                .w_full()
                .flex_1()
                .min_h_0()
                .rounded(u(l.round(14.)))
                .bg(l.card)
                .overflow_hidden()
                .child(scroller(
                    "log-roll",
                    &self.log.roll,
                    l.under(l.card),
                    body,
                    window,
                ))
        });
        col()
            .w_full()
            .h(u(high))
            .flex_none()
            .overflow_hidden()
            .child(head)
            .children(rows)
    }
    fn line(
        &mut self,
        s: &Shown,
        r: SceneRow,
        wide: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (n, wrong) = (r.n, bad(&r));
        let long = self.log.long.contains(&n);
        let ink = match &*r.kind {
            _ if wrong => l.danger,
            "warn" => l.amber,
            "net" | "server" => l.fg,
            _ => l.fg,
        };
        let sign = match &*r.kind {
            _ if wrong => "alert-triangle",
            "warn" => "info-circle",
            "net" => "route",
            "server" => "server",
            _ => "chevron-right",
        };
        let mut end: Vec<String> = vec![];
        if let Some(t) = r.times.filter(|t| *t > 1) {
            end.push(format!("×{t}"))
        }
        if let Some(st) = r.status.filter(|s| *s > 0) {
            end.push(st.to_string())
        }
        if let Some(ms) = r.ms {
            end.push(format!("{ms} ms"))
        }
        if let Some(b) = r.bytes.filter(|b| *b > 0) {
            end.push(size(b))
        }
        if &*r.kind != "net" && !r.from.is_empty() && wide > 420. {
            end.push(short(&r.from).chars().take(40).collect())
        }
        let text: String = match long {
            true => r.text.chars().take(4000).collect(),
            false => one_line(&r.text.chars().take(400).collect::<String>()),
        };
        let shown = s.clone();
        let whole: Text = told(&r).into();
        tile(
            ("log-line", n),
            Tile::new(transparent_black(), 9.),
            window,
            cx,
            |d, hot| {
                d.flex()
                    .items_start()
                    .gap(u(9.))
                    .px(u(8.))
                    .py(u(4.))
                    .child(div().flex_none().pt(u(2.)).child(icon(
                        sign,
                        13.,
                        if wrong { ink } else { l.muted },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(l.mono.clone())
                            .text_size(u(12.))
                            .line_height(u(18.))
                            .text_color(ink)
                            .when(!long, |d| d.truncate())
                            .child(text),
                    )
                    .when(!end.is_empty() && !(hot && wrong), |d| {
                        d.child(
                            label(end.join(" · "))
                                .flex_none()
                                .text_size(u(11.))
                                .line_height(u(18.))
                                .text_color(l.muted),
                        )
                    })
                    .when(hot && wrong, |d| {
                        d.child(
                            btn(("fix-line", n as usize))
                                .high(22.)
                                .font(11.)
                                .pad(14.)
                                .icon("wand", 12.)
                                .text("fix it")
                                .selected(true)
                                .about("the agent looks for the reason of this one")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    cx.stop_propagation();
                                    s.repair(&shown, &[&r], cx)
                                })),
                        )
                    })
            },
        )
        .aria_label(SharedString::from(whole.to_string()))
        .w_full()
        .on_click(cx.listener(move |s, _, _, cx| {
            if !s.log.long.remove(&n) {
                s.log.long.insert(n);
            }
            cx.notify()
        }))
        .into_any_element()
    }
    /// Somebody has seen the errors of this one.
    fn turned(&self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.stage.turn(&id)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn errors_are_told_with_where_they_come_from() {
        let r = SceneRow {
            kind: "net".into(),
            text: "GET /api/cart".into(),
            from: "http://localhost:5173/api/cart".into(),
            status: Some(500),
            ..Default::default()
        };
        assert_eq!(
            told(&r),
            "500 GET /api/cart  (http://localhost:5173/api/cart)"
        );
        let q = question("http://localhost:5173/", "s1", &[&r]);
        assert!(q.starts_with("Screen s1 (http://localhost:5173/) says this:"));
        assert_eq!(short("http://a/b/main.js:3:1"), "main.js:3:1");
        assert_eq!(short("http://a:80/:26:199"), "/:26:199");
        assert_eq!(
            (size(900), size(12_300)),
            ("900 b".into(), "12.3 kb".into())
        );
    }
}
