//! The strip under the picture: every scene has its bar there, the questions stand over them, and the hand takes one to
//! any moment.
use std::ops::Range;

use argonaut_client::{film::Reel, words::one_line};
use argonaut_ui::{
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::{Film, ink, k, parted};
use crate::usage::draw::{Tip, plot};

/// How high the bars are at most, with the place for the head over them.
const HIGH: f32 = 66.;
const HEAD: f32 = 8.;
/// A question that has less room than that is not named.
const NAMED: f32 = 64.;

/// What belongs to each of the questions, and from where to where that goes.
pub(super) fn parts(r: &Reel) -> Vec<(Option<usize>, Range<f32>)> {
    let mut out: Vec<(Option<usize>, Range<f32>)> = vec![];
    for s in &r.scenes {
        let ask = r.asked(s.shot);
        let end = s.from + s.long;
        match out.last_mut() {
            Some(p) if p.0 == ask => p.1.end = end,
            _ => out.push((ask, s.from..end)),
        }
    }
    out
}
/// `1:05`
fn minutes(s: f32) -> String {
    let s = s.round().max(0.) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}
/// How high the bar of so many lines is, from 0 to 1. Ten lines and two hundred are to be told apart, and one is seen.
fn height(lines: u64) -> f32 {
    ((lines as f32 + 1.).ln() / 300f32.ln()).clamp(0.14, 1.)
}

impl Film {
    fn part_at(&self, x: Pixels) -> Option<f32> {
        let b = self.spots.borrow().get("strip").copied()?;
        let wide = f32::from(b.size.width).max(1.);
        Some((f32::from(x - b.left()) / wide).clamp(0., 1.))
    }
    fn take(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus.clone(), cx);
        let Some(part) = self.part_at(e.position.x).filter(|_| self.reel.long > 0.) else {
            return;
        };
        self.held = Some(std::mem::take(&mut self.plays));
        self.set(part * self.reel.long, cx)
    }
    /// The hand may leave the strip while it draws.
    pub(super) fn drawn(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.held.is_none() {
            return;
        }
        if e.pressed_button != Some(MouseButton::Left) {
            return self.release(cx);
        }
        if let Some(part) = self.part_at(e.position.x) {
            self.over = Some(part);
            self.set(part * self.reel.long, cx)
        }
    }
    pub(super) fn let_go(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.release(cx)
    }
    fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(played) = self.held.take() {
            self.plays = played && !self.ends();
            self.since = motion::now();
            cx.notify()
        }
    }

    pub(super) fn strip(
        &mut self,
        wide: f32,
        slim: bool,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // the card has some air at its sides
        let room = wide - 36.;
        col()
            .w_full()
            .rounded(u(l.round(20.)))
            .bg(l.card)
            .border_1()
            .border_color(l.line)
            .px(u(18.))
            .pt(u(12.))
            .pb(u(12.))
            .child(self.names(room, l, cx))
            .child(
                div()
                    .id("draws")
                    .w_full()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::take))
                    .child(self.bars(room, l, cx)),
            )
            .child(self.acts(slim, l, cx))
    }
    /// The questions over their bars. One goes to where its answer begins.
    fn names(&self, room: f32, l: &Look, cx: &mut Context<Self>) -> Div {
        let r = &self.reel;
        let long = r.long.max(1e-3);
        let now = r.ask(self.t);
        let all = parts(r).into_iter().enumerate().filter_map(|(i, (n, p))| {
            let (x, w) = (p.start / long * room, (p.end - p.start) / long * room);
            let text = one_line(&r.asks.get(n?)?.text);
            let here = n == now;
            let dye = motion::dye(
                key((cx.entity_id(), "ask", i)),
                if here { l.fg } else { l.muted },
                200.,
            );
            let start = p.start;
            (w >= NAMED).then(|| {
                div()
                    .id(("ask", i))
                    .absolute()
                    .left(u(x))
                    .w(u(w - 10.))
                    .h_full()
                    .cursor_pointer()
                    .hover(|d| d.opacity(0.75))
                    .child(said(text).text_size(u(12.)).text_color(dye))
                    .on_click(cx.listener(move |f, _, w, cx| {
                        w.focus(&f.focus.clone(), cx);
                        f.to(start, cx)
                    }))
            })
        });
        div()
            .relative()
            .w_full()
            .h(u(20.))
            .overflow_hidden()
            .children(all)
    }
    fn bars(&self, room: f32, l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        struct Bar {
            x: f32,
            w: f32,
            high: f32,
            ink: Hsla,
        }
        let r = self.reel.clone();
        let long = r.long.max(1e-3);
        let here = self.t / long * room;
        let now = r.at(self.t).map(|(n, _)| n);
        let over = self.over.map(|p| p * room);
        let meant = self.over.and_then(|p| r.at(p * r.long));
        let meant = meant.map(|(n, _)| n).filter(|_| self.held.is_none());
        let firsts: Vec<f32> = parts(&r).iter().skip(1).map(|p| p.1.start).collect();
        let bars: Vec<Bar> = r
            .scenes
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let shot = &r.shots[s.shot];
                let high = match r.turn(i) {
                    Some(f) => height(f.added + f.removed),
                    None => 0.16,
                };
                let played = if s.from + s.long * 0.5 <= self.t {
                    1.
                } else {
                    0.3
                };
                let force = match () {
                    _ if now == Some(i) => 1.,
                    _ if meant == Some(i) => played + (1. - played) * 0.6,
                    _ => played,
                };
                // what a command has changed is a change like any other
                let dye = match s.file.is_some() && &*shot.kind == "command" {
                    true => l.accent,
                    false => ink(shot, l),
                };
                let begins = firsts.contains(&s.from) as u8 as f32;
                let (x, w) = (s.from / long * room, s.long / long * room);
                Bar {
                    x: x + 3. * begins,
                    // where there is no room for a gap there is none
                    w: (w - 3. * begins - (w * 0.2).min(2.)).max(0.8),
                    high,
                    ink: dye.alpha(force),
                }
            })
            .collect();
        let comes = motion::after(self.came, 200., 800., Ease::Linear);
        let (fg, line, held) = (l.accent, l.line, self.held.is_some());
        let knob = motion::go(k("knob", cx), if held { 7.5 } else { 5.5 }, 160., Ease::Out);
        let me = cx.weak_entity();
        let tip = over.zip(meant).map(|(x, n)| {
            let s = r.scenes[n];
            let shot = &r.shots[s.shot];
            let step = format!("step {} of {}", s.shot + 1, r.shots.len());
            let (title, more) = match r.turn(n) {
                Some(f) => {
                    let mut sums = vec![];
                    if f.added > 0 {
                        sums.push(format!("+{}", f.added))
                    }
                    if f.removed > 0 {
                        sums.push(format!("−{}", f.removed))
                    }
                    (parted(&f.path).1.to_owned(), sums.join(" "))
                }
                None => (one_line(&shot.command), String::new()),
            };
            let more = Some(more).filter(|m| !m.is_empty());
            Tip {
                x,
                y: 0.,
                title,
                lines: more.into_iter().chain([step]).collect(),
            }
        });
        plot("strip", HIGH, self.spots.clone(), move |p, cx| {
            me.update(cx, |f, cx| {
                let over = p.map(|(p, wide)| (p.x / wide.max(1.)).clamp(0., 1.));
                if f.over != over {
                    f.over = over;
                    cx.notify()
                }
            })
            .ok();
        })
        .paint(move |pen| {
            let foot = HIGH - 6.;
            pen.square(0., foot + 2., room, 1.5, line, 0.75);
            for (i, b) in bars.iter().enumerate() {
                // they grow one after the other from the left
                let up = Ease::Quint.at(comes * 2.2 - i as f32 / bars.len() as f32 * 1.2);
                let high = (foot - HEAD) * b.high * up;
                pen.top(b.x, foot - high, b.w, high, b.ink, 2.5)
            }
            for x in &firsts {
                pen.square(x / long * room, HEAD, 1., foot - HEAD, line, 0.)
            }
            pen.square(0., foot + 2., here, 1.5, fg, 0.75);
            pen.square(here - 1., HEAD, 2., foot - HEAD + 3., fg, 1.);
            pen.square(here - knob, HEAD - knob, knob * 2., knob * 2., fg, knob)
        })
        .tip(tip, l)
    }
    /// The buttons under it.
    fn acts(&self, slim: bool, l: &Look, cx: &mut Context<Self>) -> Div {
        let r = &self.reel;
        let some = r.long > 0.;
        let small = |id: &'static str, icon: &'static str, about: &'static str| {
            btn(id)
                .icon(icon, 18.)
                .square(40.)
                .bare()
                .enabled(some)
                .about(about)
        };
        let (sign, about) = match () {
            _ if self.plays => ("player-pause", "stop here"),
            _ if some && self.ends() => ("refresh", "from the beginning"),
            _ => ("player-play", "go on"),
        };
        let speed = self.speed();
        let n = r.at(self.t).map_or(0, |(n, _)| r.scenes[n].shot + 1);
        let place = match n {
            0 => String::new(),
            n => format!("step {n} of {}", r.shots.len()),
        };
        let done = r.done(self.t);
        let (last, busy) = (done >= r.shots.len(), self.busy(cx));
        let word = match () {
            _ if self.back.is_some() => "stay here",
            _ if slim => "back to here",
            _ => "put the project back to here",
        };
        let why = match () {
            _ if busy => "wait for the current answer",
            _ if last => "this is how it is now",
            _ => "the files become what they are at this moment, and you can go forward again",
        };
        row()
            .w_full()
            .mt(u(8.))
            .gap(u(4.))
            .child(
                small("before", "player-skip-forward", "the step before")
                    .flipped()
                    .on_click(cx.listener(|f, _, _, cx| f.step(-1, cx))),
            )
            .child(
                btn("plays")
                    .square(44.)
                    .icon(sign, 20.)
                    .selected(true)
                    .enabled(some)
                    .about(about)
                    .on_click(cx.listener(|f, _, _, cx| f.play(cx))),
            )
            .child(
                small("next", "player-skip-forward", "the next step")
                    .on_click(cx.listener(|f, _, _, cx| f.step(1, cx))),
            )
            .child(
                btn("speed")
                    .high(40.)
                    .wide(52.)
                    .bare()
                    .enabled(some)
                    .text(format!("{speed}×"))
                    .about("how fast it goes")
                    .on_click(cx.listener(move |f, _, _, cx| {
                        let most = speed >= argonaut_client::film::SPEEDS[4];
                        f.faster(if most { -4 } else { 1 }, cx)
                    })),
            )
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .pl(u(12.))
                    .gap(u(12.))
                    .text_size(u(13.))
                    .child(label(place).flex_none())
                    .child(
                        label(format!("{} / {}", minutes(self.t), minutes(r.long)))
                            .text_color(l.muted),
                    ),
            )
            .when(some, |d| {
                d.child(
                    btn("back")
                        .high(42.)
                        .icon("arrow-back-up", 17.)
                        .text(word)
                        .enabled(!busy && (!last || self.back.is_some()))
                        .about(why)
                        .on_click(cx.listener(move |f, _, _, cx| f.asks_back(done, cx))),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_client::protocol::{Asked, Film as Told, Shot};
    use core::prelude::v1::test;

    #[test]
    fn each_question_has_its_part() {
        let shot = |at: u64| Shot {
            command: "ls".into(),
            at,
            ..Default::default()
        };
        let ask = |at: u64| Asked {
            at,
            ..Default::default()
        };
        let mut r = Reel::default();
        r.take(&Told {
            shots: Some(vec![shot(1), shot(12), shot(14), shot(31)]),
            asks: vec![ask(10), ask(20), ask(30)],
            ..Default::default()
        });
        let all = parts(&r);
        // one was done before all questions, and the second of them has changed nothing
        let asks: Vec<_> = all.iter().map(|p| p.0).collect();
        assert_eq!(asks, [None, Some(0), Some(2)]);
        assert!(all.windows(2).all(|w| w[0].1.end == w[1].1.start));
        assert_eq!(all[2].1.end, r.long);
    }
    #[test]
    fn a_moment_is_said_in_minutes() {
        assert_eq!([0., 59.4, 65.].map(minutes), ["0:00", "0:59", "1:05"]);
        assert!(height(0) > 0.1 && height(10) < height(100) && height(1 << 20) == 1.)
    }
}
