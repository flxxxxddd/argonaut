//! What the user has said. A pencil turns it into a field, and all that comes after it is written anew.
use argonaut_client::{
    names,
    protocol::{Command, Message, Mode, Text, mention},
    words::span,
};
use argonaut_ui::{area::Area, look::lighter, motion::key, *};
use gpui::{prelude::*, *};

use crate::{
    composer::{files::tray, slash::sign},
    hands::Hands,
};

fn mark_of(name: &str) -> &'static str {
    match name {
        "screenshot" => "photo",
        "clipboard" => "clipboard",
        "window" => "window",
        "system logs" | "logs" => "heartbeat",
        "terminal" | "command" => "terminal-2",
        "updates" => "package",
        "left out" => "info-circle",
        "spoken" => "microphone",
        _ => "paperclip",
    }
}

pub fn ask(
    m: &Message,
    editing: Option<&Entity<Area>>,
    busy: bool,
    to: &Hands,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let l = look(cx);
    let near = key(("ask", &m.id));
    let shown = motion::go(
        key((near, "near")),
        motion::is_hot(near) as u8 as f32,
        130.,
        motion::Ease::Linear,
    );
    warmed(col().id(SharedString::from(format!("ask-{}", m.id))), near)
        .w_full()
        .items_end()
        .gap(u(6.))
        .when(!m.files.is_empty(), |d| {
            let files: Vec<_> = m
                .files
                .iter()
                .map(|f| (f.path.clone(), Some(f.name.clone())))
                .collect();
            d.child(tray("ask-files", &files, None, &l, window, cx).justify_end())
        })
        .when(!m.context.is_empty(), |d| {
            d.child(row().flex_wrap().justify_end().gap(u(6.)).children(
                m.context.iter().enumerate().map(|(i, c)| {
                    let (at, name) = (c.at.clone(), c.name.to_string());
                    let mark = match at.is_empty() {
                        _ if c.point => "pointer",
                        true => mark_of(&name),
                        false => sign(&at),
                    };
                    // the name of a file stays as it is
                    let name = if at.is_empty() && !c.point {
                        label(name)
                    } else {
                        said(name)
                    };
                    row()
                        .id(("with", i))
                        .h(u(28.))
                        .px(u(10.))
                        .gap(u(6.))
                        .rounded(u(l.round(10.)))
                        .bg(l.card)
                        .child(icon(mark, 16., l.muted))
                        .child(name.text_size(u(12.)).text_color(l.muted))
                        .when(!at.is_empty(), |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(l.control))
                                .on_click(move |_, _, cx| cx.open_with_system(at.as_ref().as_ref()))
                        })
                }),
            ))
        })
        .map(|d| match editing {
            Some(area) => d.child(form(area, to, window, cx)),
            None if m.auto => d.child(went_on(m, &l)),
            None if m.text.is_empty() => d,
            None => d.child(bubble(m, shown, busy, to, &l)),
        })
        .when(
            editing.is_none() && !m.auto && m.mode == Some(Mode::Plan),
            |d| {
                d.child(
                    row()
                        .h(u(20.))
                        .pr(u(6.))
                        .gap(u(5.))
                        .child(icon("list-check", 13., l.amber))
                        .child(label("plan mode").text_size(u(12.)).text_color(l.amber)),
                )
            },
        )
        .when(editing.is_none() && !m.beat.is_empty(), |d| {
            d.child(chosen(m, to, &l, cx))
        })
}

/// Several models were asked, and the answer below is the one that was taken.
fn chosen(m: &Message, to: &Hands, l: &Look, cx: &App) -> Div {
    let cfg = &to.host.read(cx).desk.config;
    row()
        .max_w_full()
        .min_h(u(20.))
        .pr(u(6.))
        .gap(u(8.))
        .flex_wrap()
        .justify_end()
        .child(label("chosen over").text_size(u(12.)).text_color(l.muted))
        .children(m.beat.iter().map(|b| {
            let took = b.took.map_or(String::new(), |n| span(n.round()));
            row()
                .gap(u(5.))
                .child(icon(names::brand(cfg.target(&b.model)), 13., l.muted))
                .child(
                    said(names::label(cfg, &b.model))
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
                .when(!took.is_empty(), |d| {
                    d.child(
                        label(took)
                            .text_size(u(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted.alpha(0.7)),
                    )
                })
        }))
}

fn bubble(m: &Message, shown: f32, busy: bool, to: &Hands, l: &Look) -> Div {
    let (id, said) = (m.id.clone(), m.text.clone());
    let group = key(("said", &m.id));
    // beside it, so there is nothing empty under it
    let acts = row()
        .flex_none()
        .self_end()
        .mr(u(6.))
        .mb(u(7.))
        .opacity(shown)
        .when(shown > 0., |d| {
            d.child(
                btn("edit")
                    .icon("pencil", 15.)
                    .square(30.)
                    .bare()
                    .about("change it and ask again")
                    .enabled(!busy)
                    .on_click(to.column(move |c, w, cx| c.edit(id.clone(), w, cx))),
            )
            .child(copy("copy", m.text.to_string()))
            .child(
                btn("keep")
                    .icon("bookmark", 15.)
                    .square(30.)
                    .bare()
                    .about("keep it as a command of yours")
                    .on_click(to.page(move |p, w, cx| p.keep(&said, w, cx))),
            )
            .child(
                label(crate::time::clock(m.at))
                    .pl(u(6.))
                    .pr(u(4.))
                    .text_size(u(12.))
                    .text_color(l.muted),
            )
        });
    row().w_full().justify_end().child(acts).child(
        div()
            .max_w(relative(0.85))
            .min_w_0()
            .px(u(18.))
            .py(u(12.))
            .rounded(u(l.round(20.)))
            .rounded_br(u(l.round(7.)))
            .bg(linear_gradient(
                180.,
                linear_color_stop(lighter(l.accent, 1.05), 0.),
                linear_color_stop(l.accent, 1.),
            ))
            .text_color(l.accent_fg)
            .text_size(u(14.))
            .line_height(relative(1.4))
            .font_weight(FontWeight::MEDIUM)
            .child(
                words::words(m.text.to_string(), group, 0)
                    .highlights(named(m, l))
                    .lit(l.accent_fg),
            ),
    )
}

/// The files that are named in it and went along.
fn named(m: &Message, l: &Look) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let stands = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        background_color: Some(l.accent_fg.alpha(0.17)),
        ..Default::default()
    };
    let went = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or(path);
        m.context.iter().any(|c| c.name.starts_with(path))
            || m.files.iter().any(|f| *f.name == *name)
    };
    let all = mention::mentions(&m.text).into_iter();
    all.filter(|n| went(&n.path))
        .map(|n| (n.at, stands))
        .collect()
}

/// The window has said it, not the user.
fn went_on(m: &Message, l: &Look) -> Div {
    let ink = if m.plan.is_some() { l.amber } else { l.muted };
    let line = || div().w(u(40.)).h(px(1.)).bg(l.line);
    row()
        .w_full()
        .justify_center()
        .gap(u(8.))
        .child(line())
        .child(icon(
            if m.plan.is_some() {
                "check"
            } else {
                "player-play"
            },
            14.,
            ink,
        ))
        .child(
            label(match &m.plan {
                Some(p) => format!("plan approved · revision {}", p.revision),
                None if !m.note.is_empty() => m.note.to_string(),
                None => "went on".into(),
            })
            .text_size(u(12.))
            .text_color(ink),
        )
        .child(line())
}

fn form(area: &Entity<Area>, to: &Hands, window: &mut Window, cx: &mut App) -> AnyElement {
    let l = look(cx);
    let empty = area.read(cx).text().trim().is_empty();
    let at = window.use_keyed_state("form", cx, |_, _| motion::now());
    let at = *at.read(cx);
    arrive(at).from(0.).small(0.96).wrap(
        col()
            .w_full()
            .rounded(u(l.round(20.)))
            .bg(l.field)
            .border_1()
            .border_color(l.accent)
            .child(div().px(u(18.)).pt(u(14.)).child(area.clone()))
            .child(
                row()
                    .p(u(10.))
                    .pl(u(18.))
                    .gap(u(8.))
                    .child(
                        label("what comes after it is written anew")
                            .flex_1()
                            .text_size(u(12.))
                            .text_color(l.muted),
                    )
                    .child(
                        btn("cancel")
                            .text("cancel")
                            .on_click(to.column(|c, w, cx| c.unedit(w, cx))),
                    )
                    .child(
                        btn("send")
                            .text("send")
                            .selected(true)
                            .enabled(!empty)
                            .on_click(to.column(|c, w, cx| c.rewrite(w, cx))),
                    ),
            ),
    )
}

/// A second chat that goes on from here.
pub fn fork(chat: Text, id: Text) -> Command {
    Command::Fork { chat, id }
}
