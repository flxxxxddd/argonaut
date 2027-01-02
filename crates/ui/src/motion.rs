//! What moves: a value goes to its new place instead of jumping there. A drawing asks for the value of now,
//! by a key; nothing has to be started or stopped. What is not drawn any more is forgotten
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use gpui::{Hsla, Rgba};

/// how something gets from one place to another
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    /// fast, then slower
    Out,
    /// the same, stronger
    Quint,
    /// slow, then faster
    In,
    /// slow at both ends
    InOut,
    /// it goes a little too far and comes back
    Back(f32),
    /// it takes a run
    InBack,
}

impl Ease {
    pub fn at(self, p: f32) -> f32 {
        let p = p.clamp(0., 1.);
        let q = p - 1.;
        match self {
            Ease::Linear => p,
            Ease::Out => 1. + q * q * q,
            Ease::Quint => 1. + q * q * q * q * q,
            Ease::In => p * p * p,
            Ease::InOut => (1. - (PI * p).cos()) / 2.,
            Ease::Back(over) => 1. + (over + 1.) * q * q * q + over * q * q,
            Ease::InBack => p * p * (2.70158 * p - 1.70158),
        }
    }
}

#[derive(Clone, Copy)]
struct Glide<const N: usize> {
    from: [f32; N],
    to: [f32; N],
    at: Instant,
    ms: f32,
    ease: Ease,
    seen: u64,
}

impl<const N: usize> Glide<N> {
    fn now(&self, now: Instant) -> ([f32; N], bool) {
        let p = if self.ms <= 0. {
            1.
        } else {
            now.saturating_duration_since(self.at).as_secs_f32() * 1000. / self.ms
        };
        if p >= 1. {
            return (self.to, false);
        }
        let k = self.ease.at(p);
        (
            std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k),
            true,
        )
    }
}

/// a thing that happened, and when
struct Event {
    value: u64,
    at: Option<Instant>,
    seen: u64,
}

struct State {
    scope: u64,
    frame: u64,
    frames: HashMap<u64, u64>,
    one: HashMap<(u64, u64), Glide<1>>,
    four: HashMap<(u64, u64), Glide<4>>,
    hot: HashMap<(u64, u64), u64>,
    down: HashMap<(u64, u64), u64>,
    events: HashMap<(u64, u64), Event>,
    /// something is on its way; something goes on for ever; something does that nobody watches closely
    live: bool,
    even: bool,
    was_even: bool,
    /// something turns only because this frame is not the last one
    counts: bool,
    slow: bool,
    speed: f32,
    now: Instant,
    born: Instant,
    /// time as a test wants it
    clock: Option<Duration>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State {
        scope: 0,
        frame: 0,
        frames: HashMap::new(),
        one: HashMap::new(),
        four: HashMap::new(),
        hot: HashMap::new(),
        down: HashMap::new(),
        events: HashMap::new(),
        live: false,
        even: false,
        was_even: false,
        counts: false,
        slow: false,
        speed: 1.,
        now: Instant::now(),
        born: Instant::now(),
        clock: None,
    });
}

pub fn key(x: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

/// a window begins to draw itself. All of a frame happens at the same moment
pub fn begin(scope: u64, speed: f32) {
    STATE.with_borrow_mut(|s| {
        let f = s.frames.entry(scope).or_default();
        *f += 1;
        let f = *f;
        (s.scope, s.frame, s.speed) = (scope, f, speed);
        s.was_even = s.even || s.live;
        (s.live, s.even, s.slow, s.counts) = (false, false, false, false);
        s.now = s.clock.map_or_else(Instant::now, |d| s.born + d);
        s.one.retain(|k, g| k.0 != scope || g.seen + 1 >= f);
        s.four.retain(|k, g| k.0 != scope || g.seen + 1 >= f);
        s.events.retain(|k, g| k.0 != scope || g.seen + 1 >= f);
        s.hot.retain(|k, n| k.0 != scope || *n + 1 >= f);
        s.down.retain(|k, n| k.0 != scope || *n + 1 >= f);
    });
}

/// when the next frame is needed
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// not before something changes
    Never,
    /// as soon as the screen can show one
    Soon,
    /// the first that the screen can show after this moment
    Even(Instant),
    /// after so long, and it does not matter whether it is a little later
    Slow(Duration),
}
pub fn next() -> Next {
    STATE.with_borrow(|s| match () {
        _ if s.live => Next::Soon,
        // every second one of a screen that shows 120, and each one of 60
        _ if s.even || s.counts => Next::Even(s.now + Duration::from_millis(12)),
        _ if s.slow => Next::Slow(Duration::from_millis(30)),
        _ => Next::Never,
    })
}
/// for what is on its way and arrives: it gets every frame that the screen can show
pub fn alive() {
    STATE.with_borrow_mut(|s| s.live = true)
}
/// For what goes on for ever. The whole window is drawn for it, and there may be an hour of it, so it does not get
/// more than 60 frames a second.
pub fn steady() {
    STATE.with_borrow_mut(|s| s.even = true)
}
/// for what goes on for ever and is not looked at closely
pub fn dozes() {
    STATE.with_borrow_mut(|s| s.slow = true)
}
pub fn moves() -> bool {
    STATE.with_borrow(|s| s.speed > 0.01)
}
/// the moment of the frame that is drawn; between frames, the real one
pub fn now() -> Instant {
    STATE.with_borrow(|s| s.clock.map_or_else(Instant::now, |d| s.born + d))
}
/// Frames come one after another for something else: what turns is drawn in each of them and needs none of its own.
/// Who hears that it is so gets at least one more, to turn by itself from there on.
pub fn drawn_anew() -> bool {
    STATE.with_borrow_mut(|s| {
        s.counts |= s.was_even;
        s.was_even
    })
}
/// Time begins now. Sprites that gpui turns by itself go by its own clock, which begins with the program: called
/// right after that, both say the same.
pub fn start() {
    STATE.with_borrow(|_| ())
}
/// time is moved by hand
pub fn held() -> bool {
    STATE.with_borrow(|s| s.clock.is_some())
}
/// time stands still and goes on only by hand: for pictures and tests
pub fn hold(at: Duration) {
    STATE.with_borrow_mut(|s| s.clock = Some(at))
}

#[cfg_attr(feature = "pace", track_caller)]
fn glide<const N: usize>(
    map: fn(&mut State) -> &mut HashMap<(u64, u64), Glide<N>>,
    k: u64,
    first: Option<[f32; N]>,
    to: [f32; N],
    ms: f32,
    ease: Ease,
) -> [f32; N] {
    #[cfg(feature = "pace")]
    let at = std::panic::Location::caller();
    STATE.with_borrow_mut(|s| {
        if s.speed <= 0.01 {
            return to;
        }
        let (scope, seen, now, ms) = (s.scope, s.frame, s.now, ms * s.speed);
        #[cfg(feature = "pace")]
        if let Some(first) = first.filter(|f| *f != to) {
            let new = !map(s).contains_key(&(scope, k));
            new.then(|| eprintln!("begins: {} {k:x} {first:?} to {to:?}", at));
        }
        let first = first.unwrap_or(to);
        let g = map(s).entry((scope, k)).or_insert(Glide {
            from: first,
            to: first,
            at: now,
            ms: 0.,
            ease,
            seen,
        });
        g.seen = seen;
        if g.to != to {
            let from = g.now(now).0;
            *g = Glide {
                from,
                to,
                at: now,
                ms,
                ease,
                seen,
            }
        }
        let (v, more) = g.now(now);
        s.live |= more;
        v
    })
}

/// where it is on its way to `to`; the first time it is seen it stands there already
pub fn go(k: u64, to: f32, ms: f32, ease: Ease) -> f32 {
    glide(|s| &mut s.one, k, None, [to], ms, ease)[0]
}
/// the same, but it begins at `first`
#[cfg_attr(feature = "pace", track_caller)]
pub fn go_from(k: u64, first: f32, to: f32, ms: f32, ease: Ease) -> f32 {
    glide(|s| &mut s.one, k, Some([first]), [to], ms, ease)[0]
}
/// 1 when it is on, 0 when it is not, and what lies between
pub fn turn(k: u64, on: bool, ms: f32, ease: Ease) -> f32 {
    go(k, on as u8 as f32, ms, ease)
}
/// it opens in one way and closes in another
#[cfg_attr(feature = "pace", track_caller)]
pub fn rise(k: u64, on: bool, open: (f32, Ease), shut: (f32, Ease)) -> f32 {
    let (ms, ease) = if on { open } else { shut };
    go_from(k, 0., on as u8 as f32, ms, ease)
}
/// For finding out what comes twice: each arrival is told once.
#[cfg(feature = "pace")]
pub fn arrives(at: Instant, from: &'static std::panic::Location<'static>) {
    thread_local!(static SEEN: RefCell<std::collections::HashSet<(Instant, u32)>> = RefCell::default());
    if SEEN.with_borrow_mut(|s| s.insert((at, from.line()))) {
        eprintln!("arrives: {from}")
    }
}
/// a colour that changes
pub fn dye(k: u64, to: Hsla, ms: f32) -> Hsla {
    let c = Rgba::from(to);
    let [r, g, b, a] = glide(
        |s| &mut s.four,
        key((k, "dye")),
        None,
        [c.r, c.g, c.b, c.a],
        ms,
        Ease::Linear,
    );
    Rgba { r, g, b, a }.into()
}

/// milliseconds since `value` has become another one; None while nobody has seen it change
pub fn since(k: u64, value: impl Hash) -> Option<f32> {
    let value = key(value);
    STATE.with_borrow_mut(|s| {
        let (at, seen, now, speed) = ((s.scope, k), s.frame, s.now, s.speed);
        let e = s.events.entry(at).or_insert(Event {
            value,
            at: None,
            seen,
        });
        e.seen = seen;
        if e.value != value {
            (e.value, e.at) = (value, Some(now))
        }
        (speed > 0.01)
            .then(|| {
                e.at.map(|t| now.saturating_duration_since(t).as_secs_f32() * 1000. / speed)
            })
            .flatten()
    })
}
/// a part of a movement of several: from `after` for `ms`, 0 to 1. While it lasts, frames are asked for
pub fn part(since: f32, after: f32, ms: f32, ease: Ease) -> f32 {
    let p = (since - after) / ms;
    if p < 1. {
        alive()
    }
    ease.at(p)
}
/// the same for something that has begun at a moment that is known
pub fn after(at: Instant, wait: f32, ms: f32, ease: Ease) -> f32 {
    let (now, speed) = STATE.with_borrow(|s| (s.now, s.speed));
    if speed <= 0.01 {
        return 1.;
    }
    let t = now.saturating_duration_since(at).as_secs_f32() * 1000. / speed;
    if t >= wait + ms {
        1.
    } else {
        part(t, wait, ms, ease)
    }
}

/// where in a round of `ms` everything is, 0 to 1. It does not depend on the speed of the rest
pub fn round(ms: f32) -> f32 {
    STATE.with_borrow(|s| {
        if s.speed <= 0.01 {
            0.
        } else {
            (s.now.saturating_duration_since(s.born).as_secs_f64() * 1000. % ms as f64) as f32 / ms
        }
    })
}
/// there and back, softly: 0, 1, 0
pub fn breath(ms: f32) -> f32 {
    (1. - (round(ms) * 2. * PI).cos()) / 2.
}
/// seconds since the program has begun, for things that drift
pub fn clock() -> f32 {
    STATE.with_borrow(|s| {
        if s.speed <= 0.01 {
            0.
        } else {
            s.now.saturating_duration_since(s.born).as_secs_f32()
        }
    })
}

// ── the pointer ──
pub fn hot(k: u64, on: bool) {
    STATE.with_borrow_mut(|s| {
        let (at, f) = ((s.scope, k), s.frame);
        if on {
            s.hot.insert(at, f);
        } else {
            s.hot.remove(&at);
            s.down.remove(&at);
        }
    })
}
pub fn press(k: u64, on: bool) {
    STATE.with_borrow_mut(|s| {
        let (at, f) = ((s.scope, k), s.frame);
        if on {
            s.down.insert(at, f);
        } else {
            s.down.remove(&at);
        }
    })
}
pub fn is_hot(k: u64) -> bool {
    STATE.with_borrow_mut(|s| {
        let (at, f) = ((s.scope, k), s.frame);
        s.hot.get_mut(&at).map(|n| *n = f).is_some()
    })
}
pub fn is_down(k: u64) -> bool {
    STATE.with_borrow_mut(|s| {
        let (at, f) = ((s.scope, k), s.frame);
        s.down.get_mut(&at).map(|n| *n = f).is_some()
    })
}
/// a little smaller under the finger, and a spring when it is let go
pub fn squeeze(k: u64) -> f32 {
    let down = is_down(k);
    go(
        key((k, "squeeze")),
        if down { 0.93 } else { 1. },
        if down { 90. } else { 320. },
        if down { Ease::Out } else { Ease::Back(3.) },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn it_goes_and_arrives() {
        begin(1, 1.);
        assert_eq!(go(7, 0., 40., Ease::Out), 0.);
        assert_eq!(next(), Next::Never);
        begin(1, 1.);
        assert!(go(7, 1., 40., Ease::Out) < 0.5 && next() == Next::Soon);
        std::thread::sleep(Duration::from_millis(50));
        begin(1, 1.);
        assert_eq!(go(7, 1., 40., Ease::Out), 1.);
        assert_eq!(next(), Next::Never);
        // away for a while: it stands where it should at once
        begin(1, 1.);
        begin(1, 1.);
        assert_eq!(go(7, 5., 40., Ease::Out), 5.);
        // nothing moves when the user does not want it
        begin(1, 0.);
        assert_eq!(go(7, 9., 40., Ease::Out), 9.);
        assert_eq!(rise(8, true, (40., Ease::Out), (40., Ease::In)), 1.);
    }

    #[test]
    fn what_turns_gets_its_frames_from_others_while_there_are_some() {
        begin(3, 1.);
        assert!(!drawn_anew());
        steady();
        assert!(matches!(next(), Next::Even(_)));
        begin(3, 1.);
        assert!(drawn_anew());
        // the other one has ended: one more, and then it is on its own
        assert!(matches!(next(), Next::Even(_)));
        begin(3, 1.);
        assert!(!drawn_anew());
        assert_eq!(next(), Next::Never);
    }

    #[test]
    fn a_change_is_noticed_once() {
        begin(2, 1.);
        assert_eq!(since(1, "a"), None);
        begin(2, 1.);
        assert_eq!(since(1, "a"), None);
        begin(2, 1.);
        assert_eq!(since(1, "b"), Some(0.));
        assert_eq!(part(500., 0., 400., Ease::Out), 1.);
    }

    #[test]
    fn every_way_begins_and_ends_right() {
        for e in [
            Ease::Linear,
            Ease::Out,
            Ease::Quint,
            Ease::In,
            Ease::InOut,
            Ease::Back(1.6),
            Ease::InBack,
        ] {
            assert!(
                e.at(0.).abs() < 1e-5 && (e.at(1.) - 1.).abs() < 1e-5,
                "{e:?}"
            );
        }
        assert!(Ease::Back(3.).at(0.6) > 1. && Ease::InBack.at(0.3) < 0.);
    }
}
