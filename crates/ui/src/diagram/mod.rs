//! Diagrams: how they are kept and painted. A box comes when the line to it is drawn, and the one under the pointer
//! shows what it is tied to
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::*;
use gpui::*;
use ratex_types::path_command::PathCommand as Step;

use crate::formula::trace;
use crate::kit::look;
use crate::look::{Look, mix};
use crate::motion::{self, Ease, key};
use crate::words;

pub mod read;
pub use read::{Drawing, Dress, LETTERS, sheet};
use read::{Shape, points};

/// up to this length it is laid out while the window waits
const SHORT: usize = 5000;
const QUICK: Duration = Duration::from_millis(250);
const SLOW: Duration = Duration::from_secs(4);
/// with more parts nothing is lit under the pointer
const MANY: usize = 600;
const FADE: f32 = 180.;

#[derive(Clone, Debug)]
pub enum Stage {
    Done(Arc<Drawing>),
    /// why it cannot be drawn
    Wrong(SharedString),
    /// a long one is laid out beside
    Working,
}

pub fn is(lang: &str) -> bool {
    lang == "mermaid"
}
/// What it is called by people.
pub fn kind(source: &str) -> &'static str {
    // what stands before it: settings and comments
    let mut inside = false;
    let word = source
        .lines()
        .map(str::trim)
        .find(|l| {
            let edge = *l == "---";
            inside ^= edge;
            !(edge || inside || l.is_empty() || l.starts_with("%%"))
        })
        .and_then(|l| l.split(|c: char| !c.is_alphanumeric()).next())
        .unwrap_or_default();
    match word {
        "graph" | "flowchart" => "flowchart",
        "sequenceDiagram" => "sequence",
        "classDiagram" => "classes",
        "stateDiagram" => "states",
        "erDiagram" => "tables",
        "gantt" => "plan",
        "pie" | "xychart" | "quadrantChart" | "radar" | "sankey" => "chart",
        "mindmap" => "mind map",
        "gitGraph" => "branches",
        "timeline" => "timeline",
        "journey" => "journey",
        _ => "diagram",
    }
}

thread_local! {
    static DONE: RefCell<HashMap<u64, (Dress, Stage)>> = RefCell::default();
}
fn keep(k: u64, dress: Dress, s: Stage) {
    DONE.with_borrow_mut(|d| {
        if d.len() > 200 {
            d.clear()
        }
        d.insert(k, (dress, s));
    })
}
fn stage(r: Result<Drawing, String>) -> Stage {
    match r {
        Ok(d) => Stage::Done(Arc::new(d)),
        Err(e) => Stage::Wrong(e.into()),
    }
}
/// The diagram in the colours of now.
pub fn drawing(source: &str, cx: &mut App) -> Stage {
    let dress = Dress::new(&look(cx));
    let k = key(source);
    let had = DONE.with_borrow(|d| d.get(&k).cloned());
    if let Some((with, s)) = &had
        && (*with == dress || matches!(s, Stage::Wrong(_)))
    {
        return s.clone();
    }
    if source.len() <= SHORT {
        let from = Instant::now();
        let s = stage(read::read(source, &dress, QUICK));
        if from.elapsed() < QUICK || matches!(s, Stage::Done(_)) {
            keep(k, dress, s.clone());
            return s;
        }
    }
    let source = source.to_string();
    let with = dress.clone();
    let work = cx
        .background_executor()
        .spawn(async move { read::read(&source, &with, SLOW) });
    // in the colours of before until it is there
    let now = had.map_or(Stage::Working, |h| h.1);
    keep(k, dress.clone(), now.clone());
    cx.spawn(async move |cx| {
        let s = stage(work.await);
        cx.update(|cx| {
            keep(k, dress, s);
            cx.refresh_windows()
        })
    })
    .detach();
    now
}

/// how long it takes until all of it is there
pub fn takes(d: &Drawing) -> f32 {
    (700. + 90. * d.knots.len() as f32).min(2600.)
}

/// what was made for the last frame: a part that has come and does not move is the same again
#[derive(Default)]
struct Kept {
    at: (Point<Pixels>, u32),
    with: Option<Arc<Drawing>>,
    paths: Vec<Option<Path>>,
}
impl Kept {
    fn path(&mut self, i: usize, there: bool, make: impl FnOnce() -> Path) -> Path {
        match &self.paths[i] {
            Some(p) if there => p.clone(),
            _ => {
                let p = make();
                self.paths[i] = there.then(|| p.clone());
                p
            }
        }
    }
}
#[derive(Clone, Default)]
pub struct Canvas {
    kept: Rc<RefCell<Kept>>,
    hot: Rc<Cell<Option<usize>>>,
}

pub struct Plate {
    drawing: Arc<Drawing>,
    canvas: Canvas,
    k: u64,
    shown: f32,
    /// how it is looked at in a place of its own; without that it is as wide as the page
    sight: Option<Sight>,
    /// how high it was when it was something else, and how much of the way is done
    was: (f32, f32),
    source: SharedString,
}
/// `k` is its own among all that is drawn, and `shown` how much of it has come, 0 to 1.
pub fn plate(d: Arc<Drawing>, source: SharedString, canvas: Canvas, k: u64, shown: f32) -> Plate {
    Plate {
        drawing: d,
        canvas,
        k,
        shown,
        sight: None,
        was: (0., 1.),
        source,
    }
}
impl Plate {
    pub fn grows(mut self, from: f32, part: f32) -> Self {
        self.was = (from, part);
        self
    }
    /// It fills its place, and one goes about in it.
    pub fn seen(mut self, s: Sight) -> Self {
        self.sight = Some(s);
        self
    }
}

/// A look at a diagram in a place that may be smaller than it.
#[derive(Clone, Default)]
pub struct Sight {
    /// pixels for one of its own; as large as the place allows when it is not said
    pub scale: Option<f32>,
    /// how far its middle is from that of the place
    pub off: Point<f32>,
    /// it goes there by itself, and is not held by a hand
    pub glides: bool,
    /// where the place is, for the one who asks for it
    pub place: Rc<Cell<Bounds<Pixels>>>,
}
impl Sight {
    /// as large as all of it can be seen
    pub fn whole(d: &Drawing, place: Bounds<Pixels>, one: f32) -> f32 {
        let (w, h) = (f32::from(place.size.width), f32::from(place.size.height));
        let room = (w - 56. * one).max(40.).min(w) / d.wide;
        // what hangs over the lower edge hides nothing
        room.min((h - 150. * one).max(40.).min(h) / d.high)
            .min(2.4 * one)
    }
    fn turn(&self, d: &Drawing, k: u64, place: Bounds<Pixels>, one: f32) -> Turn {
        self.place.set(place);
        let scale = self.scale.unwrap_or_else(|| Sight::whole(d, place, one));
        let ms = if self.glides { 260. } else { 0. };
        let go = |what: &str, to: f32| motion::go(key((k, what)), to, ms, Ease::Out);
        // twice as large and half as large are equally far
        let scale = go("scale", scale.ln()).exp();
        let off = point(go("x", self.off.x), go("y", self.off.y));
        let half = point(d.wide, d.high) * (scale / 2.);
        Turn {
            at: place.center() + (off - half).map(px),
            scale,
        }
    }
}

/// How a part of it stands right now.
struct Turn {
    at: Point<Pixels>,
    scale: f32,
}
impl Turn {
    fn on(&self, p: Point<f32>) -> Point<Pixels> {
        self.at + point(px(p.x * self.scale), px(p.y * self.scale))
    }
}

impl Element for Plate {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        if self.sight.is_some() {
            style.size.height = relative(1.).into();
            return (window.request_layout(style, [], cx), ());
        }
        let (wide, high) = (self.drawing.wide, self.drawing.high);
        let (was, part) = self.was;
        let id = window.request_measured_layout(style, move |known, room, window, _| {
            let one = window.rem_size() / 16.;
            let w = known.width.unwrap_or(match room.width {
                AvailableSpace::Definite(w) => w,
                _ => one * wide,
            });
            let high = high * fits(wide, high, w / one);
            size(w, one * (was + (high - was) * part))
        });
        (id, ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Hitbox {
        window.insert_hitbox(b, HitboxBehavior::Normal)
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let d = self.drawing.clone();
        let one = f32::from(window.rem_size()) / 16.;
        let turn = match &self.sight {
            Some(s) => s.turn(&d, self.k, b, one),
            None => {
                let scale = one * fits(d.wide, d.high, f32::from(b.size.width) / one);
                let left = (b.size.width - px(d.wide * scale)) / 2.;
                Turn {
                    at: point(b.left() + left, b.top()),
                    scale,
                }
            }
        };
        let l = look(cx);
        self.pointer(&turn, hitbox, window);
        words::sought_in(&self.source, b, window, cx);
        window.with_content_mask(Some(ContentMask { bounds: b }), |window| {
            self.all(&d, &turn, &l, window, cx)
        })
    }
}

/// How much smaller it gets for its place. Too small is not read by anybody: then there is more to the side.
pub const LEAST: f32 = 0.62;
fn fits(wide: f32, high: f32, room: f32) -> f32 {
    (room / wide).min(820. / high).clamp(LEAST, 1.)
}

impl Plate {
    fn pointer(&self, t: &Turn, hitbox: &Hitbox, window: &mut Window) {
        if self.drawing.ties.is_empty() || self.drawing.parts.len() > MANY {
            return;
        }
        let over = |p: Point<Pixels>, d: &Drawing, at: Point<Pixels>, scale: f32| {
            let p = (p - at).map(|n| f32::from(n) / scale);
            d.knots
                .iter()
                .enumerate()
                .filter(|(_, k)| k.at.contains(&p))
                .min_by(|a, b| {
                    let of = |k: &read::Knot| k.at.size.width * k.at.size.height;
                    of(a.1).total_cmp(&of(b.1))
                })
                .map(|(i, _)| i)
        };
        let now = if hitbox.is_hovered(window) && self.shown >= 1. {
            over(window.mouse_position(), &self.drawing, t.at, t.scale)
        } else {
            None
        };
        self.canvas.hot.set(now);
        let (d, hot, hitbox) = (
            self.drawing.clone(),
            self.canvas.hot.clone(),
            hitbox.clone(),
        );
        let (at, scale) = (t.at, t.scale);
        let view = window.current_view();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let now = if hitbox.is_hovered(window) {
                over(e.position, &d, at, scale)
            } else {
                None
            };
            if hot.get() != now {
                hot.set(now);
                cx.notify(view)
            }
        });
    }

    /// what belongs to the box under the pointer: itself, its lines, and what is at their other ends
    fn with(&self, hot: usize) -> (BTreeSet<usize>, BTreeSet<usize>) {
        let d = &self.drawing;
        let mut lines = BTreeSet::new();
        let mut all = d.knots[hot].parts.clone();
        for (with, ends) in d.ties.iter().filter(|t| t.1.contains(&hot)) {
            lines.extend(with);
            for e in ends {
                all.extend(&d.knots[*e].parts)
            }
        }
        all.extend(&lines);
        (all, lines)
    }

    fn all(&self, d: &Arc<Drawing>, t: &Turn, l: &Look, window: &mut Window, cx: &mut App) {
        let hot = self.canvas.hot.get().filter(|i| *i < d.knots.len());
        let lively = !d.ties.is_empty() && d.parts.len() <= MANY;
        let dim = if lively {
            motion::turn(key((self.k, "dim")), hot.is_some(), FADE, Ease::Out)
        } else {
            0.
        };
        let (near, lines) = hot.map(|h| self.with(h)).unwrap_or_default();
        let back = sheet(l);
        let mut kept = self.canvas.kept.borrow_mut();
        let place = (t.at, t.scale.to_bits());
        let same = kept.at == place && kept.with.as_ref().is_some_and(|w| Arc::ptr_eq(w, d));
        if !same {
            *kept = Kept {
                at: place,
                with: Some(d.clone()),
                paths: vec![None; d.parts.len()],
            }
        }
        let seen = window.content_mask().bounds;
        for (i, p) in d.parts.iter().enumerate() {
            let n = p.come(self.shown);
            if n <= 0. {
                continue;
            }
            let at = Bounds::from_corners(t.on(p.at.origin), t.on(p.at.bottom_right()));
            if !at.dilate(px(12.)).intersects(&seen) {
                continue;
            }
            // what has nothing to do with the one under the pointer steps back
            let (away, lit) = if dim > 0. {
                let part = |what: &str, on: bool| {
                    let k = key((self.k, what, i));
                    motion::go_from(k, 0., on as u8 as f32, FADE, Ease::Out)
                };
                (
                    part("away", hot.is_some() && !near.contains(&i)),
                    part("lit", lines.contains(&i)),
                )
            } else {
                (0., 0.)
            };
            let shade = |c: Hsla| {
                let c = mix(c, back.alpha(c.a), away * 0.72);
                let c = mix(c, l.accent.alpha(c.a), lit);
                c.alpha(c.a * Ease::Out.at(n * 1.6))
            };
            let grown = Ease::Back(1.4).at(n);
            let moves = |q: Point<f32>| {
                if n >= 1. {
                    return t.on(q);
                }
                let k = 0.82 + 0.18 * grown;
                t.on(p.middle + (q - p.middle) * k)
            };
            let on = |x: f64, y: f64| moves(point(x as f32, y as f32));
            match &p.shape {
                Shape::Area {
                    steps,
                    color,
                    even_odd,
                } => {
                    let path = kept.path(i, n >= 1., || area(steps, *even_odd, on));
                    window.paint_path(path, shade(*color))
                }
                Shape::Line {
                    steps,
                    color,
                    wide,
                    dash,
                    runs,
                } => {
                    let scale = t.scale;
                    let path = kept.path(i, n >= 1., || {
                        let wide = px((wide * scale).max(0.8));
                        let mut b = PathBuilder::stroke(wide).with_style(PathStyle::Stroke(
                            StrokeOptions {
                                line_width: wide.into(),
                                line_join: LineJoin::Round,
                                ..Default::default()
                            },
                        ));
                        if !dash.is_empty() {
                            let all: Vec<_> = dash.iter().map(|d| px(d * scale)).collect();
                            b = b.dash_array(&all)
                        }
                        if *runs && n < 1. {
                            // it is drawn from one end to the other
                            let all: Vec<_> = points(steps).iter().map(|q| t.on(*q)).collect();
                            let part = crate::marks::trim(&all, Ease::InOut.at(n));
                            if let Some(first) = part.first() {
                                b.move_to(*first)
                            }
                            part.iter().skip(1).for_each(|q| b.line_to(*q))
                        } else {
                            trace(steps, on, &mut b)
                        }
                        b.build().unwrap_or_else(|_| nothing())
                    });
                    window.paint_path(path, shade(*color))
                }
                Shape::Words {
                    text,
                    size: big,
                    runs,
                    color,
                    at: from,
                    before,
                } => {
                    let text: SharedString = text.clone().into();
                    let color = shade(*color);
                    let run = |len: usize, weight: FontWeight| TextRun {
                        len,
                        font: Font {
                            weight,
                            ..font(l.ui.clone())
                        },
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let mut all = vec![];
                    let mut done = 0;
                    for (r, w, slant) in runs {
                        if r.start > done {
                            all.push(run(r.start - done, FontWeight::MEDIUM))
                        }
                        // the font has no slanted letters
                        let w = if *slant { w.0.max(600.) } else { w.0 };
                        all.push(run(r.len(), FontWeight(w)));
                        done = r.end
                    }
                    if done < text.len() {
                        all.push(run(text.len() - done, FontWeight::MEDIUM))
                    }
                    let big = px(big * t.scale);
                    let line = window
                        .text_system()
                        .shape_line(text.clone(), big, &all, None);
                    let p = moves(*from);
                    let left = p.x - line.width * *before;
                    words::lit_word(
                        &text,
                        Bounds::new(
                            point(left, p.y - line.ascent),
                            size(line.width, line.ascent + line.descent),
                        ),
                        window,
                        cx,
                    );
                    let _ = line.paint(
                        point(left, p.y - line.ascent),
                        line.ascent + line.descent,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
        }
    }
}

fn nothing() -> Path {
    PathBuilder::fill().build().expect("an empty path")
}
fn area(steps: &[Step], even_odd: bool, at: impl Fn(f64, f64) -> Point<Pixels>) -> Path {
    let rule = if even_odd {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    };
    let mut b = PathBuilder::fill().with_style(PathStyle::Fill(FillOptions { fill_rule: rule }));
    trace(steps, at, &mut b);
    b.build().unwrap_or_else(|_| nothing())
}

// ── seen large ──

type Large = Rc<dyn Fn(SharedString, &mut Window, &mut App)>;
struct Opens(Large);
impl Global for Opens {}
/// What is done when somebody wants to see a diagram large: a window has a place for it.
pub fn on_large(cx: &mut App, f: impl Fn(SharedString, &mut Window, &mut App) + 'static) {
    cx.set_global(Opens(Rc::new(f)))
}
pub fn large(source: SharedString, window: &mut Window, cx: &mut App) {
    if let Some(f) = cx.try_global::<Opens>().map(|o| o.0.clone()) {
        f(source, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn it_is_called_by_its_kind() {
        for (source, name) in [
            ("flowchart LR\n A-->B", "flowchart"),
            ("graph TD;A-->B", "flowchart"),
            ("\n%% a note\n  sequenceDiagram\n A->>B: x", "sequence"),
            ("---\ntitle: x\n---\nstateDiagram-v2\n", "states"),
            ("%%{init: {}}%%\nxychart-beta", "chart"),
            ("", "diagram"),
            ("---\ntitle: x", "diagram"),
        ] {
            assert_eq!(kind(source), name, "{source}")
        }
    }
    #[test]
    fn it_gets_smaller_only_as_long_as_it_can_be_read() {
        assert_eq!(fits(400., 300., 700.), 1.);
        assert_eq!(fits(1000., 300., 700.), 0.7);
        assert_eq!(fits(4000., 300., 700.), LEAST);
        // neither is it higher than a window
        assert!(fits(400., 1000., 700.) < 0.9);
    }
}
