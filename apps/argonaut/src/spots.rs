//! Where things stand on the screen, for what grows out of them.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

use argonaut_client::TalkId;
use gpui::{prelude::*, *};

type Known = HashMap<(TalkId, &'static str), Bounds<Pixels>>;

#[derive(Clone, Default)]
pub struct Spots(Rc<RefCell<Known>>);
impl Spots {
    /// It is drawn as it is, and its place is known from then on.
    pub fn mark(&self, id: TalkId, name: &'static str, child: impl IntoElement) -> Div {
        div()
            .relative()
            .flex_none()
            .child(child)
            .child(self.note(id, name))
    }
    /// The place of what this is put into.
    pub fn note(&self, id: TalkId, name: &'static str) -> impl IntoElement + use<> {
        let to = self.0.clone();
        canvas(
            move |b, _, _| {
                to.borrow_mut().insert((id, name), b);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
    pub fn at(&self, id: TalkId, name: &'static str) -> Option<Bounds<Pixels>> {
        self.0.borrow().get(&(id, name)).copied()
    }
}
