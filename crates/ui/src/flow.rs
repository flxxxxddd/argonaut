//! A list whose lines are known by a name. One that is new slides in, one that is gone slides out, and the others go to
//! their new places. Only what can be seen is made.
use std::{collections::HashMap, time::Instant};

use gpui::{prelude::*, *};

use crate::kit::{at, own, u};
use crate::motion::{self, Ease};
use crate::scroll::{Roll, scroller};

pub struct Line<T> {
    pub key: u64,
    /// in the lengths of `u`
    pub high: f32,
    pub what: T,
}
struct Place {
    from: f32,
    to: f32,
    moved: Option<Instant>,
    /// when it came, if one could see it
    born: Option<Instant>,
}
impl Place {
    fn now(&self) -> f32 {
        let part = self
            .moved
            .map_or(1., |at| motion::after(at, 0., 340., Ease::Quint));
        self.from + (self.to - self.from) * part
    }
}
struct Gone<T> {
    line: Line<T>,
    y: f32,
    at: Instant,
}
pub struct Flow<T> {
    pub roll: Roll,
    pub lines: Vec<Line<T>>,
    places: HashMap<u64, Place>,
    gone: Vec<Gone<T>>,
    gap: f32,
    /// how far to the side they come from
    aside: f32,
    high: f32,
    begun: bool,
    /// the line that has a light behind it, and the colour of that
    pub lit: Option<(usize, Hsla)>,
}
impl<T> Flow<T> {
    pub fn new(gap: f32, aside: f32) -> Self {
        Self {
            roll: Roll::default(),
            lines: vec![],
            places: HashMap::new(),
            gone: vec![],
            gap,
            aside,
            high: 0.,
            begun: false,
            lit: None,
        }
    }
    /// How high all of it is.
    pub fn high(&self) -> f32 {
        self.high
    }
    /// The first lines only stand there; from then on everything moves.
    pub fn set(&mut self, lines: Vec<Line<T>>) {
        let now = motion::now();
        let moves = self.begun && motion::moves();
        let old = std::mem::take(&mut self.lines);
        let mut was = std::mem::take(&mut self.places);
        let mut y = 0.;
        for l in &lines {
            let place = match was.remove(&l.key) {
                Some(p) if p.to == y => p,
                Some(p) => Place {
                    from: p.now(),
                    to: y,
                    moved: moves.then_some(now),
                    born: p.born,
                },
                None => Place {
                    from: y,
                    to: y,
                    moved: None,
                    born: moves.then_some(now),
                },
            };
            self.places.insert(l.key, place);
            y += l.high + self.gap
        }
        self.gone.retain(|g| {
            motion::after(g.at, 0., 200., Ease::Linear) < 1.
                && !self.places.contains_key(&g.line.key)
        });
        if moves {
            for line in old {
                if let Some(p) = was.remove(&line.key) {
                    let y = p.now();
                    self.gone.push(Gone { line, y, at: now })
                }
            }
        }
        self.begun = true;
        self.high = (y - self.gap).max(0.);
        self.lines = lines
    }
    /// The line comes into sight.
    pub fn bring(&self, i: usize, window: &Window) {
        let Some(l) = self.lines.get(i) else { return };
        let one = f32::from(at(1., window));
        let top = self.places.get(&l.key).map_or(0., |p| p.to) * one;
        let room = f32::from(self.roll.handle.bounds().size.height);
        let up = -f32::from(self.roll.handle.offset().y);
        let air = 20. * one;
        if top - air < up {
            self.roll.to(top - air)
        } else if top + l.high * one + air > up + room {
            self.roll.to(top + l.high * one + air - room)
        }
    }
    /// `color` is what lies behind it.
    pub fn draw<V>(
        &mut self,
        id: impl Into<ElementId>,
        color: Hsla,
        window: &mut Window,
        cx: &mut Context<V>,
        mut line: impl FnMut(&T, &mut Window, &mut Context<V>) -> AnyElement,
    ) -> Div {
        let one = f32::from(at(1., window));
        let up = -f32::from(self.roll.handle.offset().y) / one;
        let room = f32::from(self.roll.handle.bounds().size.height) / one;
        // before it was drawn once nobody knows how much of it is seen
        let room = if room > 0. { room } else { 1200. };
        let seen = |y: f32, high: f32| y + high > up - 60. && y < up + room + 60.;
        self.gone
            .retain(|g| motion::after(g.at, 0., 180., Ease::Linear) < 1.);
        // what moves in a line is known by the names around it, and those have to be there already
        let mut line = |l: &Line<T>, window: &mut Window| {
            window.with_id(("line", l.key), |window| line(&l.what, window, cx))
        };
        let place = |key: u64, y: f32, high: f32| {
            div()
                .id(("line", key))
                .absolute()
                .top(u(y))
                .left_0()
                .w_full()
                .h(u(high))
        };
        let mut all = vec![];
        let id = id.into();
        // one light for all of them: it goes to where it is wanted
        if let Some((l, color)) = self.lit.and_then(|(i, c)| Some((self.lines.get(i)?, c))) {
            let k = own(&id, window);
            let y = self.places.get(&l.key).map_or(0., Place::now);
            let y = motion::go(motion::key((k, "lit")), y, 180., Ease::InOut);
            all.push(
                div()
                    .absolute()
                    .top(u(y))
                    .left_0()
                    .w_full()
                    .h(u(l.high))
                    .rounded(u(15.))
                    .bg(color)
                    .into_any_element(),
            )
        }
        for g in self.gone.iter().filter(|g| seen(g.y, g.line.high)) {
            let away = motion::after(g.at, 0., 180., Ease::In);
            all.push(
                place(g.line.key, g.y, g.line.high)
                    .left(u(if self.aside == 0. { 0. } else { -40. * away }))
                    .opacity(1. - motion::after(g.at, 0., 150., Ease::Out))
                    .child(line(&g.line, window))
                    .into_any_element(),
            )
        }
        for l in &self.lines {
            let Some(p) = self.places.get(&l.key) else {
                continue;
            };
            // one that only passes by is not made
            if !seen(p.to, l.high) && !seen(p.from, l.high) {
                continue;
            }
            let mut it = place(l.key, p.now(), l.high);
            if let Some(at) = p.born {
                let come = motion::after(at, 0., 320., Ease::Quint);
                it = it.left(u(-self.aside * (1. - come))).opacity(motion::after(
                    at,
                    0.,
                    220.,
                    Ease::Out,
                ))
            }
            all.push(it.child(line(l, window)).into_any_element())
        }
        let body = div().w_full().relative().h(u(self.high)).children(all);
        scroller(id, &self.roll, color, body, window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn lines(keys: &[u64]) -> Vec<Line<()>> {
        let line = |k: &u64| Line {
            key: *k,
            high: 40.,
            what: (),
        };
        keys.iter().map(line).collect()
    }
    #[test]
    fn a_line_that_runs_to_the_top_moves_the_others() {
        let mut f = Flow::new(2., 24.);
        f.set(lines(&[1, 2, 3]));
        assert_eq!(f.high(), 124.);
        assert!(
            f.places
                .values()
                .all(|p| p.born.is_none() && p.moved.is_none())
        );
        f.set(lines(&[3, 1, 4]));
        assert_eq!((f.places[&3].from, f.places[&3].to), (84., 0.));
        assert!(f.places[&4].born.is_some() && f.places[&1].moved.is_some());
        assert_eq!(f.gone.len(), 1);
        // it has come back before it was gone
        f.set(lines(&[2, 3]));
        assert!(f.gone.iter().all(|g| g.line.key != 2));
    }
}
