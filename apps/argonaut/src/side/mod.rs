use crate::{host::Host, page::Page};
use argonaut_ui::*;
use gpui::{prelude::*, *};
pub struct Side {
    pub room: f32,
    kind: &'static str,
}
impl Side {
    pub fn new(_: Entity<Host>, _: WeakEntity<Page>, _: &mut Context<Self>) -> Self {
        Self {
            room: 0.,
            kind: "chat",
        }
    }
    pub fn kind(_: &str) -> &'static str {
        "chat"
    }
    pub fn show(&mut self, kind: &'static str, _: &mut Window, cx: &mut Context<Self>) {
        self.kind = kind;
        cx.notify()
    }
}
impl Render for Side {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        label(self.kind)
    }
}
