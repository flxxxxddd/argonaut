//! How what is open stands: columns from the left, and in each of them one or more, from the top. It counts places and
//! sizes and knows no window.
use serde_json::{Value, json};

use crate::TalkId;

/// The least a column needs, and what stands in one of several rows.
pub const LEAST: (f32, f32) = (300., 230.);
/// So much is left of one that has no room: its head.
pub const HEAD: f32 = 42.;
/// Between two rows.
pub const GAP: f32 = 13.;

/// What can stand somewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Seat {
    Talk(TalkId),
    /// a shell of its own
    Shell(u32),
    /// what is looked at beside a chat
    Stage,
    /// what is on its way here
    Hole,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
    /// in the place of the other, which goes where this one was
    Middle,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub seat: Seat,
    pub share: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Pile {
    pub share: f32,
    pub cells: Vec<Cell>,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Grid {
    pub piles: Vec<Pile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Area {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}
/// Where one of them stands now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub seat: Seat,
    pub at: Area,
    /// column and row
    pub pile: usize,
    pub row: usize,
    /// there was room for its column
    pub seen: bool,
}
/// What can be pulled: between two columns, or between two rows of a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seam {
    pub pile: usize,
    /// nothing: the one on the right of the column
    pub row: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub long: f32,
}
#[derive(Clone, Debug, Default)]
pub struct Laid {
    pub places: Vec<Place>,
    pub seams: Vec<Seam>,
}
impl Laid {
    pub fn of(&self, seat: Seat) -> Option<&Place> {
        self.places.iter().find(|p| p.seat == seat)
    }
}

/// Shares as lengths, none under `least` while that is possible.
fn split(shares: &[f32], room: f32, least: f32) -> Vec<f32> {
    let n = shares.len();
    if least * n as f32 >= room {
        return vec![room / n as f32; n];
    }
    let mut out = vec![0f32; n];
    let mut small = vec![false; n];
    loop {
        let (left, sum) = (0..n)
            .filter(|i| !small[*i])
            .fold((room, 0.), |(l, s), i| (l, s + shares[i].max(0.01)));
        let left = left - least * small.iter().filter(|s| **s).count() as f32;
        let mut again = false;
        for i in 0..n {
            out[i] = if small[i] {
                least
            } else {
                left * shares[i].max(0.01) / sum
            };
            if !small[i] && out[i] < least {
                small[i] = true;
                again = true
            }
        }
        if !again {
            return out;
        }
    }
}
/// The same for rows. Where there is no room for all, one is whole and the others show their heads.
fn rows(shares: &[f32], room: f32, whole: usize) -> Vec<f32> {
    let n = shares.len();
    let room = room - GAP * (n - 1) as f32;
    if LEAST.1 * n as f32 <= room || n == 1 {
        return split(shares, room, LEAST.1);
    }
    let rest = (room - HEAD * (n - 1) as f32).max(HEAD);
    (0..n)
        .map(|i| if i == whole { rest } else { HEAD })
        .collect()
}

impl Grid {
    pub fn one(seat: Seat) -> Self {
        Self {
            piles: vec![Pile {
                share: 1.,
                cells: vec![Cell { seat, share: 1. }],
            }],
        }
    }
    /// From the left, and in a column from the top.
    pub fn seats(&self) -> impl Iterator<Item = Seat> + '_ {
        self.piles
            .iter()
            .flat_map(|p| p.cells.iter().map(|c| c.seat))
    }
    pub fn len(&self) -> usize {
        self.piles.iter().map(|p| p.cells.len()).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.piles.is_empty()
    }
    pub fn find(&self, seat: Seat) -> Option<(usize, usize)> {
        self.piles.iter().enumerate().find_map(|(i, p)| {
            let j = p.cells.iter().position(|c| c.seat == seat)?;
            Some((i, j))
        })
    }
    pub fn take(&mut self, seat: Seat) {
        let Some((i, j)) = self.find(seat) else {
            return;
        };
        self.piles[i].cells.remove(j);
        if self.piles[i].cells.is_empty() {
            self.piles.remove(i);
        }
    }
    /// Puts one beside another. One that stands here already moves.
    pub fn put(&mut self, seat: Seat, by: Seat, side: Side) {
        let Some((i, j)) = self.find(by) else {
            return;
        };
        if side == Side::Middle {
            let from = self.find(seat);
            self.piles[i].cells[j].seat = seat;
            if let Some((a, b)) = from {
                self.piles[a].cells[b].seat = by
            }
            return;
        }
        // beside itself is out of its column
        let alone = self.piles[i].cells.len() == 1;
        if seat == by && (alone || matches!(side, Side::Up | Side::Down)) {
            return;
        }
        let was = self.find(seat);
        let (i, j) = if seat == by {
            self.piles[i].cells.remove(j);
            (i, 0)
        } else {
            self.take(seat);
            self.find(by).expect("it is not the one that was taken")
        };
        match side {
            Side::Left | Side::Right => {
                // a new one gets as much as the others have
                let share =
                    self.piles.iter().map(|p| p.share).sum::<f32>() / self.piles.len() as f32;
                let at = i + (side == Side::Right) as usize;
                let cells = vec![Cell { seat, share: 1. }];
                self.piles.insert(at, Pile { share, cells })
            }
            _ => {
                let cells = &mut self.piles[i].cells;
                let same = was.is_some_and(|w| w.0 == i);
                let share = if same {
                    cells.iter().map(|c| c.share).sum::<f32>() / cells.len() as f32
                } else {
                    // the two have the room of the one
                    cells[j].share /= 2.;
                    cells[j].share
                };
                let at = j + (side == Side::Down) as usize;
                cells.insert(at, Cell { seat, share })
            }
        }
    }
    /// Who stands on that side.
    pub fn next(&self, seat: Seat, side: Side) -> Option<Seat> {
        let (i, j) = self.find(seat)?;
        let pile = match side {
            Side::Up => return Some(self.piles[i].cells[j.checked_sub(1)?].seat),
            Side::Down => return Some(self.piles[i].cells.get(j + 1)?.seat),
            Side::Left => &self.piles[i.checked_sub(1)?],
            Side::Right => self.piles.get(i + 1)?,
            Side::Middle => return None,
        };
        // the one at the same height
        let n = self.piles[i].cells.len();
        let at = (j as f32 + 0.5) / n as f32 * pile.cells.len() as f32;
        Some(pile.cells[(at as usize).min(pile.cells.len() - 1)].seat)
    }
    /// One step to a side: over the neighbour in a column, out of the column, or past the next column.
    pub fn shift(&mut self, seat: Seat, side: Side) {
        let Some((i, j)) = self.find(seat) else {
            return;
        };
        match side {
            Side::Up if j > 0 => self.piles[i].cells.swap(j, j - 1),
            Side::Down if j + 1 < self.piles[i].cells.len() => self.piles[i].cells.swap(j, j + 1),
            // a column of its own goes under the one beside it
            Side::Up | Side::Down if self.piles[i].cells.len() == 1 && self.piles.len() > 1 => {
                let to = if i > 0 { i - 1 } else { 1 };
                let cells = &self.piles[to].cells;
                let by = if side == Side::Up {
                    cells[0].seat
                } else {
                    cells[cells.len() - 1].seat
                };
                self.put(seat, by, side)
            }
            Side::Left | Side::Right if self.piles[i].cells.len() > 1 => self.put(seat, seat, side),
            Side::Left if i > 0 => self.piles.swap(i, i - 1),
            Side::Right if i + 1 < self.piles.len() => self.piles.swap(i, i + 1),
            _ => {}
        }
    }
    /// All the same size again, those around a seam or all columns.
    pub fn even(&mut self, seam: Option<(usize, Option<usize>)>) {
        match seam {
            Some((i, Some(_))) => {
                if let Some(p) = self.piles.get_mut(i) {
                    p.cells.iter_mut().for_each(|c| c.share = 1.)
                }
            }
            _ => self.piles.iter_mut().for_each(|p| p.share = 1.),
        }
    }
    /// A seam is pulled: the two beside it get these lengths, and together they have what they had.
    pub fn pull(&mut self, pile: usize, row: Option<usize>, one: f32, two: f32) {
        let all = (one + two).max(1.);
        let set = |a: &mut f32, b: &mut f32| {
            let sum = *a + *b;
            *a = sum * one / all;
            *b = sum * two / all
        };
        match row {
            None => {
                if let [a, b, ..] = &mut self.piles[pile..] {
                    set(&mut a.share, &mut b.share)
                }
            }
            Some(j) => {
                if let [a, b, ..] = &mut self.piles[pile].cells[j..] {
                    set(&mut a.share, &mut b.share)
                }
            }
        }
    }
    /// So many columns have room, each with `need` at least.
    pub fn fits(&self, wide: f32, need: f32) -> usize {
        ((wide / need) as usize).clamp(1, self.piles.len().max(1))
    }
    /// Where all stand. `from` is the first column that is seen, `fits` how many there are; the others wait on the left
    /// and on the right. `whole` is the one that keeps its room in a low column.
    pub fn lay(&self, wide: f32, high: f32, from: usize, fits: usize, whole: Seat) -> Laid {
        let mut out = Laid::default();
        if self.piles.is_empty() {
            return out;
        }
        let fits = fits.clamp(1, self.piles.len());
        let from = from.min(self.piles.len() - fits);
        let seen = from..from + fits;
        let shares: Vec<_> = self.piles[seen.clone()].iter().map(|p| p.share).collect();
        // the lines between them stand on whole dots
        let mut widths = split(&shares, wide, LEAST.0);
        let mut at = 0.;
        for w in &mut widths {
            let to = (at + *w).round();
            *w = to - at;
            at = to
        }
        let each = wide / fits as f32;
        let front = self.find(whole);
        let mut x = 0.;
        for (i, p) in self.piles.iter().enumerate() {
            let in_sight = seen.contains(&i);
            let (left, w) = if in_sight {
                let w = widths[i - from];
                x += w;
                (x - w, w)
            } else if i < from {
                ((i as f32 - from as f32) * each, each)
            } else {
                (wide + (i - seen.end) as f32 * each, each)
            };
            let shares: Vec<_> = p.cells.iter().map(|c| c.share).collect();
            let whole = front.filter(|f| f.0 == i).map_or(0, |f| f.1);
            let heights = rows(&shares, high, whole);
            let mut y = 0.;
            for (j, c) in p.cells.iter().enumerate() {
                let h = heights[j];
                out.places.push(Place {
                    seat: c.seat,
                    at: Area { x: left, y, w, h },
                    pile: i,
                    row: j,
                    seen: in_sight,
                });
                y += h;
                let more = j + 1 < p.cells.len();
                if in_sight && more && heights.iter().all(|h| *h >= LEAST.1 - 0.5) {
                    out.seams.push(Seam {
                        pile: i,
                        row: Some(j),
                        x: left,
                        y: y + GAP / 2.,
                        long: w,
                    })
                }
                y += GAP
            }
            if in_sight && i + 1 < seen.end {
                out.seams.push(Seam {
                    pile: i,
                    row: None,
                    x: left + w,
                    y: 0.,
                    long: high,
                })
            }
        }
        out
    }
    /// What a thing that is held over this point would be put beside.
    pub fn under(&self, laid: &Laid, seat: Seat, x: f32, y: f32) -> Option<(Seat, Side)> {
        let p = laid.places.iter().find(|p| {
            let gap = Area {
                h: p.at.h + GAP,
                ..p.at
            };
            p.seen && gap.has(x, y)
        })?;
        let (u, v) = ((x - p.at.x) / p.at.w, (y - p.at.y) / p.at.h.max(1.));
        let low = p.at.h < LEAST.1 * 1.9;
        // how far it is to each edge, as a part of the whole
        let mut near = [
            (u, Side::Left),
            (1. - u, Side::Right),
            (v, Side::Up),
            (1. - v, Side::Down),
        ];
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let side = near
            .into_iter()
            .find(|(_, s)| !low || matches!(s, Side::Left | Side::Right))
            .filter(|n| n.0 < 0.3)
            .map_or(Side::Middle, |n| n.1);
        let own = p.seat == seat;
        if own {
            let alone = self.piles[p.pile].cells.len() == 1;
            return matches!(side, Side::Left | Side::Right)
                .then_some((p.seat, side))
                .filter(|_| !alone);
        }
        Some((p.seat, side))
    }

    /// As numbers, in the order of [`Grid::seats`].
    pub fn sizes(&self) -> Value {
        let round = |n: f32| (n * 1000.).round() / 1000.;
        self.piles
            .iter()
            .map(|p| {
                json!([
                    round(p.share),
                    p.cells.iter().map(|c| round(c.share)).collect::<Vec<_>>()
                ])
            })
            .collect()
    }
    /// The same ones in this order, as they stood before. Nothing changes when it is not about them.
    pub fn resize(&mut self, was: &Value, all: &[Seat]) {
        let mut seats = all.iter();
        let fine = |v: &Value| {
            v.as_f64()
                .map(|n| n as f32)
                .filter(|n| *n > 0. && *n < 1000.)
        };
        let mut piles = vec![];
        for p in was.as_array().into_iter().flatten() {
            let (Some(share), Some(cells)) = (fine(&p[0]), p[1].as_array()) else {
                return;
            };
            let mut pile = Pile {
                share,
                cells: vec![],
            };
            for c in cells {
                let (Some(share), Some(seat)) = (fine(c), seats.next()) else {
                    return;
                };
                pile.cells.push(Cell { seat: *seat, share })
            }
            if !pile.cells.is_empty() {
                piles.push(pile)
            }
        }
        if seats.next().is_none() && !piles.is_empty() {
            self.piles = piles
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn t(n: u32) -> Seat {
        Seat::Shell(n)
    }
    /// `1 | 2/3` is how it is written down.
    fn said(g: &Grid) -> String {
        g.piles
            .iter()
            .map(|p| {
                p.cells
                    .iter()
                    .map(|c| match c.seat {
                        Seat::Shell(n) => n.to_string(),
                        _ => "-".into(),
                    })
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }
    fn three() -> Grid {
        let mut g = Grid::one(t(1));
        g.put(t(2), t(1), Side::Right);
        g.put(t(3), t(2), Side::Right);
        g
    }
    #[test]
    fn one_goes_beside_over_and_under() {
        let mut g = three();
        assert_eq!(said(&g), "1 | 2 | 3");
        g.put(t(1), t(3), Side::Down);
        assert_eq!(said(&g), "2 | 3/1");
        g.put(t(2), t(3), Side::Up);
        assert_eq!(said(&g), "2/3/1");
        g.put(t(3), t(3), Side::Right);
        assert_eq!(said(&g), "2/1 | 3");
        g.put(t(3), t(2), Side::Middle);
        assert_eq!(said(&g), "3/1 | 2");
        // beside itself it stays
        let was = g.clone();
        g.put(t(2), t(2), Side::Left);
        g.put(t(3), t(3), Side::Down);
        assert_eq!(g, was);
        g.take(t(2));
        g.take(t(3));
        assert_eq!(said(&g), "1");
    }
    #[test]
    fn a_step_of_the_keys_goes_everywhere_and_back() {
        let mut g = three();
        g.shift(t(1), Side::Right);
        assert_eq!(said(&g), "2 | 1 | 3");
        g.shift(t(1), Side::Down);
        assert_eq!(said(&g), "2/1 | 3");
        g.shift(t(1), Side::Up);
        assert_eq!(said(&g), "1/2 | 3");
        g.shift(t(1), Side::Left);
        assert_eq!(said(&g), "1 | 2 | 3");
        g.shift(t(1), Side::Left);
        assert_eq!(said(&g), "1 | 2 | 3");
        g.put(t(3), t(2), Side::Down);
        assert_eq!(g.next(t(1), Side::Right), Some(t(3)));
        assert_eq!(g.next(t(3), Side::Left), Some(t(1)));
        assert_eq!(g.next(t(3), Side::Up), Some(t(2)));
        assert_eq!(g.next(t(3), Side::Down), None);
    }
    #[test]
    fn all_of_the_room_is_given_out_and_nobody_gets_too_little() {
        let mut g = three();
        g.put(t(4), t(2), Side::Down);
        g.pull(0, None, 100., 900.);
        g.pull(1, Some(0), 600., 100.);
        for (wide, high) in [(1500., 900.), (1210., 480.), (931., 700.)] {
            let fits = g.fits(wide, 300.);
            let l = g.lay(wide, high, 0, fits, t(1));
            let in_sight: Vec<_> = l.places.iter().filter(|p| p.seen).collect();
            let top: f32 = in_sight.iter().filter(|p| p.row == 0).map(|p| p.at.w).sum();
            assert!((top - wide).abs() < 1., "{wide}: {top}");
            for p in &in_sight {
                assert!(p.at.w >= LEAST.0 - 1., "{p:?}");
                assert!(p.at.h >= LEAST.1 - 1. || high < 2. * LEAST.1 + GAP, "{p:?}");
                assert!(p.at.y + p.at.h <= high + 0.1, "{p:?}")
            }
        }
        // a low one shows one of them, and the heads of the others
        let l = g.lay(1500., 400., 0, 3, t(4));
        assert_eq!(l.of(t(2)).unwrap().at.h, HEAD);
        assert!(l.of(t(4)).unwrap().at.h > 300.);
        assert!(l.seams.iter().all(|s| s.row.is_none()))
    }
    #[test]
    fn what_has_no_room_waits_beside() {
        let g = three();
        let l = g.lay(800., 600., 1, 2, t(2));
        let at = |n| l.of(t(n)).unwrap();
        assert!(!at(1).seen && at(1).at.x + at(1).at.w <= 0.);
        assert_eq!((at(2).at.x, at(3).at.x), (0., 400.));
        assert_eq!(l.seams.len(), 1)
    }
    #[test]
    fn a_thing_that_is_held_knows_its_place() {
        let mut g = three();
        g.put(t(4), t(1), Side::Down);
        let l = g.lay(1500., 1000., 0, 3, t(1));
        let over = |s, x, y| g.under(&l, t(s), x, y);
        assert_eq!(over(3, 510., 500.), Some((t(2), Side::Left)));
        assert_eq!(over(3, 750., 980.), Some((t(2), Side::Down)));
        assert_eq!(over(3, 750., 500.), Some((t(2), Side::Middle)));
        // over itself there is nothing, but one of two can go beside the other
        assert_eq!(over(3, 1250., 990.), None);
        assert_eq!(over(1, 490., 200.), Some((t(1), Side::Right)));
        assert_eq!(over(1, 250., 200.), None);
        assert_eq!(over(1, 1600., 200.), None)
    }
    #[test]
    fn sizes_come_back() {
        let mut g = three();
        g.put(t(3), t(2), Side::Down);
        g.pull(0, None, 300., 700.);
        let kept = g.sizes();
        let mut new = three();
        let all: Vec<_> = new.seats().collect();
        new.resize(&kept, &all);
        assert_eq!(said(&new), "1 | 2/3");
        assert_eq!(new.sizes(), kept);
        for bad in [
            json!(null),
            json!([[1, [1]]]),
            json!([[1, [1, 1, 1, 1]]]),
            json!([[-1, [1, 1, 1]]]),
        ] {
            new.resize(&bad, &all);
            assert_eq!(new.sizes(), kept, "{bad}")
        }
    }
}
