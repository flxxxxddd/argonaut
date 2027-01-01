//! The commands and the keys of the composer.
use argonaut_client::slash;
use argonaut_ui::{sets::set, *};
use gpui::{prelude::*, *};

use crate::hands::Hands;

const KEYS: [(&str, &str); 19] = [
    ("enter", "send"),
    ("shift enter", "a new line"),
    ("tab", "plan mode, and back"),
    ("main n", "a new chat"),
    ("main shift n", "one more chat beside"),
    ("main b", "the list of chats"),
    ("main k", "find a chat"),
    ("main ,", "settings"),
    ("alt v", "speak, and again to write it down"),
    ("main shift d", "one more chat under it"),
    ("!", "a command that is run as it is"),
    ("ctrl `", "into a terminal, and back to the chat"),
    ("main w", "close this one"),
    ("main shift enter", "all of the room for it, and back"),
    (GO, "the one on that side"),
    (CARRY, "carry it to that side"),
    ("↑", "what you asked before"),
    ("//", "a line that begins with a slash"),
    ("esc", "close what is open"),
];

// on a Mac the first two alone walk over words
const GO: &str = if cfg!(target_os = "macos") {
    "main alt ← → ↑ ↓"
} else {
    "alt ← → ↑ ↓"
};
const CARRY: &str = if cfg!(target_os = "macos") {
    "main alt shift ← → ↑ ↓"
} else {
    "alt shift ← → ↑ ↓"
};

pub struct Help {
    to: Hands,
}
impl Help {
    pub fn new(to: Hands, _: &mut Context<Self>) -> Self {
        Self { to }
    }
}
/// The key as it is written on it.
fn cap(name: &str) -> &str {
    match name {
        "main" if cfg!(target_os = "macos") => "⌘",
        "main" => "ctrl",
        "alt" if cfg!(target_os = "macos") => "⌥",
        "shift" if cfg!(target_os = "macos") => "⇧",
        n => n,
    }
}
impl Render for Help {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let keys = KEYS.iter().map(|(keys, about)| {
            row()
                .w_full()
                .h(u(38.))
                .pl(u(14.))
                .pr(u(18.))
                .gap(u(12.))
                .child(
                    row()
                        .flex_none()
                        .gap(u(4.))
                        .children(keys.split(' ').map(|k| {
                            div()
                                .min_w(u(26.))
                                .h(u(24.))
                                .px(u(8.))
                                .rounded(u(8.))
                                .bg(l.control)
                                .border_b_2()
                                .border_color(l.line)
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(said(cap(k).to_owned()).text_size(u(12.)))
                        })),
                )
                .child(label(*about).flex_1().text_right().text_color(l.muted))
        });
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
            .child(set("keys").rows(keys))
            .child(set("commands").index(1).rows(rows))
    }
}
