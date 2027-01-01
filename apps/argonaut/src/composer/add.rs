//! What can go along with a question. A plus that opens under the pointer; what was chosen stays in sight.
use argonaut_client::{given, protocol::Text, words::tilde};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::hands::Hands;

const ALL: [(&str, &str, &str); 3] = [
    ("screenshot", "photo", "a picture of the screen"),
    ("clipboard", "clipboard", "the clipboard"),
    ("logs", "heartbeat", "system logs"),
];

fn near(k: u64) -> u64 {
    key((k, "add"))
}
pub fn is_open(kept: bool, roomy: bool, k: u64) -> bool {
    kept || motion::is_hot(near(k)) && roomy
}

pub fn add(
    open: bool,
    kept: bool,
    extra: &[Text],
    to: &Hands,
    k: u64,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<> {
    let turn = motion::go(
        key((k, "plus")),
        if kept {
            45.
        } else if open {
            90.
        } else {
            0.
        },
        380.,
        Ease::Back(2.),
    );
    let one = |i: usize, name: &'static str, sign, about: &'static str, on: bool| {
        // each a little after the one before it
        let shown = open || on;
        let k = key((k, name));
        let part = motion::since(key((k, "at")), shown);
        let rise = match (shown, part) {
            (_, None) => shown as u8 as f32,
            (true, Some(t)) => motion::part(t, 26. * i as f32, 340., Ease::Back(1.6)),
            (false, Some(t)) => 1. - motion::part(t, 0., 160., Ease::Out),
        };
        let says = to.column.clone();
        let b = btn(name)
            .square(38.)
            .icon(sign, 18.)
            .bare()
            .selected(on)
            .about(about);
        let b = match name {
            "files" => b.on_click(to.column(|c, w, cx| {
                c.foot.kept = false;
                c.choose(w, cx)
            })),
            _ => b.on_click(to.does(move |t, _, now| t.flip(name, now))),
        };
        (rise > 0.).then(|| {
            div()
                .w(u(40. * rise.clamp(0., 1.)))
                .h(u(38.))
                .flex_none()
                .opacity(rise.clamp(0., 1.))
                .id((name, 1usize))
                .on_hover(move |hot, _, cx| {
                    let hot = *hot;
                    says.update(cx, |c, cx| {
                        // the word for what is under the pointer, the composer shows it
                        if hot {
                            c.foot.says = about.into()
                        } else if &*c.foot.says == about {
                            c.foot.says = "".into()
                        }
                        cx.notify()
                    })
                    .ok();
                })
                .child(scaled(0.4 + 0.6 * rise, b))
        })
    };
    // the terminals whose screens go along
    let desk = &to.host.read(cx).desk;
    let shells: Vec<_> = desk
        .shells
        .iter()
        .filter(|s| extra.contains(&given(&s.id)))
        .map(|s| {
            let (name, n) = (given(&s.id), s.n);
            let at = tilde(&s.at);
            let last = at.rsplit('/').find(|p| !p.is_empty());
            btn(("shell", n))
                .high(38.)
                .icon("terminal-2", 16.)
                .text(last.unwrap_or("/").to_owned())
                .selected(true)
                .about("what is in this terminal goes along, take it back")
                .on_click(to.does(move |t, _, now| t.flip(&name, now)))
        })
        .collect();
    let _ = (window, cx);
    warmed(row().id("add"), near(k))
        .gap(u(2.))
        .child(
            btn("plus")
                .square(38.)
                .icon("plus", 20.)
                .turned(turn)
                .bare()
                .about("add to the question")
                .on_click(to.column(|c, _, cx| {
                    c.foot.kept = !c.foot.kept;
                    cx.notify()
                })),
        )
        .children(one(0, "files", "paperclip", "files", false))
        .children(
            ALL.iter()
                .enumerate()
                .filter_map(|(i, (name, sign, about))| {
                    one(
                        i + 1,
                        name,
                        sign,
                        about,
                        extra.iter().any(|e| &**e == *name),
                    )
                }),
        )
        .children(shells)
}
