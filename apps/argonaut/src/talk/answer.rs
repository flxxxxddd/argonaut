//! The end of an answer: what goes on right now, what went wrong, and what can be done with it.
use argonaut_client::{
    names,
    protocol::{Kind as Of, Message, State},
    words::{price, span},
};
use argonaut_ui::{marks::Kind, motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{hands::Hands, talk::rows::Row};

pub struct End {
    /// an answer is on its way in this chat
    pub busy: bool,
    /// it can go on from where it has stopped
    pub goes: bool,
    /// the bill is open
    pub details: bool,
}

/// What it does right now, and whether it waits for the user.
fn phase(m: &Message) -> (String, bool) {
    let end = m.parts.last();
    let state = end.map(|p| &p.state);
    let stands = matches!(state, Some(State::Ask | State::Question));
    let word = match (end, state) {
        _ if !m.wait.is_empty() => m.wait.to_string(),
        _ if !m.busy.is_empty() => m.busy.to_string(),
        (_, Some(State::Ask)) => "waiting for approval".into(),
        (Some(p), Some(State::Question)) if &*p.name == "propose_plan" => {
            "waiting for your decision".into()
        }
        (_, Some(State::Question)) => "waiting for your answer".into(),
        (Some(p), Some(State::Running)) if p.root => "running as root".into(),
        (_, Some(State::Running)) => "working".into(),
        (Some(p), _) if p.kind == Of::Text => "writing".into(),
        _ => "thinking".into(),
    };
    (word, stands)
}
/// `1,234,567`
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}

pub fn answer(
    r: &Row,
    e: End,
    to: &Hands,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let m = &r.message;
    let cfg = to.host.read(cx).desk.config.clone();
    let k = own(
        &SharedString::from(format!("answer-{}", m.id)).into(),
        window,
    );
    let near = motion::is_hot(k);
    let whole = m.said();
    let busy = !m.busy.is_empty() || r.last && e.busy && m.took.is_none();
    let last_state = m.parts.last().map(|p| (&p.state, p.kind));
    // a card that asks or runs, and a thought, say it themselves
    let itself = matches!(
        last_state,
        Some((State::Ask | State::Question | State::Running, _)) | Some((_, Of::Thinking))
    );
    let tells = busy && (!m.wait.is_empty() || !m.busy.is_empty() || !itself);
    warmed(col().id(SharedString::from(format!("answer-{}", m.id))), k)
        .w_full()
        .gap(u(10.))
        .when(!m.unsent.is_empty(), |d| {
            d.child(
                label("queue cancelled · ↑ to recall the text")
                    .text_size(u(12.))
                    .text_color(l.muted),
            )
        })
        .when(tells, |d| {
            let (word, stands) = phase(m);
            let seconds = crate::time::now().saturating_sub(m.at) as f64 / 1000.;
            let ink = if m.wait.is_empty() { l.muted } else { l.accent };
            let line = swap("phase", word, ink).shines(!stands);
            let wide = line.width(window) + 4.;
            d.child(
                row()
                    .h(u(30.))
                    .pl(u(12.))
                    .gap(u(12.))
                    .child(mark("now", if stands { Kind::Wait } else { Kind::Run }).ink(l.accent))
                    .child(div().w(u(wide)).min_w_0().child(line))
                    .child(
                        label(span(seconds))
                            .flex_none()
                            .text_size(u(12.))
                            .text_color(l.muted.alpha(0.7)),
                    ),
            )
        })
        .when(!m.error.is_empty(), |d| d.child(wrong(r, &e, to, cx)))
        .when(!busy, |d| {
            d.children(super::eyes::before_after(m, r.last, to, &l, window, cx))
                .children(files(m, to, &l, window, cx))
                .when(m.error.is_empty() || !whole.is_empty(), |d| {
                    d.child(acts(r, &e, whole, near, to, window, cx))
                })
        })
        .children(bill(r, e.details, k, &cfg, &l))
}

fn wrong(r: &Row, e: &End, to: &Hands, cx: &App) -> impl IntoElement + use<> {
    let l = look(cx);
    let m = &r.message;
    let typed = to.host.read(cx).desk.typed;
    let id = m.id.clone();
    row()
        .w_full()
        .items_start()
        .relative()
        .rounded(u(l.round(20.)))
        .bg(l.danger.alpha(0.1))
        .p(u(15.))
        .pl(u(17.))
        .gap(u(12.))
        .child(
            div()
                .absolute()
                .left_0()
                .top(u(14.))
                .bottom(u(14.))
                .w(u(3.))
                .rounded(u(2.))
                .bg(l.danger),
        )
        .child(icon("alert-triangle", 19., l.danger))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(u(12.))
                .child(
                    div()
                        .w_full()
                        .text_size(u(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(words::words(m.error.to_string(), key(("wrong", &m.id)), 0)),
                )
                .when(r.last, |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(u(8.))
                            .child(
                                btn("again")
                                    .icon("refresh", 15.)
                                    .text("try again")
                                    .selected(true)
                                    .enabled(!e.busy)
                                    .on_click(to.column(move |c, _, cx| c.retry(&id, cx))),
                            )
                            .when(typed && !m.parts.is_empty(), |d| {
                                d.child(
                                    btn("on")
                                        .icon("player-play", 13.)
                                        .text("go on")
                                        .enabled(!e.busy)
                                        .on_click(to.column(|c, _, cx| c.go_on(cx))),
                                )
                            })
                            .child(
                                btn("settings")
                                    .icon("settings", 15.)
                                    .text("open settings")
                                    .on_click(to.page(|p, w, cx| p.settings("models", w, cx))),
                            ),
                    )
                }),
        )
}

/// What was changed on the disk is more than a word at the end.
fn files(
    m: &Message,
    to: &Hands,
    l: &Look,
    window: &mut Window,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let over = m.parts.iter().filter(|p| p.state == State::Done);
    let (mut names, mut added, mut removed) = (vec![], 0, 0);
    let mut more = 0;
    for p in over {
        if let Some(c) = p.change.as_ref().filter(|_| p.code.is_none_or(|c| c == 0)) {
            names.push(if c.shown.is_empty() {
                &c.path
            } else {
                &c.shown
            });
            (added, removed) = (added + c.added, removed + c.removed)
        }
        // a command that fails can have written something before
        for c in p.changed.iter() {
            for f in &c.files {
                names.push(&f.path);
                (added, removed) = (added + f.added, removed + f.removed)
            }
            more += c.count.saturating_sub(c.files.len() as u64) as usize
        }
    }
    names.sort();
    names.dedup();
    let first = names.first()?;
    let n = names.len() + more;
    let name = if n == 1 {
        said(first.rsplit('/').next().unwrap_or_default().to_owned())
    } else {
        label(format!("{n} files changed"))
    };
    let films = to.host.read(cx).desk.films && !m.id.is_empty();
    let film = films.then(|| {
        let id = m.id.clone();
        btn("film")
            .square(44.)
            .round(l.round(15.))
            .base(l.card)
            .icon("movie", 18.)
            .about("how it was made, step by step")
            .on_click(to.page(move |p, w, cx| p.film(Some(id.clone()), w, cx)))
    });
    let open = to.page(|p, w, cx| p.show("diff", w, cx));
    Some(
        row()
            .gap(u(8.))
            .child(
                tile(
                    "files",
                    Tile::new(l.card, l.round(15.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .px(u(14.))
                            .gap(u(9.))
                            .child(icon("pencil", 17., l.accent))
                            .child(name)
                            .child(super::step::count(format!("+{added}"), l.accent))
                            .child(super::step::count(format!("−{removed}"), l.danger))
                            .child(icon("chevron-right", 14., l.muted))
                    },
                )
                .h(u(44.))
                .max_w_full()
                .on_click(open),
            )
            .children(film),
    )
}

fn acts(
    r: &Row,
    e: &End,
    whole: String,
    near: bool,
    to: &Hands,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let m = &r.message;
    let host = to.host.read(cx);
    let (typed, cfg) = (host.desk.typed, host.desk.config.clone());
    let reads = host.mouth.read(cx).reads(&m.id);
    // one of several answers is taken first
    let races = to.talk(cx).is_some_and(|t| t.race.is_some());
    let k = own(&"acts".into(), window);
    let shown = motion::turn(key((k, "shown")), r.last || near, 150., Ease::Linear);
    let (id, from, aloud) = (m.id.clone(), m.id.clone(), m.id.clone());
    let small = |id: &'static str, sign: &'static str, size: f32, about: &'static str| {
        btn(id)
            .high(30.)
            .least(30.)
            .icon(sign, size)
            .font(12.)
            .pad(20.)
            .bare()
            .about(about)
    };
    let buttons = row()
        .flex_none()
        .ml(u(-6.))
        .opacity(shown)
        .when(!whole.is_empty(), |d| {
            d.child(copy("copy", whole)).child(
                match reads {
                    true => small("read", "player-stop", 13., "read no more").selected(true),
                    false => small("read", "volume", 16., "read it aloud"),
                }
                .on_click(to.column(move |c, w, cx| c.read_aloud(Some(aloud.clone()), w, cx))),
            )
        })
        .child(
            small("retry", "refresh", 15., "write it anew")
                .enabled(!e.busy)
                .on_click(to.column(move |c, _, cx| c.retry(&id, cx))),
        )
        .when(typed && m.took.is_some() && !races, |d| {
            d.child(
                small("fork", "route", 15., "a second chat from here")
                    .enabled(!e.busy)
                    .on_click(to.does(move |t, d, _| {
                        d.tell(super::ask::fork(t.current.clone(), from.clone()))
                    })),
            )
        })
        .when(r.last && e.goes && m.halt.is_empty(), |d| {
            d.child(
                small("on", "player-play", 13., "go on from where it stopped")
                    .text("go on")
                    .on_click(to.column(|c, _, cx| c.go_on(cx))),
            )
        });
    // who it was, how long it took, and a word on it
    let target = cfg.target(&m.model);
    let who = if m.name.is_empty() {
        names::model(&cfg, target)
    } else {
        names::pretty(&m.name)
    };
    let effort = &m.effort.0;
    let line = [
        who,
        effort.sent.to_string(),
        m.took.map_or(String::new(), |t| span(t.round())),
        m.note.to_string(),
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let brand = names::brand(if m.name.is_empty() { target } else { &m.name });
    let has = m.receipt.is_some();
    let key_ = r.key();
    let flip = to.column(move |c, _, cx| c.flip(&key_, "bill", cx));
    // it stands right after the buttons while they are there
    let shift = motion::turn(key((k, "shift")), shown > 0., 260., Ease::Quint);
    let dim = motion::go(
        key((k, "dim")),
        if near || r.last { 1. } else { 0.55 },
        150.,
        Ease::Linear,
    );
    let gone = crate::parts::wide("acts", window, cx);
    row()
        .w_full()
        .h(u(30.))
        .child(crate::parts::measured("acts", buttons, window, cx))
        .child(
            div()
                .min_w_0()
                .ml(u(2. - (gone - 4.) * (1. - shift)))
                .opacity(dim)
                .child(
                    tile(
                        "bill",
                        Tile::new(transparent_black(), l.round(11.)),
                        window,
                        cx,
                        |d, _| {
                            d.flex()
                                .items_center()
                                .px(u(8.))
                                .gap(u(7.))
                                .child(icon(brand, 16., l.muted))
                                .child(
                                    said(line)
                                        .text_size(u(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(l.muted),
                                )
                        },
                    )
                    .h(u(30.))
                    .max_w_full()
                    .when(has, |d| d.on_click(flip)),
                ),
        )
}

/// The bill of this answer.
fn bill(
    r: &Row,
    open: bool,
    k: u64,
    cfg: &argonaut_client::protocol::Config,
    l: &Look,
) -> Option<impl IntoElement + use<>> {
    let m = &r.message;
    let b = m.receipt.as_ref()?;
    let part = motion::turn(key((k, "bill")), open, 280., Ease::Quint);
    if part <= 0. {
        return None;
    }
    let told = |n: Option<u64>| n.map_or("not told".into(), |n| format!("{} tokens", thousands(n)));
    let t = b.reported.clone().unwrap_or_default();
    let route = b.route.as_ref().map_or(String::new(), |r| {
        let server = cfg.server(&r.provider).map_or(&r.provider, |s| &s.name);
        format!("{server}/{}", r.model)
    });
    let e = &m.effort.0;
    let sent = if e.sent.is_empty() {
        "server default".into()
    } else {
        e.sent.to_string()
    };
    let cost = price(b.cost.as_ref());
    let mut rows = vec![
        ("model", route),
        ("read", told(t.input)),
        ("written", told(t.output)),
        ("reasoning", told(t.reasoning)),
        ("effort", sent),
        (
            "cost",
            if cost.is_empty() {
                "unknown".into()
            } else {
                cost
            },
        ),
    ];
    if let Some(n) = t.cached.filter(|n| *n > 0) {
        rows.insert(2, ("of that from the cache", told(Some(n))))
    }
    if !e.reason.is_empty() {
        rows.push(("why this effort", e.reason.to_string()))
    }
    if b.incomplete > 0 {
        rows.push(("note", "some counters are missing".into()))
    }
    Some(unfold(
        "bill-sheet",
        part,
        div()
            .w_full()
            .flex()
            .flex_wrap()
            .gap(u(22.))
            .px(u(18.))
            .py(u(14.))
            .rounded(u(l.round(18.)))
            .bg(l.card)
            .children(rows.into_iter().map(|(head, text)| {
                col()
                    .max_w_full()
                    .child(label(head).text_size(u(11.)).text_color(l.accent))
                    .child(said(text))
            })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    fn message(json: &str) -> Message {
        serde_json::from_str(json).unwrap()
    }
    #[test]
    fn numbers_are_read_easily() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
    #[test]
    fn it_says_what_it_does() {
        let m = message(r#"{"id":"a","parts":[{"type":"text","text":"so"}]}"#);
        assert_eq!(phase(&m), ("writing".into(), false));
        let m = message(
            r#"{"id":"a","parts":[{"type":"tool","name":"propose_plan","state":"question"}]}"#,
        );
        assert_eq!(phase(&m), ("waiting for your decision".into(), true));
        let m = message(r#"{"id":"a","wait":"the server is busy, again in 5 s","parts":[]}"#);
        assert_eq!(phase(&m).0, "the server is busy, again in 5 s");
        assert_eq!(phase(&message(r#"{"id":"a"}"#)).0, "thinking");
    }
}
