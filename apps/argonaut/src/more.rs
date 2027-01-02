//! Everything that can be done with a chat, behind three dots in its head. What is here has a shortcut or a slash
//! command too: this is where one finds it without knowing them.
use std::time::Instant;

use argonaut_client::TalkId;
use argonaut_ui::{
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{
    hands::Hands,
    page::{EDGE, Page, TOP},
    parts::{caps, tall},
};

/// A command of the page, what the line says, and the shortcut that does the same.
struct Line {
    name: &'static str,
    sign: &'static str,
    text: &'static str,
    keys: &'static str,
}
const fn line(
    name: &'static str,
    sign: &'static str,
    text: &'static str,
    keys: &'static str,
) -> Line {
    Line {
        name,
        sign,
        text,
        keys,
    }
}
#[rustfmt::skip]
const LINES: [&[Line]; 3] = [
    &[
        line("find", "search", "find words in this chat", "seek"),
        line("film", "movie", "how it was made", "film"),
        line("screen", "devices", "a page, a phone or a program to look at", "screen"),
        line("git", "git-branch", "what has changed in the project", "git"),
        line("diff", "history", "its edits, and take them back", "diff"),
        line("verify", "check", "run the checks of the project", ""),
        line("timeline", "list-check", "jump to a moment of it", ""),
    ],
    &[
        line("fork", "route", "a second chat from here", ""),
        line("handoff", "share", "hand the task over to a new chat", ""),
        line("export", "download", "save it as a file", ""),
        line("permissions", "shield", "what may run without a question", ""),
        line("memory", "database", "what it remembers", ""),
    ],
    &[
        line("below", "layout-rows", "one more chat under it", "below"),
        line("zoom", "maximize", "all of the room for it", "zoom"),
        line("import", "download", "bring a chat of another agent", ""),
        line("help", "keyboard", "every command and key", "help"),
    ],
];
const HIGH: f32 = 36.;
const WIDE: f32 = 372.;

pub struct More {
    /// it is on its way out when it is not
    pub open: bool,
    pub id: TalkId,
    room: f32,
    to: Hands,
    roll: Roll,
    focus: FocusHandle,
    /// the one that the keyboard is on
    at: Option<usize>,
    born: Instant,
}
impl More {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let it = focus.clone();
        // it is not on the screen yet
        window.defer(cx, move |w, cx| w.focus(&it, cx));
        Self {
            open: true,
            id: to.id,
            room: 0.,
            to,
            roll: Roll::default(),
            focus,
            at: None,
            born: motion::now(),
        }
    }
    fn off(&self, name: &str, cx: &App) -> &'static str {
        let page = self.to.page.upgrade();
        page.map_or("", |p| p.read(cx).off(name, cx))
    }
    fn does(&self, name: &'static str, window: &mut Window, cx: &mut App) {
        self.to.later(window, cx, move |p, w, cx| {
            p.shut_more(w, cx);
            p.command(name, "", w, cx)
        })
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<&Line> = LINES.iter().flat_map(|g| g.iter()).collect();
        let can: Vec<usize> = (0..all.len())
            .filter(|i| self.off(all[*i].name, cx).is_empty())
            .collect();
        match e.keystroke.key.as_str() {
            "down" => {
                let now = self.at.map_or(-1, |a| a as i64);
                let to = can.iter().find(|i| **i as i64 > now).or(can.first());
                self.at = to.copied()
            }
            "up" => {
                let now = self.at.unwrap_or(all.len());
                let to = can.iter().rev().find(|i| **i < now).or(can.last());
                self.at = to.copied()
            }
            "enter" | "space" => {
                if let Some(i) = self.at {
                    self.does(all[i].name, window, cx)
                }
            }
            _ => return,
        }
        cx.notify();
        cx.stop_propagation()
    }
    fn row(
        &self,
        i: usize,
        it: &'static Line,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let off = self.off(it.name, cx);
        let can = off.is_empty();
        let now = &self.to.host.read(cx).keys;
        let chord = now.of(it.keys).first().map(|k| caps(k, now.mac(), l));
        let back = match self.at == Some(i) {
            true => l.accent.alpha(0.16),
            false => transparent_black(),
        };
        let name = it.name;
        let line = tile(
            SharedString::from(format!("more-{name}")),
            Tile::new(back, l.round(13.)).enabled(can),
            window,
            cx,
            |d, _| {
                d.flex()
                    .items_center()
                    .pl(u(12.))
                    .pr(u(9.))
                    .gap(u(12.))
                    .child(icon(it.sign, 17., l.accent))
                    .child(label(it.text).flex_1().min_w_0())
                    .children(chord.filter(|_| can))
            },
        )
        .aria_label(it.text)
        .w_full()
        .h(u(HIGH))
        .on_click(cx.listener(move |m, _, w, cx| {
            if can {
                m.does(name, w, cx)
            } else {
                m.to.host.update(cx, |h, cx| h.hint(off, cx))
            }
        }));
        arrive(self.born).index(i).from(8.).step(14.).wrap(line)
    }
}
impl Focusable for More {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for More {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let mut i = 0;
        let mut groups = vec![];
        for (g, lines) in LINES.iter().enumerate() {
            let mut all = vec![];
            for it in lines.iter() {
                all.push(self.row(i, it, &l, window, cx));
                i += 1
            }
            groups.push(
                col()
                    .w_full()
                    .when(g > 0, |d| {
                        d.child(div().px(u(12.)).py(u(6.)).child(rule(&l)))
                    })
                    .children(all),
            )
        }
        let (inside, body) = tall("more", col().w_full().children(groups), window, cx);
        let high = (inside + 16.).min(self.room).max(0.);
        frost(&l)
            .id("more")
            .key_context("More")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w_full()
            .h(u(high))
            .relative()
            .overflow_hidden()
            .child(div().absolute().inset(u(8.)).child(scroller(
                "more-scroll",
                &self.roll,
                l.under(l.float),
                body,
                window,
            )))
    }
}

impl Page {
    /// The three dots of a chat were pressed.
    pub fn more_of(&mut self, id: TalkId, window: &mut Window, cx: &mut Context<Self>) {
        if self.more_open(id, cx) {
            return self.shut_more(window, cx);
        }
        self.face(id, cx);
        self.close_pane(cx);
        self.drawer = false;
        let Some(c) = self.front_column(cx) else {
            return;
        };
        let to = c.update(cx, |c, cx| c.hands(cx));
        self.more = Some(cx.new(|cx| More::new(to, window, cx)));
        cx.notify()
    }
    pub fn more_open(&self, id: TalkId, cx: &App) -> bool {
        let more = self.more.as_ref().map(|m| m.read(cx));
        more.is_some_and(|m| m.open && m.id == id)
    }
    pub fn shut_more(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(m) = self.more.as_ref().filter(|m| m.read(cx).open) {
            m.update(cx, |m, cx| {
                m.open = false;
                cx.notify()
            });
            self.home(window, cx)
        }
    }
    /// It grows out of its button, down over the talk.
    pub(crate) fn dropping(
        &mut self,
        k: u64,
        wide: f32,
        high: f32,
        one: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let more = self.more.clone()?;
        let (open, id) = (more.read(cx).open, more.read(cx).id);
        let rise = motion::rise(
            key((k, "more", more.entity_id())),
            open,
            (340., Ease::Back(1.1)),
            (150., Ease::In),
        );
        let from = self.spots.at(id, "more");
        if !open && rise <= 0. || from.is_none() {
            self.more = None;
            return None;
        }
        let from = from?;
        let middle = f32::from(from.center().x) / one - EDGE;
        let (above, under) = (
            f32::from(from.top()) / one - TOP,
            f32::from(from.bottom()) / one - TOP + 8.,
        );
        // a chat in the lower half has more room over its head
        let up = high - under < 360. && above > high - under;
        let w = WIDE.min(wide - 24.);
        let x = (middle - w * 0.8).max(0.).min(wide - w).round();
        let room = if up { above - 8. } else { high - under };
        more.update(cx, |m, _| m.room = room);
        let size = 0.86 + 0.14 * rise;
        let shift = (middle - x) * (1. - size);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("beside-more")
                        .absolute()
                        .inset(u(-EDGE))
                        .when(open, |d| {
                            d.occlude()
                                .on_click(cx.listener(|p, _, w, cx| p.shut_more(w, cx)))
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .left(u(x + shift))
                        .map(|d| match up {
                            true => d.bottom(u(high - above + 8. - 10. * (1. - rise))),
                            false => d.top(u(under - 10. * (1. - rise))),
                        })
                        .w(u(w * size))
                        .opacity((rise * 1.8).clamp(0., 1.))
                        .child(scaled(size, more)),
                )
                .into_any_element(),
        )
    }
}
