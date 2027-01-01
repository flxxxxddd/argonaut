//! What waits for the user, between the talk and the composer.
mod card;
mod plan;
mod question;
mod run;

use std::sync::Arc;

use argonaut_client::protocol::Part;
use argonaut_ui::{motion::Ease, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands, parts::tall};
use plan::Review;
use question::Ask;

#[derive(Clone)]
enum Card {
    Ask(Entity<Ask>),
    Plan(Entity<Review>),
}
#[derive(Default)]
pub struct Dock {
    /// a question that was answered stays for as long as it leaves
    card: Option<Card>,
    asked: Option<Arc<Part>>,
    /// all steps of the run are shown
    pub run_open: bool,
}

impl Dock {
    /// The question that waits, when it can be answered with words. A plan is a permission, and that is given by hand.
    pub fn asks(&self) -> Option<Entity<Ask>> {
        match &self.card {
            Some(Card::Ask(a)) if self.asked.is_some() => Some(a.clone()),
            _ => None,
        }
    }
}

impl Column {
    pub fn follow_dock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = self.talk(cx).and_then(|t| t.question().cloned());
        let new = match (&self.dock.asked, &asked) {
            (Some(a), Some(b)) => a.id != b.id,
            (None, Some(_)) => true,
            _ => false,
        };
        self.dock.asked = asked.clone();
        let Some(part) = asked else { return };
        let plans = &*part.name == "propose_plan";
        if new {
            let to = self.hands(cx);
            let card = if plans {
                Card::Plan(cx.new(|cx| Review::new(part, to, window, cx)))
            } else {
                Card::Ask(cx.new(|cx| Ask::new(part, to, window, cx)))
            };
            self.dock.card = Some(card.clone());
            // Whoever is about to write something else is not disturbed.
            let area = self.foot.area.read(cx);
            if self.stand.front
                && self.shown.is_empty()
                && area.text().is_empty()
                && area.focused(window)
            {
                window.defer(cx, move |w, cx| match card {
                    Card::Ask(c) => c.update(cx, |c, cx| c.focus_in(w, cx)),
                    Card::Plan(c) => c.update(cx, |c, cx| c.focus_in(w, cx)),
                })
            }
        } else {
            match &self.dock.card {
                Some(Card::Ask(c)) => c.update(cx, |c, cx| c.follow(part, window, cx)),
                Some(Card::Plan(c)) => c.update(cx, |c, cx| c.follow(part, window, cx)),
                None => {}
            }
        }
    }
    pub fn docked(
        &mut self,
        most: f32,
        wide: f32,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let k = own(&"dock".into(), window);
        let run = self.run(to, window, cx);
        let asked = self.dock.asked.is_some();
        let rise = motion::rise(k, asked, (480., Ease::Back(1.1)), (200., Ease::In));
        if !asked && rise <= 0. {
            self.dock.card = None
        }
        let card = self.dock.card.clone().filter(|_| rise > 0.).map(|c| {
            let view: AnyElement = match c {
                Card::Ask(c) => {
                    c.update(cx, |c, _| (c.most, c.wide) = (most, wide));
                    c.into_any_element()
                }
                Card::Plan(c) => {
                    c.update(cx, |c, _| c.most = most);
                    c.into_any_element()
                }
            };
            let (high, view) = tall("waits", view, window, cx);
            // It comes out from behind the composer, not through it.
            div()
                .w_full()
                .relative()
                .opacity((rise * 1.4).min(1.))
                .when(rise < 1., |d| d.h(u(high * rise)).overflow_hidden())
                .child(
                    div()
                        .w_full()
                        .when(rise < 1., |d| {
                            d.absolute().left_0().top(u(40. * (1. - rise)))
                        })
                        .child(view),
                )
        });
        if run.is_none() && card.is_none() {
            return None;
        }
        Some(
            col()
                .w_full()
                .gap(u(8.))
                .pb(u(8.))
                .children(run)
                .children(card)
                .into_any_element(),
        )
    }
}
