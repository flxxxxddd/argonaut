//! What runs by itself or brings something of its own: questions by the clock, tool servers and own commands.
use gpui::{prelude::*, *};

use super::{hooks::Hooks, parts::two, schedules::Schedules, servers::Servers};
use crate::hands::Hands;

pub struct Automation {
    schedules: Entity<Schedules>,
    servers: Entity<Servers>,
    hooks: Entity<Hooks>,
}
impl Automation {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            schedules: cx.new(|cx| Schedules::new(to.clone(), cx)),
            servers: cx.new(|cx| Servers::new(to.clone(), window, cx)),
            hooks: cx.new(|cx| Hooks::new(to, window, cx)),
        }
    }
}
impl Render for Automation {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        two(
            window,
            self.schedules.clone(),
            argonaut_ui::col()
                .child(self.servers.clone())
                .child(self.hooks.clone()),
        )
    }
}
