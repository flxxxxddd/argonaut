//! how things stand: rings, marks that are drawn stroke by stroke, a light that passes over words
use std::time::Duration;

use gpui::prelude::*;
use gpui::*;

use crate::kit::{at, btn, icon, look, measure, own, said, u};
use crate::look::tint;
use crate::motion::{self, Ease, key};

/// a line through points with round ends
fn stroke(points: &[Point<Pixels>], wide: Pixels, color: Hsla, window: &mut Window) {
    if points.len() < 2 || color.a <= 0. {
        return;
    }
    let mut p = PathBuilder::stroke(wide).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: f32::from(wide),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    }));
    p.move_to(points[0]);
    for q in &points[1..] {
        p.line_to(*q)
    }
    if let Ok(p) = p.build() {
        window.paint_path(p, color)
    }
}
/// a part of a circle, in degrees from the top, clockwise
fn arc(center: Point<Pixels>, radius: Pixels, from: f32, sweep: f32) -> Vec<Point<Pixels>> {
    let n = ((sweep.abs() / 7.).ceil() as usize).max(1);
    (0..=n)
        .map(|i| {
            let a = (from - 90. + sweep * i as f32 / n as f32).to_radians();
            center + point(radius * a.cos(), radius * a.sin())
        })
        .collect()
}
/// the first part of a line through points
pub(crate) fn trim(points: &[Point<Pixels>], part: f32) -> Vec<Point<Pixels>> {
    let long =
        |a: Point<Pixels>, b: Point<Pixels>| f32::from((b - a).x).hypot(f32::from((b - a).y));
    let all: f32 = points.windows(2).map(|w| long(w[0], w[1])).sum();
    let mut left = all * part.clamp(0., 1.);
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let n = long(w[0], w[1]);
        if left >= n {
            out.push(w[1]);
            left -= n
        } else {
            if left > 0. {
                out.push(w[0] + (w[1] - w[0]) * (left / n))
            }
            break;
        }
    }
    out
}

/// a part of a whole as an arc; it runs to its place
#[derive(IntoElement)]
pub struct Ring {
    id: ElementId,
    value: f32,
    size: f32,
    thick: f32,
    ink: Option<Hsla>,
}
pub fn ring(id: impl Into<ElementId>, value: f32, size: f32) -> Ring {
    Ring {
        id: id.into(),
        value,
        size,
        thick: 2.5,
        ink: None,
    }
}
impl Ring {
    pub fn thick(mut self, n: f32) -> Self {
        self.thick = n;
        self
    }
    pub fn ink(mut self, c: Hsla) -> Self {
        self.ink = Some(c);
        self
    }
}
impl RenderOnce for Ring {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let part = motion::go_from(k, 0., self.value.clamp(0., 1.), 750., Ease::Quint);
        let ink = motion::dye(key((k, "ink")), self.ink.unwrap_or(l.accent), 200.);
        let track = l.fg.alpha(0.13);
        let thick = self.thick;
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let w = at(thick, window);
                let r = b.size.width / 2. - w / 2.;
                stroke(&arc(b.center(), r, 0., 360.), w, track, window);
                if part > 0.002 {
                    stroke(&arc(b.center(), r, 0., 360. * part), w, ink, window)
                }
            },
        )
        .size(u(self.size))
        .flex_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Open,
    Wait,
    Run,
    Done,
    Fail,
    Off,
}

/// how a step is: an arc that turns while it runs, then a check or a cross is drawn in its ring
#[derive(IntoElement)]
pub struct Mark {
    id: ElementId,
    kind: Kind,
    size: f32,
    ink: Option<Hsla>,
}
pub fn mark(id: impl Into<ElementId>, kind: Kind) -> Mark {
    Mark {
        id: id.into(),
        kind,
        size: 18.,
        ink: None,
    }
}
impl Mark {
    pub fn size(mut self, n: f32) -> Self {
        self.size = n;
        self
    }
    pub fn ink(mut self, c: Hsla) -> Self {
        self.ink = Some(c);
        self
    }
}
impl RenderOnce for Mark {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let (k, kind) = (own(&self.id, window), self.kind);
        let ink = self.ink.unwrap_or(match kind {
            Kind::Fail => l.danger,
            Kind::Open | Kind::Off => l.muted,
            _ => l.accent,
        });
        let ink = motion::dye(k, ink, 200.);
        let over = matches!(kind, Kind::Done | Kind::Fail | Kind::Off);
        let sweep = motion::go(
            key((k, "sweep")),
            if kind == Kind::Run { 250. } else { 360. },
            260.,
            Ease::Out,
        );
        let drawn = motion::go(key((k, "drawn")), over as u8 as f32, 320., Ease::Out);
        let full = motion::go(
            key((k, "full")),
            matches!(kind, Kind::Done | Kind::Fail) as u8 as f32,
            260.,
            Ease::Linear,
        );
        let dot = motion::go(
            key((k, "dot")),
            (kind == Kind::Wait) as u8 as f32,
            260.,
            Ease::Back(1.7),
        );
        // it is over: it sinks and jumps back
        let size = match motion::since(key((k, "kind")), kind).filter(|_| over) {
            Some(t) if t < 80. => 1. - 0.28 * motion::part(t, 0., 80., Ease::Linear),
            Some(t) if t < 500. => 0.72 + 0.28 * motion::part(t, 80., 420., Ease::Back(3.)),
            _ => 1.,
        };
        // It stands, or does what it goes on doing: then it is one sprite, and gpui turns that in the drawing that is
        // there already. Drawn by hand, all of the window would be drawn for it sixty times a second.
        let on = |is: bool| is as u8 as f32;
        let ends = [
            (sweep, if kind == Kind::Run { 250. } else { 360. }),
            (drawn, on(over)),
            (full, on(matches!(kind, Kind::Done | Kind::Fail))),
            (dot, on(kind == Kind::Wait)),
            (size, 1.),
        ];
        let goes = matches!(kind, Kind::Run | Kind::Wait) && motion::moves();
        if ends.iter().all(|(now, end)| now == end) && !(goes && motion::held()) {
            return sprite(kind, u(self.size), ink, goes).into_any_element();
        }
        let spin = if kind == Kind::Run && goes {
            motion::steady();
            360. * motion::round(TURN)
        } else {
            0.
        };
        let halo = (kind == Kind::Wait && goes).then(|| {
            motion::steady();
            Ease::Quint.at(motion::round(WAVE))
        });
        canvas(
            |_, _, _| {},
            move |b, _, window, _| {
                let s = b.size.width * size;
                let o = b.center() - point(s / 2., s / 2.);
                let c = b.center();
                let to = |x: f32, y: f32| o + point(s * x, s * y);
                if let Some(h) = halo {
                    let more = 1. + 0.75 * h;
                    stroke(
                        &arc(c, s * 0.467 * more, 0., 360.),
                        s * 0.067 * more,
                        ink.alpha(0.7 * (1. - h)),
                        window,
                    )
                }
                if full > 0. {
                    window.paint_quad(
                        fill(
                            Bounds::centered_at(c, gpui::size(s * 0.88, s * 0.88)),
                            ink.alpha(0.16 * full),
                        )
                        .corner_radii(s * 0.44),
                    )
                }
                let quiet = matches!(kind, Kind::Open | Kind::Off);
                stroke(
                    &arc(c, s * 0.44, spin, sweep),
                    s * 0.095,
                    if quiet { ink.alpha(ink.a * 0.6) } else { ink },
                    window,
                );
                if drawn > 0. {
                    let lines: Vec<Vec<Point<Pixels>>> = match kind {
                        Kind::Fail => vec![
                            trim(&[to(0.36, 0.36), to(0.64, 0.64)], drawn * 2.),
                            trim(&[to(0.64, 0.36), to(0.36, 0.64)], drawn * 2. - 1.),
                        ],
                        Kind::Off => vec![trim(&[to(0.33, 0.5), to(0.67, 0.5)], drawn)],
                        _ => vec![trim(
                            &[to(0.31, 0.52), to(0.45, 0.65), to(0.7, 0.37)],
                            drawn,
                        )],
                    };
                    for v in lines {
                        stroke(&v, s * 0.1, ink, window)
                    }
                }
                if dot > 0. {
                    let d = s * 0.3 * dot;
                    window.paint_quad(
                        fill(Bounds::centered_at(c, gpui::size(d, d)), ink).corner_radii(d / 2.),
                    )
                }
            },
        )
        .size(u(self.size))
        .flex_none()
        .into_any_element()
    }
}
/// how long a turn takes, and how long a wave that runs outwards
const TURN: f32 = 950.;
const WAVE: f32 = 1300.;

/// The same mark as a picture, drawn from `icons/mark-*.svg`.
fn sprite(kind: Kind, size: Rems, ink: Hsla, goes: bool) -> Div {
    let of = |name: &'static str, ink: Hsla| {
        svg()
            .absolute()
            .inset_0()
            .size_full()
            .path(name)
            .text_color(ink)
    };
    let time = |ms: f32| {
        // a screen that shows more would only cost more
        TimedTransformation::new(Duration::from_millis(ms as u64)).with_max_fps(60.)
    };
    let mark = match kind {
        Kind::Run => {
            let still = Transformation::default();
            let round = still.with_rotation(radians(std::f32::consts::TAU));
            let mark = of("mark-run.svg", ink);
            match goes {
                true if motion::drawn_anew() => {
                    let now = std::f32::consts::TAU * motion::round(TURN);
                    mark.with_transformation(still.with_rotation(radians(now)))
                }
                true => mark.with_timed_transformation(time(TURN).from(still).to(round)),
                false => mark,
            }
        }
        Kind::Wait => of("mark-wait.svg", ink),
        Kind::Open => of("mark-open.svg", ink),
        Kind::Off => of("mark-off.svg", ink),
        Kind::Done => of("mark-done.svg", ink),
        Kind::Fail => of("mark-fail.svg", ink),
    };
    let wave = (kind == Kind::Wait && goes).then(|| {
        let large = Transformation::scale(gpui::size(1.75, 1.75)).with_alpha(0.);
        of("mark-halo.svg", ink).with_timed_transformation(
            time(WAVE)
                .from(Transformation::alpha(0.7))
                .to(large)
                .with_easing(Easing::EaseOutQuint),
        )
    });
    div()
        .relative()
        .size(size)
        .flex_none()
        .children(wave)
        .child(mark)
}

/// words with a light that passes over them while something is on its way
pub fn shine(text: impl Into<SharedString>, on: bool, color: Hsla, cx: &App) -> StyledText {
    let text: SharedString = text.into();
    let l = cx.global::<crate::Look>();
    if !on || !motion::moves() || text.is_empty() {
        return StyledText::new(text);
    }
    motion::steady();
    let hot = if l.dark { white() } else { l.accent };
    let at = -0.4 + 1.8 * motion::round(1700.);
    let n = text.chars().count() as f32;
    // a colour that lets something through is blended into the one below it, so dim is a solid one
    let dim = crate::look::mix(l.bg, color.alpha(1.), 0.62 * color.a);
    let runs: Vec<_> = text
        .char_indices()
        .enumerate()
        .map(|(i, (b, c))| {
            let d = ((i as f32 + 0.5) / n - at) / 0.17;
            let k = (-d * d).exp();
            (
                b..b + c.len_utf8(),
                HighlightStyle {
                    color: Some(crate::look::mix(dim, hot, k)),
                    ..Default::default()
                },
            )
        })
        .collect();
    StyledText::new(text).with_highlights(runs)
}

/// a line of text that turns over when it changes: the old one leaves upwards, the new one comes from below
#[derive(IntoElement)]
pub struct Swap {
    id: ElementId,
    text: SharedString,
    color: Hsla,
    size: f32,
    weight: FontWeight,
    shines: bool,
    middle: bool,
}
pub fn swap(id: impl Into<ElementId>, text: impl Into<SharedString>, color: Hsla) -> Swap {
    Swap {
        id: id.into(),
        text: text.into(),
        color,
        size: 13.,
        weight: FontWeight::SEMIBOLD,
        shines: false,
        middle: false,
    }
}
impl Swap {
    /// it stands in the middle of its place
    pub fn middle(mut self) -> Self {
        self.middle = true;
        self
    }
    pub fn size(mut self, n: f32) -> Self {
        self.size = n;
        self
    }
    pub fn weight(mut self, w: FontWeight) -> Self {
        self.weight = w;
        self
    }
    pub fn shines(mut self, on: bool) -> Self {
        self.shines = on;
        self
    }
    pub fn width(&self, window: &Window) -> f32 {
        measure(&self.text, self.size, self.weight, window) + 1.
    }
}
struct Said {
    now: SharedString,
    was: SharedString,
}
impl RenderOnce for Swap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let k = own(&self.id, window);
        let text = self.text.clone();
        let state = {
            let text = text.clone();
            window.use_keyed_state(self.id.clone(), cx, |_, _| Said {
                now: text,
                was: "".into(),
            })
        };
        if state.read(cx).now != text {
            state.update(cx, |s, _| {
                s.was = std::mem::replace(&mut s.now, text.clone());
            })
        }
        let part = motion::since(key((k, "turn")), &text).map_or(1., |t| {
            if t >= 300. {
                1.
            } else {
                motion::part(t, 0., 300., Ease::Out)
            }
        });
        let high = (self.size * 1.5).ceil();
        let color = motion::dye(k, self.color, 200.);
        let side = |t: StyledText| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .h(u(high))
                .line_height(u(high))
                .text_size(u(self.size))
                .font_weight(self.weight)
                .text_color(color)
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .when(self.middle, |d| d.text_center())
                .child(t)
        };
        div()
            .relative()
            .min_w_0()
            .h(u(high))
            .when(part < 1., |d| {
                d.overflow_hidden().child(
                    side(StyledText::new(state.read(cx).was.clone()))
                        .top(u(-high * 0.8 * part))
                        .opacity(1. - part),
                )
            })
            .child(
                side(shine(text, self.shines, color, cx))
                    .top(u(high * 0.8 * (1. - part)))
                    .opacity(part),
            )
    }
}

/// copies, and says so for a moment
#[derive(IntoElement)]
pub struct Copy {
    id: ElementId,
    what: SharedString,
    size: f32,
}
pub fn copy(id: impl Into<ElementId>, what: impl Into<SharedString>) -> Copy {
    Copy {
        id: id.into(),
        what: what.into(),
        size: 30.,
    }
}
impl RenderOnce for Copy {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let done = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
        let said = *done.read(cx);
        let what = self.what;
        btn(self.id)
            .icon(if said { "check" } else { "copy" }, 15.)
            .square(self.size)
            .bare()
            .about("copy")
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(what.to_string()));
                done.update(cx, |d, cx| {
                    *d = true;
                    cx.notify()
                });
                let done = done.downgrade();
                window
                    .spawn(cx, async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(1400))
                            .await;
                        done.update(cx, |d, cx| {
                            *d = false;
                            cx.notify()
                        })
                        .ok();
                    })
                    .detach();
            })
    }
}

/// a small sign on a soft square
pub fn badge(name: &str, side: f32, ink: Hsla, back: Hsla) -> Div {
    div()
        .size(u(side))
        .flex_none()
        .rounded(u(side * 0.32))
        .bg(back)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, side * 0.52, ink))
}

/// the thread that lines of work hang on
pub fn thread(ink: Hsla) -> Div {
    div().absolute().w(px(1.5)).rounded(px(1.)).bg(ink)
}

/// a word in a soft pill
pub fn pill(text: impl Into<SharedString>, ink: Hsla) -> Div {
    div()
        .flex_none()
        .h(u(24.))
        .px(u(10.))
        .rounded(u(9.))
        .bg(tint(ink.alpha(0.12), transparent_black()))
        .flex()
        .items_center()
        .child(said(text).text_size(u(12.)).text_color(ink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_line_is_drawn_little_by_little() {
        let p = |x: f32| point(px(x), px(0.));
        let l = [p(0.), p(10.), p(30.)];
        assert_eq!(trim(&l, 0.), vec![p(0.)]);
        assert_eq!(trim(&l, 0.5), vec![p(0.), p(10.), p(15.)]);
        assert_eq!(trim(&l, 1.), l.to_vec());
        assert_eq!(trim(&l, -1.).len(), 1);
        let a = arc(point(px(0.), px(0.)), px(10.), 0., 90.);
        assert!((f32::from(a[0].y) + 10.).abs() < 0.01);
        assert!((f32::from(a.last().unwrap().x) - 10.).abs() < 0.01);
    }
}
