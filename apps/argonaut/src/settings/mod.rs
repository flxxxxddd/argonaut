use crate::{host::Host, page::Page};
use argonaut_ui::*;
use gpui::{prelude::*, *};
pub struct Settings {
    name: String,
}
impl Settings {
    pub fn new(
        name: &str,
        _: Entity<Host>,
        _: WeakEntity<Page>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Self {
        Self { name: name.into() }
    }
    pub fn go(&mut self, name: &str, cx: &mut Context<Self>) {
        self.name = name.into();
        cx.notify()
    }
}
impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        div()
            .size_full()
            .bg(l.panel)
            .child(label(self.name.clone()))
    }
}
