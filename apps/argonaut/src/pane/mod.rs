//! The panel that grows out of a button of the composer: what the next question goes to and what goes with it.
mod context;
mod effort;
mod mode;

use std::time::Instant;

use argonaut_client::protocol::Text;
use argonaut_ui::{
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{
    hands::Hands,
    models::{Asks, Models, Picked},
    parts::tall,
};
use context::Context_;
use effort::Efforts;
use mode::Modes;

pub struct Pane {
    /// it is on its way out when it is not
    pub open: bool,
    pub kind: &'static str,
    /// how high it may get, and how far it has come up
    pub room: f32,
    pub up: f32,
    to: Hands,
    sheet: Sheet,
    roll: Roll,
    /// when it has turned to something else
    turned: Option<Instant>,
}
enum Sheet {
    Mode(Entity<Modes>),
    Effort(Entity<Efforts>),
    Context(Entity<Context_>),
    Models(Entity<Models>),
}

impl Pane {
    pub fn new(kind: &'static str, to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sheet = Self::sheet(kind, &to, window, cx);
        Self {
            open: true,
            kind,
            room: 0.,
            up: 0.,
            to,
            sheet,
            roll: Roll::default(),
            turned: None,
        }
    }
    pub fn turn(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind != kind {
            self.kind = kind;
            self.sheet = Self::sheet(kind, &self.to, window, cx);
            self.roll.to_top();
            self.turned = Some(motion::now())
        }
        cx.notify()
    }
    /// Several models are ticked from the start.
    pub fn several(&mut self, cx: &mut Context<Self>) {
        if let Sheet::Models(e) = &self.sheet {
            e.update(cx, |m, cx| m.several(true, cx))
        }
    }
    fn sheet(kind: &str, to: &Hands, window: &mut Window, cx: &mut Context<Self>) -> Sheet {
        let to = to.clone();
        let (sheet, focus) = match kind {
            "mode" => {
                let e = cx.new(|cx| Modes::new(to, cx));
                let focus = e.focus_handle(cx);
                (Sheet::Mode(e), focus)
            }
            "effort" => {
                let e = cx.new(|cx| Efforts::new(to, window, cx));
                let focus = e.focus_handle(cx);
                (Sheet::Effort(e), focus)
            }
            "context" => {
                let e = cx.new(|cx| Context_::new(to, window, cx));
                let focus = e.focus_handle(cx);
                (Sheet::Context(e), focus)
            }
            _ => {
                let desk = &to.host.read(cx).desk;
                let talk = desk.talk(to.id);
                let value = talk.map_or(Text::default(), |t| t.model.clone());
                let now = talk.map_or(vec![], |t| t.several.clone());
                // those of the last time, or this one and one more
                let several = match &desk.config.agent.race {
                    _ if !now.is_empty() => now.clone(),
                    last if last.len() > 1 => last.clone(),
                    _ => vec![value.clone()],
                };
                let may = desk.races && talk.is_some_and(|t| t.race.is_none());
                let asks = Asks {
                    aliases: true,
                    value,
                    several: may.then_some(several),
                    ..Asks::default()
                };
                let e = cx.new(|cx| {
                    let mut m = Models::new(to.host.clone(), asks, window, cx);
                    m.several(may && !now.is_empty(), cx);
                    m
                });
                let hears = cx.subscribe_in(&e, window, move |_, _, e, window, cx| {
                    if let Picked::Model(model) = e {
                        to.act(cx, |t, d, now| t.pick(model, d, now));
                    }
                    if let Picked::Several(all) = e {
                        to.act(cx, |t, _, _| t.several = all.clone());
                    }
                    if matches!(e, Picked::Model(_) | Picked::Escape) {
                        done(&to, window, cx)
                    }
                });
                let focus = e.focus_handle(cx);
                hears.detach();
                (Sheet::Models(e), focus)
            }
        };
        // it is not on the screen yet
        window.defer(cx, move |w, cx| w.focus(&focus, cx));
        sheet
    }
}
/// It goes, and one writes on.
pub(crate) fn done(to: &Hands, window: &mut Window, cx: &mut App) {
    let page = to.page.clone();
    window.defer(cx, move |w, cx| {
        page.update(cx, |p, cx| {
            p.close_pane(cx);
            p.home(w, cx)
        })
        .ok();
    })
}

impl Render for Pane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = key(("pane", cx.entity_id()));
        let margin = if self.kind == "model" { 12. } else { 14. };
        let body = match &self.sheet {
            Sheet::Mode(e) => e.clone().into_any_element(),
            Sheet::Effort(e) => e.clone().into_any_element(),
            Sheet::Context(e) => e.clone().into_any_element(),
            Sheet::Models(e) => {
                let room = (self.room - margin * 2.).min(460.);
                e.update(cx, |m, _| m.room = room);
                e.clone().into_any_element()
            }
        };
        let shown = self
            .turned
            .map_or(1., |at| motion::after(at, 0., 260., Ease::Out));
        let (inside, body) = tall(self.kind, body, window, cx);
        // what is inside may change its size: the panel goes along, but not while it only comes up
        let ms = if self.up > 0.9 && inside > 0. {
            280.
        } else {
            0.
        };
        let high = motion::go(
            key((k, "high")),
            (inside + margin * 2.).min(self.room).max(0.),
            ms,
            Ease::Back(0.9),
        );
        let lists = matches!(self.sheet, Sheet::Models(..));
        frost(&l)
            .id("pane")
            .w_full()
            .h(u(high))
            .relative()
            .overflow_hidden()
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, window, _| {
                let by = match e.keystroke.key.as_str() {
                    "down" => 36.,
                    "up" => -36.,
                    _ => return,
                };
                let now = -p.roll.handle.offset().y;
                p.roll.to(f32::from(now + at(by, window)))
            }))
            .child(
                div()
                    .absolute()
                    .top(u(margin - 1.))
                    .bottom(u(margin - 1.))
                    .left(u(margin - 1.))
                    .right(u(margin - 1.))
                    .opacity(shown)
                    .child(if lists {
                        // a list scrolls by itself
                        body
                    } else {
                        scroller("pane-scroll", &self.roll, l.under(l.float), body, window)
                    }),
            )
    }
}
