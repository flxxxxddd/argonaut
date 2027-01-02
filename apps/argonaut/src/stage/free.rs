//! The screens in a window of their own, for a second monitor or beside an editor. It goes back with a button, and when
//! it is closed they are put away.
use argonaut_ui::*;
use gpui::{prelude::*, *};

use super::Stage;
use crate::{
    frame::{self, LIGHTS},
    host::Host,
    page::Page,
};

/// round about everything
const EDGE: f32 = 14.;

pub struct Free {
    pub stage: Entity<Stage>,
    host: Entity<Host>,
    pulse: Pulse,
    scope: u64,
    _subs: Vec<Subscription>,
}
impl Free {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (h, p) = (host.clone(), page);
        let stage = cx.new(|cx| Stage::new(h, p, true, window, cx));
        let subs = vec![
            cx.observe_in(&host, window, |f, _, w, cx| {
                // nobody wants to see them any more, or they stand beside the chat again
                let s = &f.host.read(cx).desk.stage;
                if !s.free || !s.shown {
                    w.remove_window()
                }
                cx.notify()
            }),
            cx.observe(&stage, |_, _, cx| cx.notify()),
            look::follow(window, cx),
        ];
        Self {
            stage,
            host,
            pulse: Pulse::default(),
            scope: cx.entity_id().as_u64(),
            _subs: subs,
        }
    }
}
impl Render for Free {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        window.set_rem_size(px(16. * l.zoom));
        motion::begin(self.scope, l.speed);
        let (wide, high) = frame::room(window);
        self.stage.update(cx, |s, _| {
            s.stand.wide = wide - 2. * EDGE;
            s.stand.high = high - 2. * EDGE;
            (s.stand.alone, s.stand.edges) = (true, (true, true))
        });
        let name = self
            .host
            .read(cx)
            .desk
            .stage
            .front()
            .map_or("Argonaut".into(), |s| super::title(&s.scene));
        window.set_window_title(&name);
        let all = div()
            .id("free")
            .size_full()
            .relative()
            .rounded_b(u(frame::corner(window)))
            .bg(l.panel)
            .text_color(l.fg)
            .font_family(l.ui.clone())
            .font_features(letters())
            .text_size(u(14.))
            .child(frame::handle())
            .child(div().absolute().inset(u(EDGE)).child(self.stage.clone()))
            .child(self.pulse.end());
        frame::framed(all, &l, window, cx)
    }
}
impl Stage {
    /// The head of this window.
    pub(super) fn alone(
        &mut self,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let tabs = self.tabs(k, l, window, cx);
        row()
            .w_full()
            .h(u(42.))
            .flex_none()
            .gap(u(8.))
            .pl(u(LIGHTS))
            .child(div().flex_1().min_w_0().h_full().child(tabs))
            .child(
                btn("bound")
                    .square(40.)
                    .icon("layout-columns", 17.)
                    .base(l.card)
                    .about("back beside the chat")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.rests(cx);
                        s.host
                            .update(cx, |h, cx| h.with_desk(cx, |d| d.stage.free = false))
                    })),
            )
    }
}
