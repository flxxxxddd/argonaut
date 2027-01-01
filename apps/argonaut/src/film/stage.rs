//! The picture: a file whose lines go and come, or a command that is typed and prints something. What is seen depends on
//! the moment alone, so it runs back as well as forth.
use std::sync::Arc;

use argonaut_client::{
    diff::Kind,
    film::{Scene, Stood, Take},
    protocol::{Shot, Turn},
};
use argonaut_ui::{code::highlights, motion::Ease, sets::empty, *};
use gpui::{prelude::*, *};

use super::{Film, ink, k, parted, says, sign};
use crate::{
    repo::{lang, sums, untabbed},
    time,
};

/// The letters of the code, and how high a line is.
const LETTERS: f32 = 12.5;
const HIGH: f32 = 21.;
/// How wide the small picture of the whole file is.
const MAP: f32 = 74.;
/// So many lines are behind what is said at the lower edge.
const FOOT: f32 = 4.;
/// A file or a command comes in so many seconds of the film.
const COMES: f32 = 0.24;

/// Which part of the way from `a` to `b` is done at `t`, slow at both ends.
fn part(t: f32, a: f32, b: f32) -> f32 {
    Ease::InOut.at((t - a) / (b - a).max(1e-4))
}
/// As much of a line as is written already. What it is moved in by is there from the beginning.
fn written(text: &str, shown: f32) -> usize {
    if shown >= 1. {
        return text.len();
    }
    let lead = text.len() - text.trim_start().len();
    let rest = &text[lead..];
    let n = (rest.chars().count() as f32 * shown).round() as usize;
    lead + rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i)
}

/// What a command looks like at a moment: how much of it is typed, whether it runs, and how many lines it has printed.
#[derive(Debug, PartialEq)]
struct Typed {
    letters: usize,
    runs: bool,
    lines: usize,
}
impl Typed {
    /// `part` of its scene is over.
    fn at(s: &Shot, part: f32) -> Self {
        let (letters, lines) = (s.command.chars().count(), s.output.lines().count());
        let typing = (letters as f32 / 60.).min(1.);
        let prints = (lines as f32 * 0.05).min(0.6);
        // the same as in the film: what is left of it one looks at what came out
        let whole = 1.3 + typing + prints;
        let t = part * whole;
        let of = |a: f32, b: f32| ((t - a) / (b - a).max(1e-4)).clamp(0., 1.);
        let (typed, ran) = (0.2 + typing, 0.55 + typing);
        Self {
            letters: (of(0.2, typed) * letters as f32).round() as usize,
            runs: t > typed && t < ran,
            lines: match t < ran {
                true => 0,
                false => (of(ran, ran + prints) * lines as f32).ceil() as usize,
            },
        }
    }
    fn over(&self, s: &Shot) -> bool {
        !self.runs
            && self.letters == s.command.chars().count()
            && self.lines == s.output.lines().count()
    }
}

impl Film {
    pub(super) fn stage(
        &mut self,
        slim: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let reel = self.reel.clone();
        let paper = col()
            .size_full()
            .relative()
            .rounded(u(l.round(20.)))
            .bg(l.card)
            .border_1()
            .border_color(l.line)
            .overflow_hidden();
        let Some((n, p)) = reel.at(self.t) else {
            let text = "nothing has happened to files in this chat yet";
            return paper
                .items_center()
                .justify_center()
                .child(match reel.came {
                    true => empty("movie", text, l).into_any_element(),
                    false => mark("comes", marks::Kind::Run).size(26.).into_any_element(),
                });
        };
        let scene = reel.scenes[n];
        let shot = &reel.shots[scene.shot];
        // who wants nothing to move sees what it has come to
        let p = if motion::moves() { p } else { 1. };
        let same = |i: usize| {
            let (a, b) = (reel.turn(i), reel.turn(n));
            a.zip(b).is_some_and(|(a, b)| a.path == b.path)
        };
        let follows = n > 0 && same(n - 1);
        let comes = match follows || !motion::moves() {
            true => 1.,
            false => part(p * scene.long, 0., COMES.min(scene.long * 0.3)),
        };
        // the card of a command has it in its head already
        let says = match scene.file.is_none() && shot.say.is_empty() {
            true => String::new(),
            false => says(shot, &reel.shots),
        };
        let inside = match reel.turn(n) {
            Some(turn) => {
                // where one was in this file the last time
                let before = (0..n).rev().find(|i| same(*i));
                let from = before.and_then(|i| reel.seen(i)?.leaves());
                let foot = if says.is_empty() { 0. } else { FOOT };
                let take = reel.seen(n);
                self.file(take, turn, (p, foot), from, slim, l, window, cx)
            }
            None => command(shot, p, l),
        };
        let since = self.t - reel.span(scene.shot).start;
        let words = (!says.is_empty()).then(|| {
            let shown = if motion::moves() {
                part(since, 0.05, 0.4)
            } else {
                1.
            };
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(u(16. - 8. * (1. - shown)))
                .px(u(24.))
                .flex()
                .justify_center()
                .opacity(shown)
                .child(
                    frost(l)
                        .rounded(u(l.round(15.)))
                        .min_w_0()
                        .max_w(u(720.))
                        .px(u(18.))
                        .py(u(10.))
                        .text_size(u(14.))
                        .line_height(relative(1.42))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_center()
                        .child(div().line_clamp(2).child(says)),
                )
        });
        paper.child(self.title(scene, l, cx)).child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .relative()
                .border_t_1()
                .border_color(l.line)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .left(u(26. * (1. - comes)))
                        .opacity(comes)
                        .child(inside),
                )
                .children(words),
        )
    }
    fn title(&self, scene: Scene, l: &Look, cx: &mut Context<Self>) -> Div {
        let shot = &self.reel.shots[scene.shot];
        let turn = scene.file.and_then(|f| shot.files.get(f));
        let name = match turn {
            Some(f) => {
                let (folder, name) = parted(&f.path);
                let folder = match folder {
                    "" => String::new(),
                    f => format!("{f}/"),
                };
                div()
                    .min_w_0()
                    .flex()
                    .text_size(u(14.))
                    .child(
                        said(folder)
                            .min_w_0()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    )
                    .child(
                        said(name.to_owned())
                            .flex_none()
                            .font_weight(FontWeight::BOLD),
                    )
            }
            None => label("a command").font_weight(FontWeight::BOLD),
        };
        let state = turn.map(|f| match &*f.state {
            "new" => pill("new", l.accent),
            "gone" => pill("gone", l.danger),
            _ => div(),
        });
        // what a command has left behind it
        let by = (turn.is_some() && !shot.command.is_empty()).then(|| {
            label("by a command")
                .flex_none()
                .text_size(u(12.))
                .text_color(l.muted)
        });
        let dye = motion::dye(k("sign", cx), ink(shot, l), 200.);
        row()
            .w_full()
            .flex_none()
            .h(u(50.))
            .px(u(18.))
            .gap(u(11.))
            .child(icon(sign(shot), 17., dye))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(u(10.))
                    .child(name)
                    .children(state)
                    .children(by),
            )
            .children(turn.map(|f| sums(f.added, f.removed, l)))
            .child(
                label(time::when(shot.at))
                    .flex_none()
                    .text_size(u(12.))
                    .text_color(l.muted),
            )
    }
    #[allow(clippy::too_many_arguments)]
    fn file(
        &self,
        take: Option<&Arc<Take>>,
        turn: &Turn,
        (p, foot): (f32, f32),
        from: Option<u32>,
        slim: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let middle = |d: AnyElement| {
            let all = col().size_full().items_center().justify_center();
            all.child(d).into_any_element()
        };
        let Some(take) = take else {
            // only when it takes longer than a blink
            let waits = motion::turn(k("waits", cx), true, 500., Ease::In);
            let it = mark("waits", marks::Kind::Run).size(24.);
            return middle(div().opacity(waits).child(it).into_any_element());
        };
        if take.blank() {
            let text = match () {
                _ if !take.problem.is_empty() => take.problem.to_string(),
                _ if take.binary => "there is no text in this file".into(),
                _ => "no line of it has changed".into(),
            };
            return middle(empty("file", text, l).into_any_element());
        }
        let place = self.stage.clone();
        let seen = f32::from(place.get().size.height) / f32::from(at(HIGH, window));
        let room = if seen > 1. { seen } else { 30. };
        let lines = take.at(p, room, foot.min(room * 0.3), from);
        let digits = take.diff.most.max(100).ilog10() as f32 + 1.;
        let gutter = digits * LETTERS * 0.62 + 24.;
        let map = !slim && take.diff.rows.len() > 24;
        let tongue = lang(&turn.path);
        // where all lines are new ones it does not have to be said of each
        let plain = &*turn.state == "new";
        let all = lines
            .iter()
            .map(|s| line(take, s, gutter, &tongue, plain, l));
        let gone = (&*turn.state == "gone" && p > 0.8).then(|| {
            let shown = part(p, 0.8, 0.9);
            let it = empty("trash", "the file is gone", l).opacity(shown);
            div()
                .absolute()
                .inset_0()
                .font_family(l.ui.clone())
                .child(middle(it.into_any_element()))
        });
        let code = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .font_family(l.mono.clone())
            .font_weight(FontWeight::NORMAL)
            .text_size(u(LETTERS))
            .line_height(u(HIGH))
            .child(
                canvas(
                    move |b, window, _| {
                        // the first time it is drawn once more, when one knows how many lines have room
                        if place.replace(b).size.height != b.size.height {
                            window.request_animation_frame()
                        }
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .children(all)
            .children(gone);
        div()
            .size_full()
            .flex()
            .child(code)
            .when(map, |d| d.child(small(take, p, &lines, room, l)))
            .into_any_element()
    }
}

fn line(take: &Take, s: &Stood, gutter: f32, tongue: &str, plain: bool, l: &Look) -> Div {
    let row = take.diff.line(s.row);
    let kind = row.map_or(Kind::Same, |r| r.kind);
    let base = match kind {
        Kind::Same => None,
        Kind::Old => Some(l.danger),
        Kind::New => Some(l.accent),
    };
    let force = match () {
        _ if s.writes => 0.2,
        _ if plain => 0.03,
        _ if l.dark => 0.13,
        _ => 0.11,
    };
    let (text, bits) = row.map_or_else(Default::default, |r| untabbed(&r.text, &r.bits));
    let end = written(&text, s.shown);
    let inks = highlights(&text, tongue, l);
    let cut = |r: std::ops::Range<usize>| (r.start < end).then(|| r.start..r.end.min(end));
    let inks = inks.into_iter().filter_map(|(r, h)| Some((cut(r)?, h)));
    // the words in which a line is another one than before
    let lit = base.map(|b| HighlightStyle {
        background_color: Some(b.alpha(if l.dark { 0.3 } else { 0.22 } * s.mark)),
        ..Default::default()
    });
    // how far it is moved in is no word
    let lead = text.len() - text.trim_start().len();
    let bits = bits.into_iter().map(|r| r.start.max(lead)..r.end);
    let lit = bits.filter_map(|r| Some((cut(r).filter(|r| !r.is_empty())?, lit?)));
    let all = combine_highlights(inks, lit);
    let goes = (kind == Kind::Old && s.mark > 0.5).then(|| HighlightStyle {
        strikethrough: Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
        ..Default::default()
    });
    let goes = goes
        .map(|h| (lead.min(end)..end, h))
        .filter(|g| !g.0.is_empty());
    let all: Vec<_> = combine_highlights(all, goes).collect();
    // it lies on its foot while it makes room
    let up = HIGH * (s.high - 1.);
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(u(s.y * HIGH))
        .h(u(s.high * HIGH))
        .overflow_hidden()
        .when_some(base, |d, b| d.bg(b.alpha(force * s.mark)))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(u(up))
                .h(u(HIGH))
                .flex()
                .opacity(s.high)
                .whitespace_nowrap()
                .child(
                    div()
                        .w(u(gutter))
                        .flex_none()
                        .pr(u(14.))
                        .text_right()
                        .text_color(l.muted.alpha(0.7))
                        .child(format!("{}", s.place.round() as u32 + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .child(StyledText::new(text[..end].to_owned()).with_highlights(all))
                        .when(s.writes, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .w(u(2.))
                                    .h(u(HIGH * 0.78))
                                    .ml(u(1.))
                                    .rounded(u(1.))
                                    .bg(l.accent),
                            )
                        }),
                ),
        )
}
/// All of the file, as small as it has to be, with what changes in it and the part that one sees.
fn small(take: &Arc<Take>, p: f32, seen: &[Stood], room: f32, l: &Look) -> impl IntoElement {
    let take = take.clone();
    let top = seen.first().map_or(0., |s| s.place - s.y);
    let (fg, old, new, edge) = (l.muted.alpha(0.34), l.danger, l.accent, l.line);
    let round = l.radius.min(6.);
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let all = take.at(p, 1e9, 0., None);
            let one = f32::from(at(1., window));
            let lines = all.last().map_or(1., |s| s.place + s.high).max(room);
            let air = 10. * one;
            let high = f32::from(b.size.height) - 2. * air;
            let each = (high / lines).min(3.4 * one);
            let (left, top_y) = (f32::from(b.left()), f32::from(b.top()) + air);
            let quad = |x: f32, y: f32, w: f32, h: f32| {
                Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
            };
            let wide = f32::from(b.size.width) - 2. * air;
            window.paint_quad(
                fill(
                    quad(
                        left + air * 0.5,
                        top_y + top * each - one * 2.,
                        wide + air,
                        (room.min(lines) * each + one * 4.).max(8. * one),
                    ),
                    new.alpha(0.07),
                )
                .corner_radii(px(round * one))
                .border_widths(px(1.))
                .border_color(edge),
            );
            // more lines than there are points are not drawn
            let every = (0.9 * one / each).ceil().max(1.) as usize;
            for s in &all {
                let Some(r) = take.diff.line(s.row) else {
                    continue;
                };
                if r.kind == Kind::Same && s.row % every != 0 {
                    continue;
                }
                let lead = r.text.len() - r.text.trim_start().len();
                let long = (r.text.len() - lead) as f32 * s.shown;
                let scale = 0.62 * one;
                let x = (lead as f32 * scale).min(wide * 0.6);
                let w = (long * scale).min(wide - x);
                if w < 0.5 {
                    continue;
                }
                let dye = match r.kind {
                    Kind::Same => fg,
                    Kind::Old => look::mix(fg, old, s.mark),
                    Kind::New => new,
                };
                let h = (each * 0.62).max(0.8 * one) * s.high;
                window.paint_quad(fill(
                    quad(left + air + x, top_y + s.place * each, w, h),
                    dye,
                ))
            }
        },
    )
    .flex_none()
    .w(u(MAP))
    .h_full()
}

/// A command is typed, runs, and prints.
fn command(s: &Shot, p: f32, l: &Look) -> AnyElement {
    let now = Typed::at(s, p);
    let bad = s.code.is_some_and(|c| c != 0);
    let typed: String = s.command.chars().take(now.letters).collect();
    let all: Vec<&str> = s.output.lines().collect();
    let printed = all[..now.lines.min(all.len())].join("\n");
    let over = now.over(s);
    let took = s.took.filter(|t| *t >= 1.);
    let took = took.map(|t| argonaut_client::words::span(t.round()));
    let end = match () {
        _ if !over => None,
        _ if bad => Some((format!("failed, {}", s.code.unwrap_or(0)), l.danger, "x")),
        _ => Some(("done".to_owned(), l.accent, "check")),
    };
    let end = end.map(|(word, ink, sign)| {
        row()
            .flex_none()
            .gap(u(6.))
            .child(icon(sign, 14., ink))
            .child(label(word).text_size(u(12.)).text_color(ink))
            .children(took.map(|t| label(t).text_size(u(12.)).text_color(l.muted)))
    });
    let inks = highlights(&typed, "bash", l);
    let caret = (!over && now.lines == 0 && !now.runs).then(|| {
        div()
            .flex_none()
            .w(u(7.))
            .h(u(15.))
            .ml(u(2.))
            .rounded(u(1.5))
            .bg(l.accent)
    });
    col()
        .size_full()
        .items_center()
        .justify_center()
        .px(u(30.))
        .pt(u(20.))
        .pb(u(70.))
        .child(
            col()
                .w_full()
                .max_w(u(860.))
                .max_h_full()
                .rounded(u(l.round(18.)))
                .bg(l.field)
                .border_1()
                .border_color(look::mix(
                    l.line,
                    l.danger,
                    if over && bad { 0.6 } else { 0. },
                ))
                .overflow_hidden()
                .child(
                    row()
                        .w_full()
                        .flex_none()
                        .h(u(42.))
                        .px(u(16.))
                        .gap(u(9.))
                        .border_b_1()
                        .border_color(l.line)
                        .child(icon("terminal-2", 16., l.muted))
                        .child(
                            said(s.why.to_string())
                                .flex_1()
                                .min_w_0()
                                .text_color(l.muted),
                        )
                        .when(now.runs, |d| {
                            d.child(mark("runs", marks::Kind::Run).size(16.).ink(l.accent))
                        })
                        .children(end),
                )
                .child(
                    col()
                        .w_full()
                        .min_h_0()
                        .p(u(16.))
                        .gap(u(10.))
                        .font_family(l.mono.clone())
                        .font_weight(FontWeight::NORMAL)
                        .text_size(u(LETTERS))
                        .line_height(u(19.))
                        .child(
                            div()
                                .w_full()
                                .flex_none()
                                .flex()
                                .gap(u(9.))
                                .child(div().flex_none().text_color(l.accent).child("$"))
                                .child(
                                    div()
                                        .min_w_0()
                                        .max_h(u(19. * 8.))
                                        .overflow_hidden()
                                        .child(StyledText::new(typed).with_highlights(inks)),
                                )
                                .children(caret),
                        )
                        .when(!printed.is_empty(), |d| {
                            // the last lines are the ones that say something
                            d.child(
                                col()
                                    .w_full()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .justify_end()
                                    .text_color(look::mix(l.fg, l.muted, 0.4))
                                    .child(div().w_full().flex_none().child(printed)),
                            )
                        }),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_line_is_written_from_where_it_is_moved_in_to() {
        assert_eq!(written("    hé!", 0.), 4);
        assert_eq!(&"    hé!"[..written("    hé!", 0.67)], "    hé");
        assert_eq!(written("    hé!", 1.), 8);
        assert_eq!(written("", 0.5), 0);
    }
    #[test]
    fn a_command_is_typed_runs_and_prints() {
        let s = Shot {
            command: "cargo test".into(),
            output: "one\ntwo\nthree".into(),
            ..Default::default()
        };
        let at = |p: f32| Typed::at(&s, p);
        assert_eq!((at(0.).letters, at(0.).lines), (0, 0));
        assert!((0..100).any(|i| at(i as f32 / 100.).runs));
        let mut last = at(0.);
        for i in 1..=100 {
            let now = at(i as f32 / 100.);
            assert!(now.letters >= last.letters && now.lines >= last.lines);
            assert!(now.lines == 0 || now.letters == 10, "it is typed first");
            last = now
        }
        assert!(last.over(&s));
    }
}
