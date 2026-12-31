//! What a new chat gets from this one. The text is made by the engine, no model is asked, and it can be changed before.
use argonaut_client::{names, protocol::Command, words::count};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::set,
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::hands::Hands;

pub struct Handoff {
    to: Hands,
    text: Entity<Area>,
    /// the text that was offered is in the field
    given: bool,
    _subs: [Subscription; 2],
}
impl Focusable for Handoff {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.text.focus_handle(cx)
    }
}
impl Handoff {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| Area::new(window, cx).size(13.));
        to.act(cx, |t, d, _| {
            t.handoff = None;
            d.tell(Command::Handoff {
                chat: t.current.clone(),
            })
        });
        Self {
            _subs: [
                cx.observe_in(&to.host, window, |h, _, window, cx| h.follow(window, cx)),
                cx.subscribe_in(&text, window, |h, _, e, window, cx| match e {
                    AreaEvent::Escape => done(&h.to, window, cx),
                    _ => cx.notify(),
                }),
            ],
            to,
            text,
            given: false,
        }
    }
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(h) = self.to.talk(cx).and_then(|t| t.handoff.clone()) else {
            return;
        };
        if h.created {
            let to = self.to.clone();
            window.defer(cx, move |w, cx| {
                to.act(cx, |t, _, _| t.handoff = None);
                done(&to, w, cx)
            })
        } else if !h.text.is_empty() && !self.given {
            self.given = true;
            self.text.update(cx, |a, cx| a.set(&h.text, cx))
        }
    }
}
impl Render for Handoff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let Some(t) = self.to.talk(cx) else {
            return div().into_any_element();
        };
        let (error, active) = t
            .handoff
            .as_ref()
            .map_or((String::new(), false), |h| (h.error.to_string(), h.active));
        let model = t.model.clone();
        let name = names::label(&self.to.host.read(cx).desk.config, &model);
        let room = f32::from(window.viewport_size().height) / f32::from(at(1., window)) - 330.;
        let high = room.max(220.);
        self.text.update(cx, |a, _| a.most(high));
        let (some, long, on) = {
            let a = self.text.read(cx);
            let t = a.text();
            (!t.trim().is_empty(), t.chars().count(), a.focused(window))
        };
        let note = match () {
            _ if !error.is_empty() => error.clone(),
            _ if active => "change what is wrong. files, trust and running commands stay in the old chat. an answer is still running there".into(),
            _ => "change what is wrong. files, trust and running commands stay in the old chat".into(),
        };
        let back = motion::dye(
            motion::key(("handoff", cx.entity_id())),
            l.fg.alpha(if on { 0.05 } else { 0. }),
            150.,
        );
        let create = cx.listener(move |h, _: &ClickEvent, _, cx| {
            let text = h.text.read(cx).text().to_owned();
            let model = model.clone();
            h.to.say(cx, |chat| Command::HandoffCreate { chat, text, model })
        });
        col()
            .w_full()
            .child(
                set("what the new chat gets to know").row(
                    div().w_full().p(u(4.)).child(
                        div()
                            .w_full()
                            .h(u(high + 24.))
                            .p(u(12.))
                            .rounded(u(l.round(16.)))
                            .bg(back)
                            .child(self.text.clone()),
                    ),
                ),
            )
            .child(
                quiet(note, &l)
                    .px(u(6.))
                    .pb(u(12.))
                    .when(!error.is_empty(), |d| d.text_color(l.danger)),
            )
            .child(
                row()
                    .gap(u(12.))
                    .child(
                        btn("start")
                            .high(36.)
                            .selected(true)
                            .icon("route", 16.)
                            .text("start the new chat")
                            .enabled(some)
                            .on_click(create),
                    )
                    .child(
                        said(format!(
                            "~{} tokens · {name}",
                            count(long.div_ceil(3) as u64)
                        ))
                        .flex_1()
                        .text_size(u(12.))
                        .text_color(l.muted),
                    ),
            )
            .into_any_element()
    }
}
