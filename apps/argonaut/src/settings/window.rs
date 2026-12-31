//! What this window does by itself, and what version it is.
use argonaut_ui::sets::{entry, set};
use gpui::{prelude::*, *};

use super::parts::two;
use crate::{hands::Hands, prefs::Prefs};

pub struct Own {
    to: Hands,
    _sub: Subscription,
}
impl Own {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
        }
    }
    fn sets(&self, f: fn(&mut Prefs, bool)) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let host = self.to.host.clone();
        move |on, _, cx| host.update(cx, |h, cx| h.set(cx, |p| f(p, on)))
    }
}
impl Render for Own {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = self.to.host.read(cx);
        let p = host.prefs();
        let left = set("the window")
            .row(
                entry("the list stands beside")
                    .icon("layout-sidebar")
                    .detail("your chats, when there is room for them")
                    .switch(p.list, self.sets(|p, on| p.list = on)),
            )
            .row(
                entry("no notices")
                    .icon("bell")
                    .detail("answers come without a word from the desktop")
                    .switch(p.quiet, self.sets(|p, on| p.quiet = on)),
            );
        let engine = match (host.desk.up, host.desk.detached) {
            (false, _) => "not running",
            (_, true) => "runs as a service, and goes on without the window",
            _ => "runs with the window",
        };
        let right = set("argonaut")
            .row(
                entry("version")
                    .icon("info-circle")
                    .detail(env!("CARGO_PKG_VERSION")),
            )
            .row(entry("the engine").icon("server").detail(engine));
        two(window, left, right)
    }
}
