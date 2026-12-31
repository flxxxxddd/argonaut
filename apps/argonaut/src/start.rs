//! A new chat: light, a greeting, and what one would ask most often.
use argonaut_client::{protocol::Text, words::one_line};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands};

struct Quick {
    title: &'static str,
    detail: &'static str,
    icon: &'static str,
    with: &'static [&'static str],
    text: &'static str,
}
const QUICK: [Quick; 6] = [
    Quick {
        title: "what slows it down",
        detail: "processes, memory, heat",
        icon: "cpu",
        with: &[],
        text: "Look at what loads this computer right now (cpu, memory, temperature) and say briefly what stands out.",
    },
    Quick {
        title: "find problems",
        detail: "failed services and errors",
        icon: "heartbeat",
        with: &[],
        text: "Check failed services and recent errors in the system log. Say briefly what matters and what can be ignored. Do not change anything.",
    },
    Quick {
        title: "review updates",
        detail: "what can break",
        icon: "package",
        with: &["updates"],
        text: "Which of these pending updates could break something or need a reboot? Short list.",
    },
    Quick {
        title: "translate clipboard",
        detail: "russian or english",
        icon: "language",
        with: &["clipboard"],
        text: "Translate the clipboard text: into Russian if it is not Russian, otherwise into English. Reply with the translation only.",
    },
    Quick {
        title: "explain clipboard",
        detail: "text, code or an error",
        icon: "clipboard",
        with: &["clipboard"],
        text: "Explain briefly what the clipboard text is or means.",
    },
    Quick {
        title: "read screenshot",
        detail: "text from the image",
        icon: "text-recognition",
        with: &["screenshot"],
        text: "Write out all the text visible in this screenshot.",
    },
];

fn hello(hour: i8) -> &'static str {
    match hour {
        0..=4 => "still awake?",
        5..=11 => "good morning",
        12..=17 => "good afternoon",
        _ => "good evening",
    }
}

pub fn start(
    c: &Column,
    wide: f32,
    high: f32,
    begun: f32,
    to: &Hands,
    window: &mut Window,
    cx: &mut Context<Column>,
) -> AnyElement {
    let l = look(cx);
    let host = c.host.read(cx);
    let desk = &host.desk;
    let trouble = desk.talk(c.id).map_or(String::new(), |t| t.trouble(desk));
    let servers = !desk.config.providers.is_empty();
    let recent: Vec<(Text, String)> = desk
        .chats
        .iter()
        .take(3)
        .map(|c| {
            let title = one_line(&c.title);
            (
                c.id.clone(),
                if title.is_empty() {
                    "new chat".into()
                } else {
                    title
                },
            )
        })
        .collect();
    let met = host.met;
    // the head and the composer take their part
    let room = high - 42. - 120.;
    let tall = room > 430.;
    let k = own(&"start".into(), window);
    // it comes up when a new chat is begun, not when a column is drawn anew
    let at = window.use_keyed_state("came", cx, |_, _| motion::now());
    let at = *at.read(cx);
    let dawn = if motion::moves() {
        motion::after(at, 0., 1600., Ease::Out)
    } else {
        0.65
    };
    let light = aurora("light", dawn, window.is_window_active(), &l);
    let page = wide.min(720.);
    let columns = if page > 560. { 3 } else { 2 };
    let sway = if motion::moves() && window.is_window_active() {
        motion::dozes();
        -10. + 24. * motion::breath(5200.)
    } else {
        0.
    };
    let ready = trouble.is_empty();
    let mut quick = vec![];
    for (i, q) in QUICK.iter().enumerate() {
        let id = SharedString::from(format!("quick-{i}"));
        let hot = motion::is_hot(own(&id.clone().into(), window));
        let glow = motion::dye(
            key((k, "glow", i)),
            if hot && ready { l.accent } else { l.control },
            180.,
        );
        let ink = motion::dye(
            key((k, "ink", i)),
            if hot && ready { l.accent_fg } else { l.fg },
            180.,
        );
        let big = motion::go(
            key((k, "big", i)),
            if hot && ready { 1.12 } else { 1. },
            300.,
            Ease::Back(1.7),
        );
        let send = to.does(move |t, d, now| {
            let with = q.with.iter().map(|w| Text::from(*w)).collect();
            t.send(q.text, Some(with), d, now);
        });
        let one = tile(
            id,
            Tile::new(l.card, l.round(20.)).enabled(ready),
            window,
            cx,
            |d, _| {
                d.flex()
                    .flex_col()
                    .justify_center()
                    .px(u(15.))
                    .when(tall, |d| {
                        d.child(
                            div()
                                .size(u(34.))
                                .mb(u(8.))
                                .rounded(u(l.round(12.)))
                                .bg(glow)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon_as(q.icon, 18., ink, big, 0.)),
                        )
                    })
                    .child(label(q.title).text_size(u(14.)))
                    .child(
                        label(q.detail)
                            .text_size(u(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    )
            },
        )
        .w_full()
        .h(u(if tall { 104. } else { 60. }))
        .when(ready, |d| d.on_click(send));
        quick.push(arrive(at).index(i + 3).from(34.).small(0.95).wrap(one))
    }
    let mut rows = vec![];
    let mut quick = quick.into_iter();
    loop {
        let line: Vec<_> = quick.by_ref().take(columns).collect();
        if line.is_empty() {
            break;
        }
        rows.push(
            div()
                .flex()
                .gap(u(8.))
                .children(line.into_iter().map(|e| div().flex_1().min_w_0().child(e))),
        )
    }
    let small = 1. - 0.05 * begun;
    let hello = col()
        .w(u(page))
        .gap(u(10.))
        .items_center()
        .when(tall, |d| {
            d.child(
                arrive(at).small(0.4).from(20.).wrap(
                    div().w_full().flex().justify_center().child(
                        div()
                            .size(u(64.))
                            .rounded(u(l.round(22.)))
                            .bg(l.accent.alpha(0.16))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon_as("sparkles", 32., l.accent, 1., sway)),
                    ),
                ),
            )
        })
        .child(
            arrive(at).index(1).from(24.).wrap(
                label(hello(crate::time::hour()))
                    .w_full()
                    .text_center()
                    .text_size(u(30.))
                    .font_weight(FontWeight::BOLD),
            ),
        )
        .child(
            arrive(at).index(2).from(24.).wrap(
                label("what is on your mind?")
                    .w_full()
                    .text_center()
                    .pb(u(6.))
                    .text_size(u(14.))
                    .text_color(l.muted),
            ),
        )
        .when(!ready && met, |d| {
            let (head, detail) = if servers {
                ("the server is not ready", trouble.clone())
            } else {
                ("add a server first", trouble.clone())
            };
            d.child(
                tile(
                    "trouble",
                    Tile::new(l.accent.alpha(0.16), l.round(18.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .px(u(14.))
                            .gap(u(12.))
                            .child(badge("server", 34., l.accent_fg, l.accent))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .child(label(head).text_size(u(14.)))
                                    .child(
                                        said(format!("{detail}, open settings"))
                                            .text_size(u(12.))
                                            .text_color(l.muted),
                                    ),
                            )
                            .child(icon("chevron-right", 16., l.muted))
                    },
                )
                .w_full()
                .h(u(58.))
                .on_click(to.page(|p, w, cx| p.settings("models", w, cx))),
            )
        })
        .child(col().w_full().gap(u(8.)).children(rows))
        // back to what was talked about last
        .when(!recent.is_empty() && room > 500., |d| {
            d.child(
                arrive(at).index(10).from(16.).wrap(
                    row()
                        .w_full()
                        .justify_center()
                        .pt(u(6.))
                        .gap(u(6.))
                        .child(
                            label("or go on with")
                                .flex_none()
                                .pr(u(4.))
                                .text_size(u(12.))
                                .text_color(l.muted),
                        )
                        .children(recent.into_iter().enumerate().map(|(i, (id, title))| {
                            btn(("recent", i))
                                .high(34.)
                                .pad(28.)
                                .font(12.)
                                .most(190.)
                                .text(title)
                                .verbatim()
                                .base(l.card)
                                .on_click(to.page(move |p, _, cx| p.open(&id, cx)))
                        })),
                ),
            )
        })
        .when(room > 460., |d| {
            d.child(
                quiet(
                    "every command waits for your yes, root also for your password. \
                     what you ask and what commands print goes to the server",
                    &l,
                )
                .pt(u(8.))
                .text_center()
                .text_size(u(11.))
                .text_color(l.muted.alpha(0.7)),
            )
        });
    div()
        .absolute()
        .inset_0()
        .top(u(-46. * begun))
        .opacity(1. - begun)
        .child(
            div()
                .absolute()
                .left(u(-18.))
                .right(u(-18.))
                .top(u(-60.))
                .bottom(u(-40.))
                .child(light),
        )
        .child(
            div()
                .id("hello")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .items_center()
                .child(div().flex_1())
                .child(scaled(small, hello))
                .child(div().flex_1()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn it_greets_by_the_hour() {
        assert_eq!(hello(3), "still awake?");
        assert_eq!(hello(5), "good morning");
        assert_eq!(hello(12), "good afternoon");
        assert_eq!(hello(23), "good evening");
    }
}
