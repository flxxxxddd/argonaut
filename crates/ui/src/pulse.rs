//! What keeps a window moving: it asks for the next frame as long as something is on its way.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{App, EntityId, IntoElement, PowerMode, Styled, Task, Window, canvas, deferred};

use crate::{
    motion::{self, Next},
    scroll::Wheel,
};

/// A window has one of them, and draws its [`end`](Pulse::end) somewhere inside of itself.
#[derive(Clone)]
pub struct Pulse(Rc<Beat>);
impl Default for Pulse {
    fn default() -> Self {
        Self::new(COUNTS)
    }
}

#[derive(Default)]
struct Beat {
    /// a clock that rings when the next frame is due
    clock: RefCell<Option<Task<()>>>,
    /// frames of the screen go by until this moment
    after: Cell<Option<Instant>>,
    skips: Cell<bool>,
    screen: RefCell<Screen>,
    /// how soon the next one is wanted
    haste: Cell<f32>,
    counts: bool,
    wheel: Wheel,
}

/// On Linux a frame that is let go by is not followed by the next one of the screen: gpui looks again after 16.7 ms, and
/// on a screen that shows 144 in a second that is somewhere between two of them. So frames are not let go by there.
/// How long one takes is measured, and a clock rings early in the one that is meant.
const COUNTS: bool = cfg!(target_os = "linux");

/// How long the screen shows a frame.
#[derive(Default)]
struct Screen {
    last: Option<Instant>,
    gaps: Vec<f32>,
    /// in milliseconds, and when that was found out: a window can go to another screen
    known: Option<(f32, Instant)>,
}
impl Screen {
    const ENOUGH: usize = 9;
    const HOLDS: Duration = Duration::from_secs(5);
    /// The screen has shown a frame right after the last one.
    fn shown(&mut self, now: Instant) {
        if let Some(last) = self.last.replace(now) {
            let gap = (now - last).as_secs_f32() * 1000.;
            if (2. ..60.).contains(&gap) {
                self.gaps.push(gap)
            }
        }
        if self.gaps.len() == Self::ENOUGH {
            // one that came too late counts for two, so the short ones are right
            self.gaps.sort_by(f32::total_cmp);
            self.known = Some((self.gaps[Self::ENOUGH / 4], now));
            self.gaps.clear()
        }
    }
    /// What is drawn next does not follow on this.
    fn rests(&mut self) {
        self.last = None
    }
    /// How long to wait after a frame was shown, so that the next one comes about `ms` after it. Nothing is the next one.
    fn wait(&self, ms: f32, now: Instant) -> Option<Duration> {
        let (one, _) = self.known.filter(|k| now - k.1 < Self::HOLDS)?;
        let steps = ((ms + 0.9) / one).floor();
        (steps > 1.).then(|| Duration::from_secs_f32((steps - 0.85) * one / 1000.))
    }
}

impl Pulse {
    fn new(counts: bool) -> Self {
        Self(Rc::new(Beat {
            counts,
            ..Default::default()
        }))
    }
    /// It is painted after everything else. A view within a view is drawn when the one around it is done already,
    /// so nobody knows earlier whether something in there still moves.
    pub fn end(&self) -> impl IntoElement + use<> {
        let beat = self.0.clone();
        let last = canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                beat.wheel.listen(window);
                let next = motion::next();
                #[cfg(feature = "pace")]
                pace::drawn(next);
                let view = window.current_view();
                beat.after.set(None);
                let mut clock = None;
                match next {
                    Next::Never => beat.screen.borrow_mut().rests(),
                    Next::Soon if beat.counts => tick(&beat, view, 0., window),
                    Next::Soon => window.request_animation_frame(),
                    Next::Even(_) if beat.counts => {
                        let saves = cx.power_mode() == PowerMode::LowPower;
                        tick(&beat, view, if saves { 33.4 } else { 16.7 }, window)
                    }
                    Next::Slow(wait) if beat.counts && beat.screen.borrow().known.is_some() => {
                        tick(&beat, view, wait.as_secs_f32() * 1000. + 4., window)
                    }
                    Next::Even(after) => {
                        beat.after.set(Some(after));
                        skip(&beat, view, window)
                    }
                    Next::Slow(wait) => {
                        clock = Some(cx.spawn(async move |cx| {
                            cx.background_executor().timer(wait).await;
                            cx.update(|cx| cx.notify(view));
                        }))
                    }
                }
                *beat.clock.borrow_mut() = clock
            },
        );
        deferred(last.absolute().size_0()).with_priority(usize::MAX)
    }
}
/// The next frame that is drawn is the one after about `ms`. There is one that waits, however often the window is drawn
/// meanwhile, and what is in a hurry does not wait for what is not.
fn tick(beat: &Rc<Beat>, view: EntityId, ms: f32, window: &Window) {
    beat.after.set(Some(motion::now()));
    beat.haste.set(beat.haste.get().min(ms));
    if beat.skips.replace(true) {
        return;
    }
    let beat = beat.clone();
    window.on_next_frame(move |_, cx: &mut App| {
        #[cfg(feature = "pace")]
        pace::shown();
        let now = motion::now();
        beat.skips.set(false);
        beat.screen.borrow_mut().shown(now);
        let ms = beat.haste.replace(f32::MAX);
        if beat.after.get().is_none() {
            return;
        }
        let Some(wait) = beat.screen.borrow().wait(ms, now) else {
            return cx.notify(view);
        };
        beat.screen.borrow_mut().rests();
        *beat.clock.borrow_mut() = Some(cx.spawn(async move |cx| {
            cx.background_executor().timer(wait).await;
            cx.update(|cx| cx.notify(view));
        }))
    })
}
/// Lets frames of the screen go by until it is time. A clock would ring between two of them, and a Mac that is told
/// about the next frame late shows it even later. There is one that waits, however often the window is drawn meanwhile.
fn skip(beat: &Rc<Beat>, view: EntityId, window: &Window) {
    if beat.skips.replace(true) {
        return;
    }
    let beat = beat.clone();
    window.on_next_frame(move |window, cx| {
        beat.skips.set(false);
        #[cfg(feature = "pace")]
        pace::shown();
        match beat.after.get() {
            Some(after) if motion::now() < after => skip(&beat, view, window),
            Some(_) => cx.notify(view),
            None => {}
        }
    })
}

/// How evenly a window moves, a line every two seconds: for finding out why it does not.
#[cfg(feature = "pace")]
mod pace {
    use std::{
        cell::RefCell,
        time::{Duration, Instant},
    };

    use crate::motion::Next;

    #[derive(Default)]
    struct Told {
        from: Option<Instant>,
        last: Option<Instant>,
        gaps: Vec<f64>,
        /// the same for the frames of the screen that are waited for
        screen: (Option<Instant>, Vec<f64>),
        /// frames that came because something moves
        moves: usize,
    }
    thread_local!(static TOLD: RefCell<Told> = RefCell::default());

    pub fn shown() {
        TOLD.with_borrow_mut(|t| {
            let now = Instant::now();
            if let Some(last) = t.screen.0.replace(now) {
                t.screen.1.push((now - last).as_secs_f64() * 1000.)
            }
        })
    }
    pub fn drawn(next: Next) {
        TOLD.with_borrow_mut(|t| {
            let now = Instant::now();
            if let Some(last) = t.last.replace(now) {
                t.gaps.push((now - last).as_secs_f64() * 1000.)
            }
            t.moves += (next == Next::Soon) as usize;
            let from = *t.from.get_or_insert(now);
            if now - from < Duration::from_secs(2) || t.gaps.is_empty() {
                return;
            }
            t.gaps.sort_by(f64::total_cmp);
            let at = |p: f64| t.gaps[((t.gaps.len() - 1) as f64 * p) as usize];
            eprintln!(
                "pace: {:>5.1} frames a second, {} move, gaps in ms: half {:.1}, 95% {:.1}, 99% {:.1}, most {:.1}",
                t.gaps.len() as f64 / (now - from).as_secs_f64(),
                t.moves,
                at(0.5),
                at(0.95),
                at(0.99),
                at(1.)
            );
            let mut ticks = [0; 5];
            for ms in t.screen.1.drain(..) {
                ticks[((ms / 8.33).round() as usize).min(4)] += 1
            }
            eprintln!("pace: of the screen, in 120ths of a second: {ticks:?}");
            (t.from, t.moves) = (Some(now), 0);
            t.gaps.clear()
        })
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use std::time::Duration;

    use gpui::{
        AppContext, Context, Entity, ParentElement, Render, TestAppContext, Window, div, px,
    };

    use super::*;
    use crate::motion::{Ease, key};

    struct Inside {
        to: f32,
        slow: bool,
        even: bool,
    }
    impl Render for Inside {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            if self.slow {
                motion::dozes()
            }
            if self.even {
                motion::steady()
            }
            div().w(px(motion::go(key("inside"), self.to, 200., Ease::Out)))
        }
    }
    struct Around {
        inside: Entity<Inside>,
        pulse: Pulse,
        drawn: usize,
    }
    impl Around {
        fn new(counts: bool, cx: &mut Context<Self>) -> Self {
            Self {
                inside: cx.new(|_| Inside {
                    to: 0.,
                    slow: false,
                    even: false,
                }),
                pulse: Pulse::new(counts),
                drawn: 0,
            }
        }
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
        let (around, cx) = cx.add_window_view(|_, cx| Around::new(false, cx));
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

        // What goes on for ever gets every second frame of a fast screen. Other reasons to draw do not make it more.
        inside.update(cx, |i, cx| {
            (i.slow, i.even) = (false, true);
            cx.notify()
        });
        cx.run_until_parked();
        let (was, mut asked) = (around.read_with(cx, |a, _| a.drawn), 0);
        for i in 1..=24 {
            motion::hold(Duration::from_micros(250_000 + i * 8_333));
            asked = asked.max(frame(cx));
            if i % 8 == 0 {
                inside.update(cx, |_, cx| cx.notify());
                cx.run_until_parked();
            }
        }
        let drawn = around.read_with(cx, |a, _| a.drawn) - was;
        assert!((12..=15).contains(&drawn), "{drawn}");
        assert_eq!(asked, 1, "one waits, not one for each frame");
    }

    /// As on a desktop that says nothing more when nothing was drawn after one of its frames.
    #[gpui::test]
    fn a_fast_screen_is_counted_where_no_frame_can_be_let_go_by(cx: &mut TestAppContext) {
        motion::hold(Duration::ZERO);
        let (around, cx) = cx.add_window_view(|_, cx| Around::new(true, cx));
        around.update(cx, |a, cx| {
            a.inside.update(cx, |i, cx| {
                i.even = true;
                cx.notify()
            })
        });
        cx.run_until_parked();
        let one = Duration::from_micros(6_944);
        let (mut now, mut drawn) = (Duration::ZERO, vec![]);
        for _ in 0..60 {
            let was = around.read_with(cx, |a, _| a.drawn);
            now += one;
            motion::hold(now);
            cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.run_until_parked();
            // what rings before the next frame
            cx.executor().advance_clock(one);
            cx.run_until_parked();
            drawn.push(around.read_with(cx, |a, _| a.drawn) - was);
        }
        assert!(drawn[..8].iter().all(|n| *n == 1), "measured: {drawn:?}");
        let even = &drawn[14..];
        assert!(
            even.chunks(2).all(|two| two.iter().sum::<usize>() == 1),
            "{drawn:?}"
        );
    }
    #[test]
    fn so_many_frames_for_one() {
        let now = Instant::now();
        let steps = |hz: f32, ms: f32| {
            let screen = Screen {
                known: Some((1000. / hz, now)),
                ..Default::default()
            };
            let wait = screen.wait(ms, now);
            wait.map_or(1., |w| (w.as_secs_f32() * hz + 0.85).round())
        };
        let of = |ms: f32| [60., 75., 120., 144., 165., 240.].map(|hz| steps(hz, ms));
        assert_eq!(of(16.7), [1., 1., 2., 2., 2., 4.]);
        assert_eq!(of(33.4), [2., 2., 4., 4., 5., 8.]);
        assert_eq!(of(0.), [1.; 6]);
    }
}
