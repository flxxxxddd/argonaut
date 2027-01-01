//! The way the files have gone in a chat, as a film: which scenes it has, how long each takes, and how the lines of a
//! file stand at any moment. All of it is a function of the moment, so one can go through it in both directions and stop
//! anywhere.
use std::{collections::HashMap, ops::Range, sync::Arc};

use argonaut_protocol::{Asked, Film, Frame, Shot, Text, Turn, WentBack};

use crate::diff::{Diff, Kind, Row};

/// A film is made faster until it takes no longer than that, in seconds.
const LONG: f32 = 100.;
pub const SPEEDS: [f32; 5] = [1., 2., 4., 8., 16.];
/// So many scenes ahead are loaded.
const AHEAD: usize = 4;

/// One file in one step, or a command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub shot: usize,
    pub file: Option<usize>,
    /// when it begins, and how long it takes, in seconds
    pub from: f32,
    pub long: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Reel {
    pub chat: Text,
    /// the engine has told what is in it
    pub came: bool,
    pub shots: Vec<Shot>,
    pub asks: Vec<Asked>,
    pub scenes: Vec<Scene>,
    pub long: f32,
    /// nothing while it is on its way
    takes: HashMap<Text, Option<Arc<Take>>>,
    /// what going back to some moment would do, or has done
    pub back: Option<Arc<WentBack>>,
}

fn typed(lines: u64, each: f32, most: f32) -> f32 {
    (lines as f32 * each).min(most)
}
fn scenes(shots: &[Shot]) -> Vec<Scene> {
    let mut out = vec![];
    let mut from = 0.;
    let mut add = |shot: usize, file: Option<usize>, long: f32| {
        out.push(Scene {
            shot,
            file,
            from,
            long,
        });
        from += long
    };
    for (i, s) in shots.iter().enumerate() {
        if !s.command.is_empty() {
            let letters = (s.command.chars().count() as f32 / 60.).min(1.);
            add(
                i,
                None,
                1.3 + letters + typed(s.output.lines().count() as u64, 0.05, 0.6),
            )
        }
        // many at once are not looked at one by one
        let hurry = (4. / s.files.len().max(1) as f32).clamp(0.12, 1.);
        for (n, f) in s.files.iter().enumerate() {
            let long = 1.4 + typed(f.removed, 0.1, 0.9) + typed(f.added, 0.1, 3.);
            add(i, Some(n), long * hurry)
        }
    }
    out
}

impl Reel {
    pub fn new(chat: Text) -> Self {
        Self {
            chat,
            ..Default::default()
        }
    }
    /// What the engine has said about it.
    pub fn take(&mut self, f: &Film) {
        if let Some(shots) = &f.shots {
            self.came = true;
            self.shots = shots.clone();
            self.asks = f.asks.clone();
            self.scenes = scenes(shots);
            self.long = self.scenes.last().map_or(0., |s| s.from + s.long)
        }
        for f in &f.frames {
            self.takes
                .insert(f.id.clone(), Some(Arc::new(Take::new(f))));
        }
        if let Some(b) = &f.back {
            self.back = Some(Arc::new(b.clone()))
        }
    }
    /// How fast it goes at first.
    pub fn pace(&self) -> f32 {
        let fits = SPEEDS.into_iter().find(|s| self.long / s <= LONG);
        fits.unwrap_or(SPEEDS[SPEEDS.len() - 1])
    }
    /// The scene at a moment, and how much of it is over, from 0 to 1.
    pub fn at(&self, t: f32) -> Option<(usize, f32)> {
        let n = self.scenes.partition_point(|s| s.from <= t).max(1) - 1;
        let s = self.scenes.get(n)?;
        Some((n, ((t - s.from) / s.long).clamp(0., 1.)))
    }
    pub fn turn(&self, scene: usize) -> Option<&Turn> {
        let s = self.scenes.get(scene)?;
        self.shots[s.shot].files.get(s.file?)
    }
    pub fn seen(&self, scene: usize) -> Option<&Arc<Take>> {
        self.takes.get(&self.turn(scene)?.id)?.as_ref()
    }
    /// From where to where a step goes.
    pub fn span(&self, shot: usize) -> Range<f32> {
        let mut all = self.scenes.iter().filter(|s| s.shot == shot);
        let first = all.next().map_or(0.0..0.0, |s| s.from..s.from + s.long);
        all.fold(first, |r, s| r.start..s.from + s.long)
    }
    /// So many steps are done at this moment. One counts from its middle on.
    pub fn done(&self, t: f32) -> usize {
        let Some((n, _)) = self.at(t) else { return 0 };
        let shot = self.scenes[n].shot;
        let span = self.span(shot);
        shot + (t >= (span.start + span.end) / 2.) as usize
    }
    /// Where one comes to with a step forward or back: the end of a step, when everything in it has happened.
    pub fn step(&self, t: f32, by: i32) -> f32 {
        let mut ends = (0..self.shots.len())
            .map(|i| self.end_of(i))
            .filter(|e| *e > 0.);
        match by > 0 {
            true => ends.find(|e| *e > t + 0.02).unwrap_or(self.long),
            false => ends.take_while(|e| *e < t - 0.02).last().unwrap_or(0.),
        }
    }
    /// Where a step is to be seen with all that it has done.
    pub fn end_of(&self, shot: usize) -> f32 {
        let last = self.scenes.iter().rfind(|s| s.shot == shot);
        last.map_or(0., |s| s.from + s.long * (REST + 1.) / 2.)
    }
    /// The question that is worked on at a moment, by its number.
    pub fn ask(&self, t: f32) -> Option<usize> {
        let (n, _) = self.at(t)?;
        self.asked(self.scenes[n].shot)
    }
    /// The question that a step belongs to.
    pub fn asked(&self, shot: usize) -> Option<usize> {
        let at = self.shots.get(shot)?.at;
        self.asks.iter().rposition(|a| a.at <= at)
    }
    /// The first step of an answer that there is a scene of.
    pub fn of(&self, message: &str) -> Option<usize> {
        // what was done by hand belongs to none
        let is = |s: &Scene| !message.is_empty() && &*self.shots[s.shot].message == message;
        self.scenes.iter().find(|s| is(s)).map(|s| s.shot)
    }
    /// The next moment of a file, or the first one when there is no other.
    pub fn next_of(&self, path: &str, t: f32) -> Option<f32> {
        let is = |i: &usize| self.turn(*i).is_some_and(|f| &*f.path == path);
        let all = (0..self.scenes.len()).filter(is);
        let mut all = all.map(|i| {
            let s = self.scenes[i];
            s.from + s.long * REST
        });
        let first = all.clone().next();
        all.find(|e| *e > t + 0.02).or(first)
    }
    /// What has to be there soon and was not asked for yet.
    fn near(&self, t: f32) -> impl Iterator<Item = &Text> {
        let n = self.at(t).map_or(0, |(n, _)| n);
        let near = n.saturating_sub(1)..(n + AHEAD + 1).min(self.scenes.len());
        let ids = near.filter_map(|i| self.turn(i)).map(|f| &f.id);
        ids.filter(|id| !self.takes.contains_key(*id))
    }
    pub fn lacks(&self, t: f32) -> bool {
        self.near(t).next().is_some()
    }
    pub fn wants(&mut self, t: f32) -> Vec<Text> {
        let ids: Vec<Text> = self.near(t).cloned().collect();
        for id in &ids {
            self.takes.insert(id.clone(), None);
        }
        ids
    }
    /// The engine has gone and come back: what was on its way is not any more.
    pub fn lost(&mut self) {
        self.takes.retain(|_, t| t.is_some())
    }
    /// Every file with what it is at a moment, in the order of their names.
    pub fn files(&self, t: f32) -> Vec<Stands> {
        let now = self.at(t).map(|(n, _)| n);
        let mut all: HashMap<&Text, Stands> = HashMap::new();
        for (i, s) in self.scenes.iter().enumerate() {
            let Some(f) = self.turn(i) else { continue };
            let over = t >= s.from + s.long * REST;
            let e = all.entry(&f.path).or_insert_with(|| Stands {
                path: f.path.clone(),
                there: &*f.state != "new",
                touched: false,
                added: 0,
                removed: 0,
                now: false,
            });
            e.now |= now == Some(i);
            if over {
                e.touched = true;
                e.there = &*f.state != "gone";
                e.added += f.added;
                e.removed += f.removed
            }
        }
        let mut all: Vec<_> = all.into_values().collect();
        all.sort_by(|a, b| a.path.cmp(&b.path));
        all
    }
}
/// How a file stands at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Stands {
    pub path: Text,
    pub there: bool,
    /// something has happened to it until now
    pub touched: bool,
    pub added: u64,
    pub removed: u64,
    /// it is what one looks at
    pub now: bool,
}
/// From here on everything in a scene has happened, and one sees what it has come to.
const REST: f32 = 0.86;

// ── one file ──
/// Before the first line changes one sees what was there.
const BEFORE: f32 = 0.14;
/// Places that are nearer to each other than that are looked at together.
const NEAR: usize = 10;
/// The way from one place to the next, as a part of its time.
const WAY: f32 = 0.28;

/// A place in which lines go and come.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    rows: Range<usize>,
    /// the letters before each of the new lines, and after all of them
    letters: Vec<usize>,
    olds: usize,
}
#[derive(Clone, Debug, PartialEq)]
struct Stop {
    places: Range<usize>,
    /// when one comes there and when all is done there, both as parts of the scene
    from: f32,
    to: f32,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Take {
    pub diff: Diff,
    pub binary: bool,
    pub problem: Text,
    places: Vec<Place>,
    stops: Vec<Stop>,
}
/// A line as it stands at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stood {
    /// of the diff
    pub row: usize,
    /// how far from the top of what is seen, and how high, in lines
    pub y: f32,
    pub high: f32,
    /// how far from the top of the file
    pub place: f32,
    /// so much of it is written already, from 0 to 1
    pub shown: f32,
    /// how much it is marked as one that goes or has come
    pub mark: f32,
    /// it is being written
    pub writes: bool,
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// Which part of the way from `a` to `b` is done at `t`.
fn part(t: f32, a: f32, b: f32) -> f32 {
    ((t - a) / (b - a).max(1e-4)).clamp(0., 1.)
}

impl Place {
    fn news(&self) -> Range<usize> {
        self.rows.start + self.olds..self.rows.end
    }
    fn weight(&self) -> f32 {
        1. + (self.rows.len().min(14)) as f32 * 0.25
    }
    /// How high a row of it is, how much of it is written, and how much it is marked, when `q` of its time is over.
    fn row(&self, row: usize, q: f32) -> (f32, f32, f32) {
        if row < self.rows.start + self.olds {
            let high = 1. - smooth(part(q, 0.2, 0.45));
            return (high, 1., part(q, 0., 0.12));
        }
        let i = row - self.rows.start - self.olds;
        let all = *self.letters.last().unwrap_or(&0) as f32;
        let begins = if self.olds > 0 { 0.3 } else { 0.04 };
        let now = part(q, begins, 0.94) * all;
        let (from, to) = (self.letters[i] as f32, self.letters[i + 1] as f32);
        // it makes room for itself just before the first letter
        let lead = (all * 0.06).clamp(1., 60.);
        let high = smooth(part(now, from - lead, from));
        let high = if q <= begins { 0. } else { high };
        (high, part(now, from, to), 1.)
    }
    /// The row that is being written.
    fn pen(&self, q: f32) -> usize {
        let news = self.news();
        news.clone()
            .rev()
            .find(|r| self.row(*r, q).1 > 0.)
            .unwrap_or(self.rows.start)
    }
}
impl Take {
    pub fn new(f: &Frame) -> Self {
        let diff = Diff::read(&f.diff);
        let kind = |i: usize| diff.line(i).map(|l| l.kind);
        let mut places = vec![];
        let mut i = 0;
        while i < diff.rows.len() {
            if matches!(kind(i), None | Some(Kind::Same)) {
                i += 1;
                continue;
            }
            let run = |from: usize, k: Kind| {
                (from..diff.rows.len())
                    .take_while(|i| kind(*i) == Some(k))
                    .count()
            };
            let olds = run(i, Kind::Old);
            let news = run(i + olds, Kind::New);
            let mut letters = vec![0];
            for n in i + olds..i + olds + news {
                let long = diff
                    .line(n)
                    .map_or(0, |l| l.text.trim_start().chars().count());
                // an empty line takes its time as well, and a long one not for ever
                letters.push(letters.last().unwrap() + long.min(160) + 4)
            }
            places.push(Place {
                rows: i..i + olds + news,
                letters,
                olds,
            });
            i += olds + news
        }
        let mut stops: Vec<Stop> = vec![];
        for (n, p) in places.iter().enumerate() {
            match stops.last_mut() {
                Some(s) if p.rows.start - places[s.places.end - 1].rows.end < NEAR => {
                    s.places.end = n + 1
                }
                _ => stops.push(Stop {
                    places: n..n + 1,
                    from: 0.,
                    to: 0.,
                }),
            }
        }
        let weight = |s: &Stop| {
            places[s.places.clone()]
                .iter()
                .map(Place::weight)
                .sum::<f32>()
        };
        let all: f32 = stops.iter().map(weight).sum();
        let mut at = BEFORE;
        for s in &mut stops {
            s.from = at;
            at += weight(s) / all * (REST - BEFORE);
            s.to = at
        }
        Self {
            diff,
            binary: f.binary,
            problem: f.problem.clone(),
            places,
            stops,
        }
    }
    /// Nothing of it can be drawn line by line.
    pub fn blank(&self) -> bool {
        self.binary || !self.problem.is_empty() || self.places.is_empty()
    }
    /// How much of its own time a place has had.
    fn part_of(&self, place: usize, t: f32) -> f32 {
        let Some((i, s)) = self
            .stops
            .iter()
            .enumerate()
            .find(|(_, s)| s.places.contains(&place))
        else {
            return 0.;
        };
        let way = if i == 0 { 0. } else { WAY };
        let from = s.from + (s.to - s.from) * way;
        // one after the other, and the next one begins a little before the last is done
        let n = s.places.len() as f32;
        let each = (s.to - from) / (n * 0.8 + 0.2);
        let from = from + (place - s.places.start) as f32 * each * 0.8;
        part(t, from, from + each)
    }
    /// Where the eye is, in lines from the top of the file. `room` is how many lines there is place for.
    fn eye(&self, tops: &[f32], t: f32, room: f32, from: Option<f32>) -> f32 {
        let place = |p: usize| {
            let (place, top) = (&self.places[p], tops[p]);
            let q = self.part_of(p, t);
            let high = |r: Range<usize>| r.map(|r| place.row(r, q).0).sum::<f32>();
            let all = high(place.rows.clone());
            match all > room * 0.7 {
                // along with the pen
                true => top + high(place.rows.start..place.pen(q)),
                false => top + all / 2.,
            }
        };
        let of = |s: &Stop| {
            // the last of its places that has begun
            let begun = s.places.clone().rev().find(|p| self.part_of(*p, t) > 0.);
            let all = (place(s.places.start), place(s.places.end - 1));
            match (all.1 - all.0).abs() < room * 0.6 {
                true => (all.0 + all.1) / 2.,
                false => place(begun.unwrap_or(s.places.start)),
            }
        };
        let i = self.stops.iter().rposition(|s| s.from <= t).unwrap_or(0);
        let Some(s) = self.stops.get(i) else {
            return 0.;
        };
        let before = match i.checked_sub(1).map(|i| &self.stops[i]) {
            Some(b) => of(b),
            None => from.unwrap_or_else(|| of(s)),
        };
        let way = match i {
            0 => smooth(part(t, 0., BEFORE)),
            _ => smooth(part(t, s.from, s.from + (s.to - s.from) * WAY)),
        };
        before + (of(s) - before) * way
    }
    /// The lines that are in sight at a moment, where `room` of them have place. Something lies over the last `foot` of
    /// them, and what one looks at is above it. `from` is the line that one has looked at before, by its number.
    pub fn at(&self, t: f32, room: f32, foot: f32, from: Option<u32>) -> Vec<Stood> {
        // how far down each place begins
        let mut tops = Vec::with_capacity(self.places.len());
        let (mut y, mut row) = (0., 0);
        for (n, p) in self.places.iter().enumerate() {
            y += (p.rows.start - row) as f32;
            tops.push(y);
            let q = self.part_of(n, t);
            y += p.rows.clone().map(|r| p.row(r, q).0).sum::<f32>();
            row = p.rows.end
        }
        let all = y + (self.diff.rows.len() - row) as f32;
        let from = from.and_then(|n| self.diff.rows.iter().position(|r| is_old(r, n)));
        let clear = (room - foot).max(1.);
        let eye = self.eye(&tops, t, clear, from.map(|r| r as f32));
        let top = (eye - clear / 2.).min(all + 1. - clear).max(0.);
        let mut out = vec![];
        let (mut y, mut row) = (-top, 0);
        let same = |rows: Range<usize>, y: f32, out: &mut Vec<Stood>| {
            let skip = (-y).floor().max(0.) as usize;
            for r in rows.clone().skip(skip) {
                let y = y + (r - rows.start) as f32;
                if y >= room {
                    break;
                }
                out.push(Stood {
                    row: r,
                    y,
                    high: 1.,
                    place: y + top,
                    shown: 1.,
                    mark: 0.,
                    writes: false,
                })
            }
        };
        for (n, p) in self.places.iter().enumerate() {
            same(row..p.rows.start, y, &mut out);
            y += (p.rows.start - row) as f32;
            if y >= room {
                return out;
            }
            let q = self.part_of(n, t);
            let pen = p.pen(q);
            for r in p.rows.clone() {
                let (high, shown, mark) = p.row(r, q);
                if high > 0.01 && y + high > 0. && y < room {
                    out.push(Stood {
                        row: r,
                        y,
                        high,
                        place: y + top,
                        shown,
                        mark,
                        writes: r == pen && r >= p.news().start && q < 0.96,
                    })
                }
                y += high
            }
            row = p.rows.end
        }
        same(row..self.diff.rows.len(), y, &mut out);
        out
    }
    /// The line that one looks at in the end, by its number then.
    pub fn leaves(&self) -> Option<u32> {
        let last = self.places.last()?;
        let near = (0..last.rows.end).rev();
        let mut near = near.filter_map(|r| self.diff.line(r));
        near.find(|l| l.new > 0).map(|l| l.new)
    }
}
fn is_old(r: &Row, n: u32) -> bool {
    matches!(r, Row::Line(l) if l.old == n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(id: &str, path: &str, state: &str, added: u64, removed: u64) -> Turn {
        Turn {
            id: id.into(),
            path: path.into(),
            state: state.into(),
            added,
            removed,
        }
    }
    fn reel() -> Reel {
        let mut r = Reel::new("c".into());
        let shot = |id: &str, at: u64, message: &str, files: Vec<Turn>| Shot {
            id: id.into(),
            at,
            message: message.into(),
            files,
            ..Default::default()
        };
        let mut command = shot("2", 30, "m1", vec![turn("2a", "b.rs", "new", 4, 0)]);
        command.command = "cargo fmt".into();
        r.take(&Film {
            shots: Some(vec![
                shot("1", 20, "m1", vec![turn("1", "a.rs", "changed", 2, 1)]),
                command,
                shot("3", 90, "m2", vec![turn("3", "b.rs", "gone", 0, 4)]),
            ]),
            asks: [(10, "first"), (80, "second")]
                .map(|(at, text)| Asked {
                    at,
                    text: text.into(),
                    message: "".into(),
                })
                .into(),
            ..Default::default()
        });
        r
    }
    #[test]
    fn a_film_has_a_scene_for_each_file_and_each_command() {
        let r = reel();
        let all: Vec<_> = r.scenes.iter().map(|s| (s.shot, s.file)).collect();
        assert_eq!(all, [(0, Some(0)), (1, None), (1, Some(0)), (2, Some(0))]);
        assert_eq!(r.at(-1.).unwrap(), (0, 0.));
        assert_eq!(r.at(r.long + 5.).unwrap(), (3, 1.));
        assert_eq!(r.pace(), 1.);
        // the questions are told apart by the time
        assert_eq!((r.ask(0.), r.ask(r.long)), (Some(0), Some(1)));
        assert_eq!((r.of("m2"), r.of("m9")), (Some(2), None));
        assert!(Reel::default().at(0.).is_none());
        let mut r = r;
        r.shots[1].message = "".into();
        assert_eq!(r.of(""), None);
    }
    #[test]
    fn steps_lead_from_end_to_end() {
        let r = reel();
        let mut t = 0.;
        let mut done = vec![r.done(t)];
        for _ in 0..3 {
            t = r.step(t, 1);
            done.push(r.done(t))
        }
        assert_eq!(done, [0, 1, 2, 3]);
        assert_eq!(r.step(t, 1), r.long);
        for _ in 0..3 {
            t = r.step(t, -1)
        }
        assert_eq!(t, 0.);
    }
    #[test]
    fn files_stand_as_they_were() {
        let r = reel();
        let of = |t: f32| -> Vec<(String, bool, u64)> {
            let all = r.files(t).into_iter();
            all.map(|f| (f.path.to_string(), f.there, f.added))
                .collect()
        };
        let pair = |a: (&str, bool, u64), b: (&str, bool, u64)| {
            vec![(a.0.to_owned(), a.1, a.2), (b.0.to_owned(), b.1, b.2)]
        };
        assert_eq!(of(0.), pair(("a.rs", true, 0), ("b.rs", false, 0)));
        assert_eq!(of(r.end_of(1)), pair(("a.rs", true, 2), ("b.rs", true, 4)));
        assert_eq!(of(r.long), pair(("a.rs", true, 2), ("b.rs", false, 4)));
        // round and round through the moments of a file
        let first = r.next_of("b.rs", 0.).unwrap();
        let second = r.next_of("b.rs", first).unwrap();
        assert!(second > first && r.next_of("b.rs", second) == Some(first));
    }
    #[test]
    fn what_comes_soon_is_asked_for_once() {
        let mut r = reel();
        assert_eq!(r.wants(0.).len(), 3);
        assert!(r.wants(0.).is_empty());
        r.lost();
        assert_eq!(r.wants(r.long).len(), 2);
    }

    /// A file of a hundred lines in which one is another one and, far below, two are new.
    fn take() -> Take {
        let mut d = String::from("@@ -1,100 +1,102 @@\n");
        for i in 1..=100 {
            match i {
                10 => d += "-line 10\n+line ten\n",
                80 => d += " line 80\n+one more\n+and more\n",
                _ => d += &format!(" line {i}\n"),
            }
        }
        Take::new(&Frame {
            id: "1".into(),
            diff: d.into(),
            ..Default::default()
        })
    }
    fn texts(t: &Take, all: &[Stood]) -> Vec<String> {
        let line = |s: &Stood| t.diff.line(s.row).unwrap().text.to_string();
        all.iter().map(line).collect()
    }
    #[test]
    fn lines_go_and_come_and_the_eye_goes_along() {
        let t = take();
        let begin = t.at(0., 20., 0., None);
        let all = texts(&t, &begin);
        assert!(all.contains(&"line 10".into()) && !all.contains(&"line ten".into()));
        let end = t.at(1., 20., 0., None);
        let all = texts(&t, &end);
        assert!(all.contains(&"and more".into()), "{all:?}");
        assert!(!all.contains(&"line 10".into()));
        assert_eq!(t.leaves(), Some(82));
        // in between every line lies right under the one before
        for n in 0..=200 {
            let all = t.at(n as f32 / 200., 20., 0., None);
            assert!((18..=24).contains(&all.len()), "{n}: {}", all.len());
            for w in all.windows(2) {
                let gap = w[1].y - (w[0].y + w[0].high);
                assert!((-0.011..0.03).contains(&gap), "{n}: {gap}");
            }
        }
        // nothing jumps: neither the lines nor the eye
        let mut last = t.at(0., 20., 0., None)[0];
        for n in 1..=2000 {
            let now = t.at(n as f32 / 2000., 20., 0., None)[0];
            let moved = (now.row as f32 - now.y) - (last.row as f32 - last.y);
            assert!(moved.abs() < 2.5, "{n}: {moved}");
            last = now
        }
    }
    #[test]
    fn a_line_is_written_letter_by_letter() {
        let t = take();
        let writes: Vec<_> = (0..=100)
            .filter_map(|n| {
                let all = t.at(n as f32 / 100., 20., 0., None);
                all.into_iter().find(|s| s.writes)
            })
            .collect();
        assert!(writes.len() > 20);
        assert!(writes.windows(2).any(|w| w[0].shown < w[1].shown));
        assert!(
            t.at(1., 20., 0., None)
                .iter()
                .all(|s| !s.writes && s.shown == 1.)
        );
    }
    #[test]
    fn one_goes_on_from_where_one_was() {
        let t = take();
        let first = |from| t.at(0., 20., 0., from)[0].row;
        assert!(first(Some(90)) > 60);
        assert_eq!(first(None), 0);
        // a file that comes, one that goes, and one in which nothing is to be seen
        for (d, n) in [
            ("@@ -0,0 +1,2 @@\n+a\n+b\n", (0, 2)),
            ("@@ -1,2 +0,0 @@\n-a\n-b\n", (2, 0)),
        ] {
            let t = Take::new(&Frame {
                diff: d.into(),
                ..Default::default()
            });
            assert_eq!(
                (t.at(0., 9., 0., None).len(), t.at(1., 9., 0., None).len()),
                n
            );
        }
        let none = Take::new(&Frame::default());
        assert!(none.blank() && none.at(0.5, 9., 0., None).is_empty() && none.leaves().is_none());
    }
}
