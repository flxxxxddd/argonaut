//! A page that is longer than its place: it thins out where there is more of it, and it rolls to what is meant.
use std::{cell::Cell, rc::Rc, time::Instant};

use gpui::{prelude::*, *};

use crate::kit::{at, fade, own};
use crate::motion::{self, Ease, key};

#[derive(Clone, Default)]
pub struct Roll {
    pub handle: ScrollHandle,
    goes: Rc<Cell<Option<(Instant, f32, f32)>>>,
}
impl Roll {
    pub fn to_top(&self) {
        self.goes.set(None);
        self.handle.set_offset(Point::default())
    }
    /// Softly to so many pixels from the top.
    pub fn to(&self, y: f32) {
        let now = -f32::from(self.handle.offset().y);
        let y = y.clamp(0., f32::from(self.handle.max_offset().y).max(0.));
        if (now - y).abs() >= 1. {
            self.goes.set(Some((motion::now(), now, y)))
        }
    }
    /// What was drawn there comes into sight, with some air around it.
    pub fn show(&self, b: Bounds<Pixels>, air: Pixels) {
        let seen = self.handle.bounds();
        let now = -self.handle.offset().y;
        if b.top() - air < seen.top() {
            self.to(f32::from(now + b.top() - air - seen.top()))
        } else if b.bottom() + air > seen.bottom() {
            self.to(f32::from(now + b.bottom() + air - seen.bottom()))
        }
    }
    fn step(&self) {
        if let Some((since, from, to)) = self.goes.get() {
            let part = motion::after(since, 0., 260., Ease::Out);
            self.handle
                .set_offset(point(px(0.), px(-(from + (to - from) * part))));
            if part >= 1. {
                self.goes.set(None)
            }
        }
    }
}

/// `color` is what lies behind it.
pub fn scroller(
    id: impl Into<ElementId>,
    roll: &Roll,
    color: Hsla,
    child: impl IntoElement,
    window: &mut Window,
) -> Div {
    roll.step();
    let id = id.into();
    let k = own(&id, window);
    let goes = roll.goes.clone();
    let (up, all) = (-roll.handle.offset().y, roll.handle.max_offset().y);
    let one = at(1., window);
    let top = motion::turn(key((k, "top")), up > one, 160., Ease::Linear);
    let low = motion::turn(key((k, "low")), up < all - one, 160., Ease::Linear);
    div()
        .size_full()
        .relative()
        .child(
            div()
                .id(id)
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&roll.handle)
                .on_scroll(move |_, _, _| goes.set(None))
                .child(child),
        )
        .child(fade(22. * top, 22. * low, color))
}
