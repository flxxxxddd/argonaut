//! What belongs to a chat, next to the talk: its rules, the changed files, the way back in time. The sections are in
//! its head; what has no place there gets one while it is open.
pub(crate) mod changes;
mod checks;
mod export;
mod handoff;
mod health;
mod help;
mod lore;
mod profiles;
mod rules;
mod timeline;

use std::time::Instant;

use argonaut_client::{TalkId, protocol::Text};
use argonaut_ui::{
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{hands::Hands, page::Page};
pub use {
    lore::Lore,
    profiles::Profiles,
    rules::{MINUTES, STEPS, TOKENS},
};

struct Tab {
    name: &'static str,
    icon: &'static str,
    /// what it can show, the first of them after a click
    kinds: &'static [&'static str],
}
const fn tab(name: &'static str, icon: &'static str, kinds: &'static [&'static str]) -> Tab {
    Tab { name, icon, kinds }
}
/// Those that are always there.
const TABS: [Tab; 5] = [
    tab("chat", "adjustments", &["chat", "profile", "help"]),
    tab("changes", "pencil", &["diff"]),
    tab("timeline", "history", &["timeline"]),
    tab("memory", "database", &["memory", "skills", "instructions"]),
    tab("checks", "check", &["verify"]),
];
/// Those that come when they are asked for.
const MORE: [Tab; 3] = [
    tab("health", "heartbeat", &["doctor"]),
    tab("hand over", "route", &["handoff"]),
    tab("save", "download", &["export"]),
];
/// Where the memory is among them.
const LORE: usize = 3;
fn of(kind: &str) -> &'static Tab {
    static ALWAYS: [Tab; 5] = TABS;
    static RARE: [Tab; 3] = MORE;
    let has = |t: &&Tab| t.kinds.contains(&kind);
    ALWAYS
        .iter()
        .find(has)
        .or_else(|| RARE.iter().find(has))
        .unwrap_or(&ALWAYS[0])
}
fn place(kind: &str) -> usize {
    TABS.iter()
        .position(|t| t.kinds.contains(&kind))
        .unwrap_or(TABS.len())
}

pub struct Side {
    /// how high what is in it may be
    pub room: f32,
    /// the chat it is about
    pub whose: Option<(TalkId, Text)>,
    page: WeakEntity<Page>,
    kind: &'static str,
    body: Option<AnyView>,
    lore: Option<Entity<Lore>>,
    focus: FocusHandle,
    roll: Roll,
    /// when it has turned to another section, and to which side
    turned: Option<(Instant, f32)>,
}

impl Side {
    pub fn new(page: WeakEntity<Page>, cx: &mut Context<Self>) -> Self {
        Self {
            room: 0.,
            whose: None,
            page,
            kind: "",
            body: None,
            lore: None,
            focus: cx.focus_handle(),
            roll: Roll::default(),
            turned: None,
        }
    }
    /// The section behind the name of a command.
    pub fn kind(name: &str) -> &'static str {
        of(name)
            .kinds
            .iter()
            .find(|k| **k == name)
            .copied()
            .unwrap_or("chat")
    }
    pub fn show(
        &mut self,
        kind: &'static str,
        to: Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let whose = to.talk(cx).map(|t| (t.id, t.current.clone()));
        cx.notify();
        if self.body.is_some() && self.kind == kind && self.whose == whose {
            return window.focus(&self.focus, cx);
        }
        // the three of them are one page that turns by itself
        let near = self.whose == whose && place(self.kind) == LORE && place(kind) == LORE;
        if let Some(e) = self.lore.as_ref().filter(|_| near) {
            e.update(cx, |e, cx| e.turn(kind, cx));
            self.kind = kind;
            return self.roll.to_top();
        }
        self.lore = None;
        let turns = self.body.is_some() && self.kind != kind;
        let way = if place(kind) < place(self.kind) {
            -1.
        } else {
            1.
        };
        self.turned = turns.then(|| (motion::now(), way));
        let same = self.kind == kind;
        (self.kind, self.whose) = (kind, whose);
        self.roll.to_top();
        let mut focus = self.focus.clone();
        let body: AnyView = match kind {
            "help" => cx.new(|cx| help::Help::new(to, cx)).into(),
            "diff" => cx.new(|cx| changes::Changes::new(to, cx)).into(),
            "timeline" => {
                let e = cx.new(|cx| timeline::Timeline::new(to, window, cx));
                focus = e.focus_handle(cx);
                e.into()
            }
            "memory" | "skills" | "instructions" => {
                let e = cx.new(|cx| Lore::new(kind, to, false, cx));
                self.lore = Some(e.clone());
                e.into()
            }
            "verify" => cx.new(|cx| checks::Checks::new(to, cx)).into(),
            "doctor" => cx.new(|cx| health::Health::new(to, cx)).into(),
            "handoff" => {
                let e = cx.new(|cx| handoff::Handoff::new(to, window, cx));
                focus = e.focus_handle(cx);
                e.into()
            }
            "export" => cx.new(|cx| export::Export::new(to, cx)).into(),
            "profile" => cx.new(|cx| Profiles::new(to, cx)).into(),
            _ => cx.new(|cx| rules::Rules::new(to, cx)).into(),
        };
        self.body = Some(body);
        // a chat that has only got its name takes nobody's keyboard
        if !same || turns {
            window.defer(cx, move |w, cx| w.focus(&focus, cx))
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, _: &mut Context<Self>) {
        let by = match e.keystroke.key.as_str() {
            "down" => 36.,
            "up" => -36.,
            _ => return,
        };
        let now = -self.roll.handle.offset().y;
        self.roll.to(f32::from(now + at(by, window)))
    }
    fn heads(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let open = of(self.kind);
        let extra = MORE.iter().find(|t| t.name == open.name);
        let tabs: Vec<(&str, &str, &'static str)> = TABS
            .iter()
            .chain(extra)
            .map(|t| (t.name, t.icon, t.kinds[0]))
            .collect();
        row()
            .gap(u(5.))
            .children(tabs.into_iter().map(|(name, sign, kind)| {
                let on = open.name == name;
                let k = key(("tab", name, cx.entity_id()));
                let wide = if on {
                    (measure(name, 13., FontWeight::SEMIBOLD, window).ceil() + 50.).min(150.)
                } else {
                    36.
                };
                let wide = motion::go(k, wide, 280., Ease::Out);
                let shown = motion::turn(key((k, "text")), on, 180., Ease::Linear);
                let ink = if on { l.accent_fg } else { l.fg };
                tile(
                    SharedString::from(format!("tab-{name}")),
                    Tile::new(l.card, l.round(13.).min(13.)).selected(on),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .pl(u(9.))
                            .gap(u(8.))
                            .overflow_hidden()
                            .child(icon(sign, 18., ink))
                            .when(shown > 0., |d| {
                                d.child(label(name.to_string()).text_color(ink).opacity(shown))
                            })
                    },
                )
                .w(u(wide))
                .h(u(36.))
                .on_click(cx.listener(move |s, _, window, cx| {
                    let page = s.page.clone();
                    window.defer(cx, move |w, cx| {
                        page.update(cx, |p, cx| p.show(kind, w, cx)).ok();
                    })
                }))
            }))
    }
}
/// The panel goes, and one writes on.
fn done(to: &Hands, window: &mut Window, cx: &mut App) {
    to.later(window, cx, |p, w, cx| p.dismiss(w, cx))
}

impl Render for Side {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let (shown, shift) = self.turned.map_or((1., 0.), |(at, way)| {
            (
                motion::after(at, 0., 240., Ease::Out),
                44. * way * (1. - motion::after(at, 0., 340., Ease::Quint)),
            )
        });
        let heads = self.heads(&l, window, cx);
        let body = div()
            .w_full()
            .relative()
            .left(u(shift))
            .opacity(shown)
            .children(self.body.clone());
        // a list of its own has no end to scroll to
        let whole = self.kind == "timeline";
        col()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                row()
                    .w_full()
                    .h(u(36.))
                    .mb(u(12.))
                    .justify_between()
                    .child(heads)
                    .child(
                        btn("shut")
                            .square(36.)
                            .bare()
                            .icon("x", 17.)
                            .turns(90.)
                            .about("close")
                            .on_click(cx.listener(|s, _, window, cx| {
                                let page = s.page.clone();
                                window.defer(cx, move |w, cx| {
                                    page.update(cx, |p, cx| p.dismiss(w, cx)).ok();
                                })
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(if whole {
                        body.h_full().into_any_element()
                    } else {
                        scroller("side", &self.roll, l.under(l.panel), body, window)
                            .into_any_element()
                    }),
            )
    }
}
