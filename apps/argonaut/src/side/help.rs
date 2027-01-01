//! The commands and the keys of the composer.
use argonaut_client::{keys, slash};
use argonaut_ui::{sets::set, *};
use gpui::{prelude::*, *};

use crate::{
    hands::Hands,
    parts::{cap, caps},
};

/// What a key means in the field itself. These are always the same.
const WRITES: [(&str, &str); 8] = [
    ("enter", "send"),
    ("shift enter", "a new line"),
    ("tab", "plan mode, and back"),
    ("!", "a command that is run as it is"),
    ("↑", "what you asked before"),
    ("//", "a line that begins with a slash"),
    ("@", "a file by its name, its text goes along"),
    ("esc", "close what is open"),
];

pub struct Help {
    to: Hands,
}
impl Help {
    pub fn new(to: Hands, _: &mut Context<Self>) -> Self {
        Self { to }
    }
}
impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let line = |keys: Div, about: &'static str| {
            row()
                .w_full()
                .h(u(38.))
                .pl(u(14.))
                .pr(u(18.))
                .gap(u(12.))
                .child(keys)
                .child(label(about).flex_1().text_right().text_color(l.muted))
        };
        let now = &self.to.host.read(cx).keys;
        let mac = now.mac();
        let writes = WRITES.iter().map(|(keys, about)| {
            let keys = keys.split(' ').map(|k| match k {
                "shift" => cap(keys::cap(k, mac).to_owned(), &l),
                k => cap(k, &l),
            });
            line(row().flex_none().gap(u(4.)).children(keys), about)
        });
        // the first keys of each, as they are now
        let keys: Vec<_> = keys::ALL
            .iter()
            .filter_map(|a| Some(line(caps(now.of(a.id).first()?, mac, &l), a.title)))
            .collect();
        let others = btn("others")
            .icon("keyboard", 15.)
            .text("other keys")
            .on_click(self.to.page(|p, w, cx| p.settings("shortcuts", w, cx)));
        // a command that can not be used now says why
        let off: Vec<&'static str> = {
            let page = self.to.page.upgrade();
            slash::ALL
                .iter()
                .map(|s| page.as_ref().map_or("", |p| p.read(cx).off(s.name, cx)))
                .collect()
        };
        let mut rows = vec![];
        for (s, off) in slash::ALL.iter().zip(off) {
            let name = s.name;
            let head = if s.args.is_empty() {
                format!("/{name}")
            } else {
                format!("/{name} {}", s.args)
            };
            let about = match () {
                _ if !off.is_empty() => off.to_owned(),
                _ if s.paid => format!("{} · asks the model", s.about),
                _ => s.about.to_owned(),
            };
            rows.push(
                tile(
                    SharedString::from(format!("help-{name}")),
                    Tile::new(transparent_black(), l.round(16.)).enabled(off.is_empty()),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .flex_col()
                            .justify_center()
                            .px(u(18.))
                            .child(label(head))
                            .child(
                                label(about)
                                    .text_size(u(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(l.muted),
                            )
                    },
                )
                .w_full()
                .h(u(48.))
                .on_click(cx.listener(move |h, _, window, cx| {
                    if off.is_empty() {
                        h.to.later(window, cx, move |p, w, cx| p.command(name, "", w, cx))
                    }
                })),
            )
        }
        col()
            .w_full()
            .child(set("the field to write in").rows(writes))
            .child(
                set("keys")
                    .index(1)
                    .rows(keys)
                    .row(row().w_full().justify_end().p(u(8.)).child(others)),
            )
            .child(set("commands").index(2).rows(rows))
    }
}
