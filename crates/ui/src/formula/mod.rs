//! Formulas in LaTeX. They are laid out in ems and painted as outlines, so they look the same on every system: the
//! fonts they need have no letter `m`, and some systems take no such font
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::panic::catch_unwind;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui::*;
use ratex_font::{FontId as Face, katex_ttf_glyph_char};
use ratex_layout::layout_box::BoxContent;
use ratex_layout::{FallbackGlyphMetrics, LayoutOptions, layout_with_fallback_metrics};
use ratex_types::color::Color;
use ratex_types::display_item::DisplayItem;
use ratex_types::math_style::MathStyle;
use ratex_types::path_command::PathCommand as Step;
use ttf_parser::OutlineBuilder;

use crate::look::Look;
use crate::motion::key;

pub mod find;

/// A formula is a little larger than the words around it: its letters are low.
pub const SIZE: f32 = 1.14;

/// what is painted, in ems: to the right, and down from the line the letters stand on
#[derive(Debug)]
enum Shape {
    Outline(Vec<Step>),
    Stroke(Vec<Step>),
    Line {
        y: f32,
        wide: f32,
        thick: f32,
        dashed: bool,
    },
    Box {
        y: f32,
        wide: f32,
        high: f32,
    },
    /// a letter that none of our fonts has
    Letter {
        y: f32,
        size: f32,
        letter: char,
    },
}
#[derive(Debug)]
struct Part {
    x: f32,
    /// nothing is the ink of the text
    color: Option<Rgba>,
    shape: Shape,
}

#[derive(Debug)]
pub struct Formula {
    pub wide: f32,
    /// above the line the letters stand on, and below it
    pub high: f32,
    pub deep: f32,
    parts: Vec<Part>,
    /// where a line may end: after a sign that stands between two things
    cuts: Vec<f32>,
}

// ── laying it out ──

/// The fonts by their names. What is in none of them is looked for in the font of the window.
static FACES: LazyLock<HashMap<&'static str, ttf_parser::Face<'static>>> = LazyLock::new(|| {
    use Face::*;
    let all = [
        AmsRegular,
        CaligraphicRegular,
        FrakturRegular,
        FrakturBold,
        MainBold,
        MainBoldItalic,
        MainItalic,
        MainRegular,
        MathBoldItalic,
        MathItalic,
        SansSerifBold,
        SansSerifItalic,
        SansSerifRegular,
        ScriptRegular,
        Size1Regular,
        Size2Regular,
        Size3Regular,
        Size4Regular,
        TypewriterRegular,
    ];
    all.into_iter()
        .filter_map(|id| {
            let bytes = ratex_katex_fonts::ttf_bytes(&format!("KaTeX_{id}.ttf"))?;
            // they are a part of the program and live as long as it does
            let Cow::Borrowed(bytes) = bytes else {
                return None;
            };
            Some((id.as_str(), ttf_parser::Face::parse(bytes, 0).ok()?))
        })
        .chain(
            crate::assets::font("VelaSans-Medium.ttf")
                .and_then(|f| ttf_parser::Face::parse(f, 0).ok())
                .map(|f| (OWN, f)),
        )
        .collect()
});
const OWN: &str = "own";
/// The letters of the window are larger than those of the formulas.
const OWN_SIZE: f64 = 0.88;

/// It writes down the outline of letters.
pub(crate) struct Pen {
    pub steps: Vec<Step>,
    x: f64,
    y: f64,
    k: f64,
}
impl Pen {
    /// `k` is how large a unit of the font is.
    pub fn new(x: f64, y: f64, k: f64) -> Pen {
        Pen {
            steps: vec![],
            x,
            y,
            k,
        }
    }
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        (self.x + x as f64 * self.k, self.y - y as f64 * self.k)
    }
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.steps.push(Step::MoveTo { x, y })
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.steps.push(Step::LineTo { x, y })
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.at(x1, y1), self.at(x, y));
        self.steps.push(Step::QuadTo { x1, y1, x, y })
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
        self.steps.push(Step::CubicTo {
            x1,
            y1,
            x2,
            y2,
            x,
            y,
        })
    }
    fn close(&mut self) {
        self.steps.push(Step::Close)
    }
}

/// The outlines of a text, and how wide it is.
pub(crate) fn glyphs(face: &ttf_parser::Face, text: &str, pen: &mut Pen) -> f32 {
    let from = pen.x;
    for c in text.chars() {
        let glyph = face.glyph_index(c).unwrap_or_default();
        face.outline_glyph(glyph, pen);
        pen.x += face.glyph_hor_advance(glyph).unwrap_or(0) as f64 * pen.k
    }
    (pen.x - from) as f32
}
/// The outline of a letter, of the font that is asked for or of ours.
fn outline(font: &str, code: u32, x: f64, y: f64, size: f64) -> Option<Vec<Step>> {
    let draw = |face: &ttf_parser::Face, c: char, size: f64| {
        let glyph = face.glyph_index(c)?;
        let mut pen = Pen::new(x, y, size / face.units_per_em() as f64);
        face.outline_glyph(glyph, &mut pen);
        Some(pen.steps)
    };
    let id = Face::parse(font).unwrap_or(Face::MainRegular);
    FACES
        .get(id.as_str())
        .and_then(|f| draw(f, katex_ttf_glyph_char(id, code), size))
        .or_else(|| draw(FACES.get(OWN)?, char::from_u32(code)?, size * OWN_SIZE))
}
/// How wide and how high the letters are that only the font of the window has.
fn others(tex: &str) -> HashMap<char, FallbackGlyphMetrics> {
    let Some(own) = FACES.get(OWN) else {
        return HashMap::new();
    };
    let main = FACES.get(Face::MainRegular.as_str());
    let k = OWN_SIZE / own.units_per_em() as f64;
    tex.chars()
        .filter(|c| !c.is_ascii() && main.is_none_or(|m| m.glyph_index(*c).is_none()))
        .filter_map(|c| {
            let g = own.glyph_index(c)?;
            let b = own.glyph_bounding_box(g)?;
            Some((
                c,
                FallbackGlyphMetrics {
                    width: own.glyph_hor_advance(g)? as f64 * k,
                    height: (b.y_max as f64 * k).max(0.),
                    depth: (-b.y_min as f64 * k).max(0.),
                },
            ))
        })
        .collect()
}

fn moved(steps: &[Step], dx: f64, dy: f64) -> Vec<Step> {
    steps
        .iter()
        .map(|s| match *s {
            Step::MoveTo { x, y } => Step::MoveTo {
                x: x + dx,
                y: y + dy,
            },
            Step::LineTo { x, y } => Step::LineTo {
                x: x + dx,
                y: y + dy,
            },
            Step::QuadTo { x1, y1, x, y } => Step::QuadTo {
                x1: x1 + dx,
                y1: y1 + dy,
                x: x + dx,
                y: y + dy,
            },
            Step::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => Step::CubicTo {
                x1: x1 + dx,
                y1: y1 + dy,
                x2: x2 + dx,
                y2: y2 + dy,
                x: x + dx,
                y: y + dy,
            },
            Step::Close => Step::Close,
        })
        .collect()
}

impl Formula {
    pub fn new(tex: &str, wide: bool) -> Option<Formula> {
        // a mistake in the library must not take the window with it
        catch_unwind(|| Self::laid(tex, wide)).ok().flatten()
    }
    fn laid(tex: &str, wide: bool) -> Option<Formula> {
        let nodes = ratex_parser::parse(tex).ok()?;
        let options = LayoutOptions {
            style: if wide {
                MathStyle::Display
            } else {
                MathStyle::Text
            },
            ..Default::default()
        };
        let all = layout_with_fallback_metrics(&nodes, &options, Arc::new(others(tex)));
        ratex_layout::validate_layout(&all).ok()?;
        let mut cuts = vec![];
        if let BoxContent::HBox(v) = &all.content {
            // a sign has the same space on both sides, and the line may end after the second one
            let (mut x, mut before) = (0., None);
            for (i, b) in v.iter().enumerate() {
                x += b.width;
                if matches!(b.content, BoxContent::Kern) && b.width >= 0.2 {
                    if b.width > 0.9 || before.is_some_and(|n| i - n == 2) {
                        cuts.push(x as f32);
                        before = None
                    } else {
                        before = Some(i)
                    }
                }
            }
            cuts.retain(|c| *c < all.width as f32 - 0.1)
        }
        let list = ratex_layout::to_display_list(&all);
        let base = list.height;
        let ink = |c: &Color| (*c != Color::BLACK).then_some(rgba_of(c));
        let parts = list
            .items
            .iter()
            .map(|i| match i {
                DisplayItem::GlyphPath {
                    x,
                    y,
                    scale,
                    font,
                    char_code,
                    color,
                } => Part {
                    x: *x as f32,
                    color: ink(color),
                    shape: match outline(font, *char_code, *x, y - base, *scale) {
                        Some(steps) => Shape::Outline(steps),
                        None => Shape::Letter {
                            y: (y - base) as f32,
                            size: *scale as f32,
                            letter: char::from_u32(*char_code).unwrap_or('\u{fffd}'),
                        },
                    },
                },
                DisplayItem::Line {
                    x,
                    y,
                    width,
                    thickness,
                    color,
                    dashed,
                } => Part {
                    x: *x as f32,
                    color: ink(color),
                    shape: Shape::Line {
                        y: (y - base) as f32,
                        wide: *width as f32,
                        thick: *thickness as f32,
                        dashed: *dashed,
                    },
                },
                DisplayItem::Rect {
                    x,
                    y,
                    width,
                    height,
                    color,
                } => Part {
                    x: *x as f32,
                    color: Some(rgba_of(color)),
                    shape: Shape::Box {
                        y: (y - base) as f32,
                        wide: *width as f32,
                        high: *height as f32,
                    },
                },
                DisplayItem::Path {
                    x,
                    y,
                    commands,
                    fill,
                    color,
                } => {
                    let steps = moved(commands, *x, y - base);
                    Part {
                        x: *x as f32,
                        color: ink(color),
                        shape: if *fill {
                            Shape::Outline(steps)
                        } else {
                            Shape::Stroke(steps)
                        },
                    }
                }
            })
            .collect();
        let it = Formula {
            wide: list.width as f32,
            high: list.height as f32,
            deep: list.depth as f32,
            parts,
            cuts,
        };
        let sane = |n: f32| n.is_finite() && n < 2000.;
        (sane(it.wide) && sane(it.high) && sane(it.deep) && it.wide > 0.).then_some(it)
    }

    /// The pieces that stay together when a line ends: from where to where, in ems.
    pub fn pieces(&self) -> Vec<Range<f32>> {
        let ends = self.cuts.iter().copied().chain([self.wide]);
        ends.scan(0., |from, to| Some(std::mem::replace(from, to)..to))
            .collect()
    }

    fn of(&self, piece: usize) -> impl Iterator<Item = &Part> {
        let from = if piece == 0 {
            f32::MIN
        } else {
            self.cuts.get(piece - 1).map_or(f32::MAX, |x| x - 0.01)
        };
        let to = self.cuts.get(piece).map_or(f32::MAX, |x| x - 0.01);
        self.parts.iter().filter(move |p| p.x >= from && p.x < to)
    }

    /// `from` is where the piece begins on the line the letters stand on, and `em` how large an em is.
    pub fn paint(
        &self,
        piece: usize,
        from: Point<Pixels>,
        em: Pixels,
        ink: Hsla,
        window: &mut Window,
        cx: &mut App,
    ) {
        let start = piece.checked_sub(1).map_or(0., |i| self.cuts[i]);
        let screen = window.scale_factor();
        // a thin line stands on whole points of the screen, or it is grey
        let whole = |p: Pixels| px((f32::from(p) * screen).round() / screen);
        let from = point(from.x - em * start, whole(from.y));
        let at = |x: f64, y: f64| from + point(em * x as f32, em * y as f32);
        // all that has one colour is one shape
        let mut inks: Vec<(Hsla, PathBuilder)> = vec![];
        for p in self.of(piece) {
            let color = shade(p.color, matches!(p.shape, Shape::Box { .. }), ink, cx);
            let b = at(p.x as f64, 0.);
            match &p.shape {
                Shape::Line {
                    y,
                    wide,
                    thick,
                    dashed,
                } => {
                    let high = whole(em * *thick).max(px(1. / screen));
                    let top = whole(b.y + em * *y - high / 2.);
                    let (n, w) = if *dashed {
                        ((wide / (6. * thick)).ceil() as usize, em * *thick * 3.)
                    } else {
                        (1, em * *wide)
                    };
                    for i in 0..n.clamp(1, 400) {
                        let o = point(b.x + w * 2. * i as f32, top);
                        window.paint_quad(fill(Bounds::new(o, size(w, high)), color))
                    }
                }
                Shape::Box { y, wide, high } => window.paint_quad(fill(
                    Bounds::new(
                        point(b.x, b.y + em * *y),
                        size(
                            (em * *wide).max(px(1. / screen)),
                            (em * *high).max(px(1. / screen)),
                        ),
                    ),
                    color,
                )),
                Shape::Outline(steps) => {
                    let i = inks
                        .iter()
                        .position(|(c, _)| *c == color)
                        .unwrap_or_else(|| {
                            let all = PathStyle::Fill(FillOptions {
                                fill_rule: FillRule::NonZero,
                            });
                            inks.push((color, PathBuilder::fill().with_style(all)));
                            inks.len() - 1
                        });
                    trace(steps, at, &mut inks[i].1)
                }
                Shape::Stroke(steps) => {
                    let mut b = PathBuilder::stroke((em * 0.04).max(px(1. / screen)));
                    trace(steps, at, &mut b);
                    if let Ok(b) = b.build() {
                        window.paint_path(b, color)
                    }
                }
                Shape::Letter { y, size: k, letter } => {
                    let t: SharedString = letter.to_string().into();
                    let run = TextRun {
                        len: t.len(),
                        font: window.text_style().font(),
                        color,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(t, em * *k, &[run], None);
                    let top = b.y + em * *y - line.ascent;
                    let _ = line.paint(
                        point(b.x, top),
                        line.ascent + line.descent,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
            }
        }
        for (color, b) in inks {
            if let Ok(b) = b.build() {
                window.paint_path(b, color)
            }
        }
    }
}

pub(crate) fn trace(steps: &[Step], at: impl Fn(f64, f64) -> Point<Pixels>, b: &mut PathBuilder) {
    for s in steps {
        match *s {
            Step::MoveTo { x, y } => b.move_to(at(x, y)),
            Step::LineTo { x, y } => b.line_to(at(x, y)),
            Step::QuadTo { x1, y1, x, y } => b.curve_to(at(x, y), at(x1, y1)),
            Step::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => b.cubic_bezier_to(at(x, y), at(x1, y1), at(x2, y2)),
            Step::Close => b.close(),
        }
    }
}
fn rgba_of(c: &Color) -> Rgba {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}
/// A colour of its own is moved to where it can be read on what is behind it.
fn shade(own: Option<Rgba>, boxed: bool, ink: Hsla, cx: &App) -> Hsla {
    own.map_or(ink, |c| readable(c, boxed, cx.global::<Look>().dark))
}
fn readable(c: Rgba, boxed: bool, dark: bool) -> Hsla {
    let c = Hsla::from(c);
    if boxed {
        return c.alpha(c.a * 0.35);
    }
    Hsla {
        l: if dark { c.l.max(0.66) } else { c.l.min(0.45) },
        ..c
    }
}

// ── for those who paint it elsewhere ──

/// A piece of a formula without a window, in ems: to the right from where the piece begins, and down from the line
/// the letters stand on. Nothing as a colour is the ink of the text.
#[derive(Debug, PartialEq)]
pub enum Plain {
    Area {
        steps: Vec<Step>,
        color: Option<Hsla>,
    },
    Line {
        steps: Vec<Step>,
        wide: f32,
        color: Option<Hsla>,
    },
    /// a letter that none of our fonts has
    Letter {
        x: f32,
        y: f32,
        size: f32,
        letter: char,
        color: Option<Hsla>,
    },
}
impl Formula {
    pub fn plain(&self, piece: usize, dark: bool) -> Vec<Plain> {
        let start = piece.checked_sub(1).map_or(0., |i| self.cuts[i]);
        // all that has one colour is one shape
        let mut inks: Vec<(Option<Hsla>, Vec<Step>)> = vec![];
        let mut out = vec![];
        for p in self.of(piece) {
            let boxed = matches!(p.shape, Shape::Box { .. });
            let color = p.color.map(|c| readable(c, boxed, dark));
            let x = p.x - start;
            let mut area = |steps: Vec<Step>| match inks.iter_mut().find(|i| i.0 == color) {
                Some(i) => i.1.extend(steps),
                None => inks.push((color, steps)),
            };
            match &p.shape {
                Shape::Outline(s) => area(moved(s, -start as f64, 0.)),
                Shape::Box { y, wide, high } => area(oblong(x, *y, *wide, *high)),
                Shape::Line {
                    y,
                    wide,
                    thick,
                    dashed,
                } => {
                    let (n, w) = if *dashed {
                        ((wide / (6. * thick)).ceil() as usize, thick * 3.)
                    } else {
                        (1, *wide)
                    };
                    let bit = |i| oblong(x + w * 2. * i as f32, y - thick / 2., w, *thick);
                    area((0..n.clamp(1, 400)).flat_map(bit).collect())
                }
                Shape::Stroke(s) => out.push(Plain::Line {
                    steps: moved(s, -start as f64, 0.),
                    wide: 0.04,
                    color,
                }),
                Shape::Letter { y, size, letter } => out.push(Plain::Letter {
                    x,
                    y: *y,
                    size: *size,
                    letter: *letter,
                    color,
                }),
            }
        }
        let areas = inks
            .into_iter()
            .map(|(color, steps)| Plain::Area { steps, color });
        areas.chain(out).collect()
    }
}
fn oblong(x: f32, y: f32, wide: f32, high: f32) -> Vec<Step> {
    let (x, y, r, b) = (x as f64, y as f64, (x + wide) as f64, (y + high) as f64);
    vec![
        Step::MoveTo { x, y },
        Step::LineTo { x: r, y },
        Step::LineTo { x: r, y: b },
        Step::LineTo { x, y: b },
        Step::Close,
    ]
}
// ── which one it is ──

/// The formula, laid out once. Nothing when it cannot be read.
pub fn formula(tex: &str, wide: bool) -> Option<Rc<Formula>> {
    thread_local! {
        static DONE: RefCell<HashMap<u64, Option<Rc<Formula>>>> = RefCell::default();
    }
    let k = key((tex, wide));
    if let Some(x) = DONE.with_borrow(|d| d.get(&k).cloned()) {
        return x;
    }
    let x = Formula::new(tex, wide).map(Rc::new);
    DONE.with_borrow_mut(|d| {
        if d.len() > 2000 {
            d.clear()
        }
        d.insert(k, x.clone())
    });
    x
}
/// As much of a formula as can be read while it is being written.
pub fn so_far(tex: &str) -> Option<Rc<Formula>> {
    thread_local! {
        /// the last one that could be read, with the text it was made of
        static LAST: RefCell<Option<(String, Rc<Formula>)>> = const { RefCell::new(None) };
    }
    let mut t = tex;
    for _ in 0..12 {
        if let Some(f) = Formula::new(&closed(t), true) {
            let f = Rc::new(f);
            LAST.set(Some((tex.into(), f.clone())));
            return Some(f);
        }
        // without the last sign, or the last command
        let n = t.trim_end().char_indices().next_back()?.0;
        let word = t[..n].trim_end_matches(|c: char| c.is_ascii_alphabetic());
        t = word.strip_suffix('\\').unwrap_or(&t[..n])
    }
    LAST.with_borrow(|l| {
        l.as_ref()
            .filter(|(t, _)| tex.starts_with(t.as_str()))
            .map(|l| l.1.clone())
    })
}
/// With an end for all that was begun.
fn closed(tex: &str) -> String {
    let mut ends = vec![];
    let mut i = 0;
    while let Some(c) = tex[i..].chars().next() {
        i += c.len_utf8();
        match c {
            '{' => ends.push("}".to_string()),
            '}' => {
                ends.pop();
            }
            '\\' => {
                let rest = &tex[i..];
                let n = rest
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                match &rest[..n] {
                    "begin" => {
                        if let Some((name, _)) =
                            rest[n..].strip_prefix('{').and_then(|r| r.split_once('}'))
                        {
                            ends.push(format!("\\end{{{name}}}"));
                            i += n + name.len() + 2;
                            continue;
                        }
                    }
                    "end" => {
                        ends.pop();
                        if let Some(at) = rest.find('}') {
                            i += at + 1;
                            continue;
                        }
                    }
                    "left" => ends.push("\\right.".into()),
                    "right" => {
                        ends.pop();
                    }
                    _ => {}
                }
                i += n.max(rest.chars().next().map_or(0, char::len_utf8))
            }
            _ => {}
        }
    }
    let mut out = tex.trim_end().trim_end_matches(['^', '_', '&']).to_string();
    out.extend(ends.into_iter().rev());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_models_write_is_laid_out() {
        for t in [
            r"E = mc^2",
            r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2}",
            r"\int_{-\infty}^{\infty} e^{-x^2}\,dx = \sqrt{\pi}",
            r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
            r"\begin{aligned} x &= 1 \\ y &= 2 \end{aligned}",
            r"f(x) = \begin{cases} 1 & \text{если } x > 0 \\ 0 & \text{otherwise} \end{cases}",
            r"\ce{2H2 + O2 -> 2H2O}",
            r"\mathbb{R}, \mathcal{L}, \mathfrak{g}, \mathscr{F}, \mathbf{v}, \hat{x}, \vec{v}",
            r"\underbrace{a+b}_{c} \xrightarrow{f} \left\{ \frac{1}{2} \right\}",
            r"\color{red}{x} + \boxed{y}",
            r"\nabla \cdot \vec{E} = \frac{\rho}{\varepsilon_0} \tag{1}",
        ] {
            let f = Formula::new(t, true).unwrap_or_else(|| panic!("{t}"));
            assert!(f.wide > 0.5 && f.high > 0.3 && !f.parts.is_empty(), "{t}");
            let n: usize = (0..f.pieces().len()).map(|i| f.of(i).count()).sum();
            assert_eq!(n, f.parts.len(), "every part is in one piece: {t}");
        }
        assert!(Formula::new(r"\nothing x", true).is_none());
        assert!(Formula::new("", true).is_none());
        for t in [
            "{".repeat(3000),
            r"\frac".repeat(900),
            r"\left(".repeat(500),
            format!("x{}", "^{x".repeat(900)),
            r"\def\a{\a\a}\a".into(),
            r"\rule{1e9em}{1e9em}".into(),
            "\u{0}\u{fdd0}".into(),
        ] {
            Formula::new(&t, true);
            so_far(&t);
        }
    }

    #[test]
    fn it_is_told_to_others_as_shapes() {
        let f = Formula::new(r"\frac{a}{b} + \color{red}{x}", true).unwrap();
        let all: Vec<_> = (0..f.pieces().len()).map(|i| f.plain(i, true)).collect();
        assert_eq!(all.len(), 2);
        // the letters and the line between them have one ink
        assert!(matches!(&all[0][..], [Plain::Area { color: None, .. }]));
        assert!(matches!(&all[1][..], [Plain::Area { color: Some(c), .. }] if c.l > 0.6));
        // a piece begins at its own left end
        let Plain::Area { steps, .. } = &all[1][0] else {
            unreachable!()
        };
        assert!(matches!(steps[0], Step::MoveTo { x, .. } if (0.0..1.0).contains(&x)));
    }

    #[test]
    fn letters_of_the_window_help_out() {
        let f = Formula::new(r"\text{если}", false).unwrap();
        assert!(f.parts.iter().all(|p| matches!(p.shape, Shape::Outline(_))));
        // as wide as the letters are, not as one that nobody knows
        assert!((1.6..2.3).contains(&f.wide), "{}", f.wide);
    }

    #[test]
    fn a_line_ends_after_a_sign() {
        let f = Formula::new("a = b + c", false).unwrap();
        let p = f.pieces();
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].start, p[2].end), (0., f.wide));
        assert_eq!(f.of(0).count(), 2);
        assert_eq!(f.of(2).count(), 1);
        assert_eq!(Formula::new("-x", false).unwrap().pieces().len(), 1);
    }

    #[test]
    fn what_is_being_written_is_shown_as_far_as_it_goes() {
        let all = r"\begin{aligned} f(x) &= \left( \frac{a}{\sqrt{b}} \right)^2 \\ &= \text{so} \end{aligned}";
        let mut wide = 0.;
        for (i, _) in all.char_indices().skip(1) {
            match so_far(&all[..i]) {
                Some(f) => wide = f.wide,
                // a command that is not whole yet does not make it vanish
                None => assert_eq!(wide, 0., "{}", &all[..i]),
            }
        }
        assert!(wide > 3.);
        assert_eq!(closed(r"\frac{a}{b"), r"\frac{a}{b}");
        assert_eq!(closed(r"\left( x_"), r"\left( x\right.");
    }
}
