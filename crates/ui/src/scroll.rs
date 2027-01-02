//! A page that is longer than its place: it thins out where there is more of it, and it rolls to what is meant.
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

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

/// The wheel of a mouse turns by steps, and a page that follows them jumps. What one of them wants is given out over
/// several frames, to whatever is under the pointer. Two fingers on a pad are smooth already.
#[derive(Clone, Default)]
pub struct Wheel(Rc<Turn>);
#[derive(Default)]
struct Turn {
    /// what is still to go
    left: Cell<Point<f32>>,
    at: Cell<Option<Instant>>,
    /// what is heard now comes from here
    ours: Cell<bool>,
}
/// What has the keyboard and says this among its key contexts wants the steps as they are.
pub const STEPS: &str = "Steps";
/// How far a line is that the wheel counts in, as gpui has it.
const LINE: f32 = 20.;
/// After so many milliseconds about a third of it is left.
const HOLDS: f32 = 52.;

impl Wheel {
    /// To be called while something is painted.
    pub fn listen(&self, window: &mut Window) {
        let turn = self.0.clone();
        window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let ScrollDelta::Lines(by) = e.delta else {
                // two fingers have begun meanwhile
                if !turn.ours.get() {
                    turn.left.set(Point::default())
                }
                return;
            };
            // with a key held it is no page that moves
            if !motion::moves() || e.modifiers.control || e.modifiers.platform {
                return;
            }
            if window.context_stack().iter().any(|c| c.contains(STEPS)) {
                return;
            }
            let (was, by) = (turn.left.get(), by.map(|n| n * LINE));
            // turned back: what was left of the other way does not count any more
            let sum = |was: f32, by: f32| if was * by < 0. { by } else { was + by };
            turn.left.set(point(sum(was.x, by.x), sum(was.y, by.y)));
            cx.stop_propagation();
            if turn.at.replace(Some(motion::now())).is_none() {
                turns(turn.clone(), window)
            }
        });
    }
}
fn turns(turn: Rc<Turn>, window: &Window) {
    window.on_next_frame(move |window, cx| {
        let now = motion::now();
        let gone = turn.at.get().map_or(Duration::ZERO, |t| now - t);
        let gone = (gone.as_secs_f32() * 1000.).clamp(4., 40.);
        let (by, left) = part(turn.left.get(), gone, window.scale_factor());
        turn.left.set(left);
        if by != Point::default() {
            let e = ScrollEvent {
                position: window.mouse_position(),
                delta: ScrollDelta::Pixels(by.map(px)),
                modifiers: window.modifiers(),
                ..Default::default()
            };
            turn.ours.set(true);
            window.dispatch_event(e.to_platform_input(), cx);
            turn.ours.set(false)
        }
        if turn.left.get() == Point::default() {
            turn.at.set(None)
        } else {
            turn.at.set(Some(now));
            turns(turn, window)
        }
    })
}
/// What goes in a frame of `ms`, and what is left after it. Whole dots of the screen: letters between them shimmer.
fn part(left: Point<f32>, ms: f32, scale: f32) -> (Point<f32>, Point<f32>) {
    let k = 1. - (-ms / HOLDS).exp();
    let one = |left: f32| {
        let dots = left * scale;
        if dots.abs() < 1. {
            return dots.round() / scale;
        }
        // the end does not take for ever
        ((dots * k).abs().max(1.) * dots.signum()).round() / scale
    };
    let by = left.map(one);
    let rest = |left: f32, by: f32| {
        if (left * scale).abs() < 1. {
            0.
        } else {
            left - by
        }
    };
    (by, point(rest(left.x, by.x), rest(left.y, by.y)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_step_of_the_wheel_goes_out_whole_and_in_whole_dots() {
        for (way, scale) in [(60., 1.), (-60., 1.), (180., 1.25), (-33.3, 2.)] {
            let (mut left, mut sum, mut frames) = (point(0., way), 0., vec![]);
            while left != Point::default() {
                let (by, rest) = part(left, 16.7, scale);
                assert!((by.y * scale - (by.y * scale).round()).abs() < 1e-3);
                (left, sum) = (rest, sum + by.y);
                frames.push(by.y.abs());
                assert!(frames.len() < 60, "it ends");
            }
            assert!((sum - way).abs() <= 1. / scale, "{way}: {sum}");
            assert!(frames[0] > frames[frames.len() / 2], "fast, then slower");
        }
    }
}
