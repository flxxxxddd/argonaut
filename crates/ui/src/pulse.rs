//! What keeps a window moving: it asks for the next frame as long as something is on its way.
use std::{cell::RefCell, rc::Rc, time::Duration};

use gpui::{IntoElement, Styled, Task, canvas, deferred};

use crate::motion;

/// A window has one of them, and draws its [`end`](Pulse::end) somewhere inside of itself.
#[derive(Clone, Default)]
pub struct Pulse(Rc<RefCell<Option<Task<()>>>>);

impl Pulse {
    /// It is painted after everything else. A view within a view is drawn when the one around it is done already,
    /// so nobody knows earlier whether something in there still moves.
    pub fn end(&self) -> impl IntoElement + use<> {
        let wakes = self.0.clone();
        let last = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let wait = motion::next();
                *wakes.borrow_mut() = match wait {
                    None => None,
                    Some(Duration::ZERO) => {
                        window.request_animation_frame();
                        None
                    }
                    Some(wait) => {
                        let view = window.current_view();
                        Some(cx.spawn(async move |cx| {
                            cx.background_executor().timer(wait).await;
                            cx.update(|cx| cx.notify(view));
                        }))
                    }
                }
            },
        );
        deferred(last.absolute().size_0()).with_priority(usize::MAX)
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use gpui::{
        AppContext, Context, Entity, ParentElement, Render, TestAppContext, Window, div, px,
    };

    use super::*;
    use crate::motion::{Ease, key};

    struct Inside {
        to: f32,
        slow: bool,
    }
    impl Render for Inside {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            if self.slow {
                motion::dozes()
            }
            div().w(px(motion::go(key("inside"), self.to, 200., Ease::Out)))
        }
    }
    struct Around {
        inside: Entity<Inside>,
        pulse: Pulse,
        drawn: usize,
    }
    impl Render for Around {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            motion::begin(77, 1.);
            self.drawn += 1;
            div()
                .size_full()
                .child(self.inside.clone())
                .child(self.pulse.end())
        }
    }

    #[gpui::test]
    fn what_moves_in_a_view_within_keeps_the_window_going(cx: &mut TestAppContext) {
        motion::hold(Duration::ZERO);
        let (around, cx) = cx.add_window_view(|_, cx| Around {
            inside: cx.new(|_| Inside {
                to: 0.,
                slow: false,
            }),
            pulse: Pulse::default(),
            drawn: 0,
        });
        cx.run_until_parked();
        let inside = around.read_with(cx, |a, _| a.inside.clone());
        let frame = |cx: &mut gpui::VisualTestContext| {
            let n = cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.run_until_parked();
            n
        };
        assert_eq!(frame(cx), 0, "nothing moves, and nothing is asked for");

        inside.update(cx, |i, cx| {
            i.to = 100.;
            cx.notify()
        });
        cx.run_until_parked();
        motion::hold(Duration::from_millis(100));
        assert_eq!(frame(cx), 1, "it has only begun");
        motion::hold(Duration::from_millis(250));
        assert_eq!(frame(cx), 1, "it is on its way");
        assert_eq!(frame(cx), 0, "it is there");

        // what nobody looks at closely comes back by a clock
        inside.update(cx, |i, cx| {
            i.slow = true;
            cx.notify()
        });
        cx.run_until_parked();
        let was = around.read_with(cx, |a, _| a.drawn);
        assert_eq!(frame(cx), 0);
        cx.executor().advance_clock(Duration::from_millis(40));
        cx.run_until_parked();
        assert_eq!(around.read_with(cx, |a, _| a.drawn), was + 1);
    }
}
