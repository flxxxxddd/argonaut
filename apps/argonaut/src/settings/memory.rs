//! What goes along with every chat: saved facts, skills and ways to work.
use argonaut_ui::*;
use gpui::{prelude::*, *};

use super::parts::two;
use crate::{
    hands::Hands,
    side::{Lore, Profiles},
};

pub struct Memory {
    facts: Entity<Lore>,
    skills: Entity<Lore>,
    profiles: Entity<Profiles>,
}
impl Memory {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        Self {
            facts: cx.new(|cx| Lore::new("memory", to.clone(), true, cx)),
            skills: cx.new(|cx| Lore::new("skills", to.clone(), true, cx)),
            profiles: cx.new(|cx| Profiles::new(to, cx)),
        }
    }
}
impl Render for Memory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        two(
            window,
            col()
                .child(self.facts.clone())
                .child(div().pt(u(14.)).child(self.profiles.clone())),
            col().child(self.skills.clone()).child(
                quiet(
                    "facts and rules of one project are in the panel of its chat",
                    &l,
                )
                .px(u(6.))
                .pb(u(14.)),
            ),
        )
    }
}
