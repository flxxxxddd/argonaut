//! A diagram of Mermaid becomes shapes. `merman` decides where everything stands, `usvg` says what its picture
//! consists of, and the window paints that itself: in its own colours, with its own letters and bit by bit
use std::collections::BTreeSet;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui::{Bounds, FontWeight, Hsla, Point, Rgba, bounds, point, size};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};
use merman::{MermaidConfig, OperationControl, Renderer};
use ratex_types::path_command::PathCommand as Step;
use serde_json::json;
use usvg::tiny_skia_path::{PathSegment, Transform};

use crate::assets;
use crate::formula::{Pen, glyphs};
use crate::look::{Look, mix, tint};

/// the size of the letters a diagram is made for
pub const LETTERS: f32 = 13.;
/// longer than that it is a picture of nothing
pub const LONG: usize = 60_000;
/// how much of the accent is in what lies around several boxes
const AROUND: f32 = 0.06;

/// what a diagram gets from the window
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub dark: bool,
    round: f32,
    back: Hsla,
    card: Hsla,
    ink: Hsla,
    muted: Hsla,
    line: Hsla,
    accent: Hsla,
    amber: Hsla,
    danger: Hsla,
}
impl Dress {
    pub fn new(l: &Look) -> Dress {
        let back = sheet(l);
        Dress {
            dark: l.dark,
            round: l.round(10.),
            back,
            card: if l.dark {
                mix(back, l.fg, 0.07)
            } else {
                mix(back, gpui::white(), 0.85)
            },
            ink: l.fg,
            muted: l.muted,
            line: {
                // a line that is hard to see on what lies around some of the boxes would be drawn once more in black
                let under = mix(back, l.accent, AROUND);
                (8..20)
                    .map(|n| mix(back, l.fg, n as f32 / 20.))
                    .find(|c| contrast(*c, under) > 3.3)
                    .unwrap_or(l.fg)
            },
            accent: l.accent,
            amber: l.amber,
            danger: l.danger_ink,
        }
    }
    fn theme(&self) -> String {
        let soft = |c: Hsla, n: f32| mix(self.back, c, n);
        let tone = if self.dark { "dark" } else { "light" };
        json!({
            "schema_version": 2, "id": "argonaut", "name": "Argonaut", "description": "the colours of the window",
            "category": "custom", "default_appearance": tone,
            "typography": {
                "sans": ["Vela Sans", "sans-serif"], "mono": ["Vela Sans", "monospace"],
                "body_family": "sans", "title_family": "sans", "code_family": "sans",
                "base_size_px": LETTERS, "title_weight": 600, "label_weight": 500,
            },
            "form": {
                "density": "balanced", "radius": self.round, "container_radius": self.round * 1.4,
                "stroke_width": 1, "connector_width": 1.5, "edge_style": "curved", "marker_style": "stealth",
                "edge_label_bg": "canvas", "elevation": "flat",
            },
            "appearances": {tone: {
                "seed": {
                    "canvas": hex(self.back), "surface": hex(self.card), "ink": hex(self.ink),
                    "accent": hex(self.accent), "callout": hex(soft(self.amber, 0.2)),
                    "warn": hex(self.amber), "danger": hex(self.danger),
                },
                "roles": {
                    "surface.container": hex(soft(self.accent, AROUND)),
                    "surface.emphasis": hex(soft(self.accent, if self.dark { 0.24 } else { 0.16 })),
                    "stroke.border": hex(soft(self.accent, 0.5)), "stroke.connector": hex(self.line),
                    "text.muted": hex(self.muted), "text.title": hex(self.ink), "text.callout": hex(self.ink),
                },
            }},
        })
        .to_string()
    }
}
/// What a diagram lies on. Labels hide the lines under them, so nothing shines through it.
pub fn sheet(l: &Look) -> Hsla {
    let back = tint(l.bg.alpha(1.), l.bg_alt);
    mix(back, l.bg.alpha(1.), if l.glass { 0.4 } else { 0. }).alpha(1.)
}
fn hex(c: Hsla) -> String {
    let c = Rgba::from(c);
    let n = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    format!("#{:02X}{:02X}{:02X}", n(c.r), n(c.g), n(c.b))
}

// ── what is painted ──

#[derive(Debug, PartialEq)]
pub enum Shape {
    Area {
        steps: Vec<Step>,
        color: Hsla,
        even_odd: bool,
    },
    Line {
        steps: Vec<Step>,
        color: Hsla,
        wide: f32,
        dash: Vec<f32>,
        /// it does not come back to where it began, so it can be drawn from one end to the other
        runs: bool,
    },
    Words {
        text: String,
        size: f32,
        /// where pieces of it have a weight or a slant of their own
        runs: Vec<(Range<usize>, FontWeight, bool)>,
        color: Hsla,
        /// the line the letters stand on, and how much of them is before that place
        at: Point<f32>,
        before: f32,
    },
}
#[derive(Debug)]
pub struct Part {
    pub shape: Shape,
    pub at: Bounds<f32>,
    /// when it comes, 0 to 1, and when it is all there
    pub from: f32,
    pub to: f32,
    /// what it grows out of
    pub middle: Point<f32>,
}
impl Part {
    /// How much of it is there when so much of the whole has come.
    pub fn come(&self, shown: f32) -> f32 {
        ((shown - self.from) / (self.to - self.from).max(0.001)).clamp(0., 1.)
    }
}
/// a box with what is in it
#[derive(Debug)]
pub struct Knot {
    pub at: Bounds<f32>,
    pub parts: BTreeSet<usize>,
}
#[derive(Debug)]
pub struct Drawing {
    pub wide: f32,
    pub high: f32,
    pub parts: Vec<Part>,
    pub knots: Vec<Knot>,
    /// a line with its heads and its label, and the boxes it holds together
    pub ties: Vec<(BTreeSet<usize>, [usize; 2])>,
}

fn control(most: Duration) -> OperationControl {
    OperationControl::new().with_deadline(most)
}

/// It is laid out with the letters of the window, or not at all: the reason is for the one who reads the answer.
pub fn read(source: &str, dress: &Dress, most: Duration) -> Result<Drawing, String> {
    if source.len() > LONG {
        return Err("it is too long".into());
    }
    // a mistake in a library must not take the window with it
    catch_unwind(AssertUnwindSafe(|| made(source, dress, most)))
        .unwrap_or_else(|_| Err("it cannot be drawn".into()))
}
fn made(source: &str, dress: &Dress, most: Duration) -> Result<Drawing, String> {
    let tone = if dress.dark {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    let theme = ThemeCompiler::new()
        .compile_json(dress.theme().as_bytes(), Some(tone))
        .map_err(|e| e.to_string())?;
    let plain = json!({"htmlLabels": false});
    let flow = json!({"htmlLabels": false, "minNodeWidth": 44, "padding": 12, "nodeSpacing": 40, "rankSpacing": 44});
    // what a diagram asks for may not change how it looks here, and nothing it brings is run
    let site = json!({
        "look": "classic", "htmlLabels": false, "flowchart": flow, "class": plain, "state": plain,
        "secure": [
            "secure", "securityLevel", "startOnLoad", "maxTextSize", "maxEdges", "look", "theme", "themeVariables",
            "themeCSS", "fontFamily", "darkMode", "htmlLabels", "suppressErrorRendering", "dompurifyConfig",
        ],
    });
    let all = Renderer::builder()
        .with_site_config(MermaidConfig::from_value(site))
        .with_native_theme(ThemeSelection::compiled(theme))
        .with_line_width_measurer(|t, style| {
            let weight = style.font_weight.as_deref().unwrap_or("400");
            let weight = weight
                .parse()
                .unwrap_or(if weight == "bold" { 700. } else { 500. });
            Some(width(t, FontWeight(weight)) as f64 * style.font_size)
        })
        .build()
        .map_err(|e| e.to_string())?;
    let source = simple(source);
    let svg = all
        .render_svg_with(&source, all.default_svg_request(), control(most))
        .map_err(|e| reason(&e.to_string()))?;
    let tree = usvg::Tree::from_str(svg.svg(), &OPTIONS).map_err(|e| e.to_string())?;
    let mut out = Collected::default();
    out.group(tree.root());
    let all = tree.size();
    let drawing = out.done(all.width(), all.height());
    if drawing.parts.is_empty() {
        return Err("there is nothing in it".into());
    }
    Ok(drawing)
}
fn reason(e: &str) -> String {
    let e = e.lines().next().unwrap_or(e);
    let e = match e.split_once("): ") {
        Some((a, b)) if a.contains("parse error") => b,
        _ => e,
    };
    e.chars().take(160).collect()
}

/// Without what only a browser understands: a few tags around words, and the names of icons.
fn simple(source: &str) -> String {
    const TAGS: [&str; 12] = [
        "b", "i", "u", "s", "em", "strong", "small", "code", "span", "sub", "sup", "font",
    ];
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            let inner = rest[1..].trim_start_matches('/');
            let n = inner
                .find(|c: char| !c.is_ascii_alphanumeric())
                .unwrap_or(inner.len());
            let end = rest.find('>').filter(|e| !rest[..*e].contains('\n'));
            if let Some(end) = end
                && TAGS.contains(&inner[..n].to_ascii_lowercase().as_str())
                && inner[n..].starts_with(['>', ' ', '/'])
            {
                rest = &rest[end + 1..];
                continue;
            }
        }
        if c == 'f' && !out.ends_with(|c: char| c.is_alphanumeric()) {
            let icon = ["fa:fa-", "fas:fa-", "far:fa-", "fab:fa-"]
                .iter()
                .find_map(|p| rest.strip_prefix(p));
            if let Some(after) = icon {
                let n = after
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                    .unwrap_or(after.len());
                rest = after[n..].strip_prefix(' ').unwrap_or(&after[n..]);
                continue;
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..]
    }
    out
}

const FILES: [(f32, &str); 3] = [
    (500., "VelaSans-Medium.ttf"),
    (600., "VelaSans-SemiBold.ttf"),
    (700., "VelaSans-Bold.ttf"),
];
/// The letters of the window by their weight.
static FACES: LazyLock<Vec<(f32, ttf_parser::Face<'static>)>> = LazyLock::new(|| {
    FILES
        .iter()
        .filter_map(|(w, f)| Some((*w, ttf_parser::Face::parse(assets::font(f)?, 0).ok()?)))
        .collect()
});
fn face(weight: FontWeight) -> Option<&'static ttf_parser::Face<'static>> {
    FACES
        .iter()
        .min_by(|a, b| (a.0 - weight.0).abs().total_cmp(&(b.0 - weight.0).abs()))
        .map(|f| &f.1)
}
/// How wide a text is, in ems. What another font has to bring is guessed.
fn width(text: &str, weight: FontWeight) -> f32 {
    let Some(f) = face(weight) else {
        return text.chars().count() as f32 * 0.6;
    };
    let k = 1. / f.units_per_em() as f32;
    text.chars()
        .map(|c| {
            let own = f.glyph_index(c).and_then(|g| f.glyph_hor_advance(g));
            match own {
                Some(n) => n as f32 * k,
                None if c as u32 >= 0x1100 => 1.05,
                None => 0.62,
            }
        })
        .sum()
}

static OPTIONS: LazyLock<usvg::Options<'static>> = LazyLock::new(|| {
    let mut db = usvg::fontdb::Database::new();
    for (_, f) in FILES {
        if let Some(f) = assets::font(f) {
            db.load_font_data(f.to_vec())
        }
    }
    db.set_sans_serif_family("Vela Sans");
    db.set_serif_family("Vela Sans");
    db.set_monospace_family("Vela Sans");
    usvg::Options {
        font_family: "Vela Sans".into(),
        fontdb: Arc::new(db),
        // a diagram opens no files
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    }
});

// ── from the picture to shapes ──

#[derive(Default)]
struct Collected {
    parts: Vec<(Shape, Bounds<f32>)>,
}

fn rect(r: usvg::Rect) -> Bounds<f32> {
    bounds(point(r.x(), r.y()), size(r.width(), r.height()))
}
fn steps(path: &usvg::tiny_skia_path::Path, t: Transform) -> Option<Vec<Step>> {
    let path = path.clone().transform(t)?;
    Some(
        path.segments()
            .map(|s| match s {
                PathSegment::MoveTo(p) => Step::MoveTo {
                    x: p.x as f64,
                    y: p.y as f64,
                },
                PathSegment::LineTo(p) => Step::LineTo {
                    x: p.x as f64,
                    y: p.y as f64,
                },
                PathSegment::QuadTo(a, p) => Step::QuadTo {
                    x1: a.x as f64,
                    y1: a.y as f64,
                    x: p.x as f64,
                    y: p.y as f64,
                },
                PathSegment::CubicTo(a, b, p) => Step::CubicTo {
                    x1: a.x as f64,
                    y1: a.y as f64,
                    x2: b.x as f64,
                    y2: b.y as f64,
                    x: p.x as f64,
                    y: p.y as f64,
                },
                PathSegment::Close => Step::Close,
            })
            .collect(),
    )
}
fn paint(p: &usvg::Paint, opacity: f32) -> Option<Hsla> {
    let c = match p {
        usvg::Paint::Color(c) => *c,
        usvg::Paint::LinearGradient(g) => g.stops().first()?.color(),
        usvg::Paint::RadialGradient(g) => g.stops().first()?.color(),
        usvg::Paint::Pattern(_) => return None,
    };
    let n = |x: u8| x as f32 / 255.;
    let c: Hsla = Rgba {
        r: n(c.red),
        g: n(c.green),
        b: n(c.blue),
        a: opacity,
    }
    .into();
    (opacity > 0.01).then_some(c)
}
fn ends(steps: &[Step]) -> Option<(Point<f32>, Point<f32>)> {
    let of = |s: &Step| match *s {
        Step::MoveTo { x, y }
        | Step::LineTo { x, y }
        | Step::QuadTo { x, y, .. }
        | Step::CubicTo { x, y, .. } => Some(point(x as f32, y as f32)),
        Step::Close => None,
    };
    Some((of(steps.first()?)?, steps.iter().rev().find_map(of)?))
}

impl Collected {
    fn group(&mut self, g: &usvg::Group) {
        for n in g.children() {
            match n {
                usvg::Node::Group(g) if g.opacity().get() > 0.01 => self.group(g),
                usvg::Node::Path(p) if p.is_visible() => self.path(p),
                usvg::Node::Text(t) => self.text(t),
                _ => {}
            }
        }
    }
    fn path(&mut self, p: &usvg::Path) {
        let t = p.abs_transform();
        let Some(all) = steps(p.data(), t) else {
            return;
        };
        let at = rect(p.abs_bounding_box());
        if let Some(f) = p.fill()
            && let Some(color) = paint(f.paint(), f.opacity().get())
        {
            let shape = Shape::Area {
                steps: all.clone(),
                color,
                even_odd: f.rule() == usvg::FillRule::EvenOdd,
            };
            self.parts.push((shape, at))
        }
        if let Some(s) = p.stroke()
            && let Some(color) = paint(s.paint(), s.opacity().get())
        {
            let k = (t.sx.hypot(t.ky) + t.kx.hypot(t.sy)) / 2.;
            let closed = all.contains(&Step::Close);
            let moves = all
                .iter()
                .filter(|s| matches!(s, Step::MoveTo { .. }))
                .count();
            let far = ends(&all).is_some_and(|(a, b)| long(a - b) > 2.);
            let shape = Shape::Line {
                steps: all,
                color,
                wide: s.width().get() * k,
                dash: s
                    .dasharray()
                    .filter(|d| d.iter().sum::<f32>() > 0.)
                    .map_or(vec![], |d| d.iter().map(|n| n * k).collect()),
                runs: !closed && moves == 1 && far,
            };
            self.parts.push((shape, at))
        }
    }
    fn text(&mut self, t: &usvg::Text) {
        let all = t.abs_transform();
        // only the letters we have can be turned
        let flat = all.kx.abs() < 0.01 && all.ky.abs() < 0.01 && all.sx > 0. && all.sy > 0.;
        let (mut n, mut last) = (0, (0., 0.));
        for c in t.chunks() {
            let text = c.text();
            let first = n;
            n += text.chars().count();
            let Some(one) = c.spans().first() else {
                continue;
            };
            let Some(color) = one.fill().and_then(|f| paint(f.paint(), f.opacity().get())) else {
                continue;
            };
            let size = one.font_size().get();
            let x = c.x().unwrap_or(last.0);
            let y = c.y().unwrap_or(last.1);
            last = (x, y);
            let shift = |all: &[f32]| all.get(first).copied().unwrap_or(0.);
            let sinks = match one.dominant_baseline() {
                usvg::DominantBaseline::Central => 0.34,
                usvg::DominantBaseline::Middle => 0.27,
                usvg::DominantBaseline::Hanging | usvg::DominantBaseline::TextBeforeEdge => 0.75,
                _ => 0.,
            };
            let (x, y) = (x + shift(t.dx()), y + shift(t.dy()) + sinks * size);
            let runs: Vec<_> = c
                .spans()
                .iter()
                .filter(|s| text.get(s.start()..s.end()).is_some())
                .map(|s| {
                    let w = (s.font().weight() as f32).max(500.);
                    let slant = s.font().style() != usvg::FontStyle::Normal;
                    (s.start()..s.end(), FontWeight(w), slant)
                })
                .collect();
            let wide: f32 = runs
                .iter()
                .map(|(r, w, _)| width(&text[r.clone()], *w) * size)
                .sum();
            let before = match c.anchor() {
                usvg::TextAnchor::Start => 0.,
                usvg::TextAnchor::Middle => 0.5,
                usvg::TextAnchor::End => 1.,
            };
            if !flat {
                self.turned(text, &runs, color, size, x - wide * before, y, all);
                continue;
            }
            let mut p = usvg::tiny_skia_path::Point::from_xy(x, y);
            all.map_point(&mut p);
            let (size, wide) = (size * all.sy, wide * all.sx);
            let at = bounds(
                point(p.x - wide * before, p.y - size * 0.72),
                gpui::size(wide, size * 0.9),
            );
            let shape = Shape::Words {
                text: text.into(),
                size,
                runs,
                color,
                at: point(p.x, p.y),
                before,
            };
            self.parts.push((shape, at))
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn turned(
        &mut self,
        text: &str,
        runs: &[(Range<usize>, FontWeight, bool)],
        color: Hsla,
        size: f32,
        mut x: f32,
        y: f32,
        t: Transform,
    ) {
        let mut all = vec![];
        for (r, w, _) in runs {
            let Some(f) = face(*w) else {
                continue;
            };
            let mut pen = Pen::new(x as f64, y as f64, size as f64 / f.units_per_em() as f64);
            x += glyphs(f, &text[r.clone()], &mut pen);
            all.extend(pen.steps)
        }
        let turn = |x: &mut f64, y: &mut f64| {
            let mut p = usvg::tiny_skia_path::Point::from_xy(*x as f32, *y as f32);
            t.map_point(&mut p);
            (*x, *y) = (p.x as f64, p.y as f64)
        };
        let (mut low, mut top) = (point(f32::MAX, f32::MAX), point(f32::MIN, f32::MIN));
        for s in &mut all {
            match s {
                Step::MoveTo { x, y } | Step::LineTo { x, y } => turn(x, y),
                Step::QuadTo { x1, y1, x, y } => {
                    turn(x1, y1);
                    turn(x, y)
                }
                Step::CubicTo {
                    x1,
                    y1,
                    x2,
                    y2,
                    x,
                    y,
                } => {
                    turn(x1, y1);
                    turn(x2, y2);
                    turn(x, y)
                }
                Step::Close => continue,
            }
            if let Some((p, _)) = ends(std::slice::from_ref(s)) {
                low = low.min(&p);
                top = top.max(&p)
            }
        }
        if all.is_empty() {
            return;
        }
        let shape = Shape::Area {
            steps: all,
            color,
            even_odd: false,
        };
        self.parts.push((shape, Bounds::from_corners(low, top)))
    }

    // ── how it belongs together ──
    fn done(mut self, wide: f32, high: f32) -> Drawing {
        // a plan marks the day of today, also when that is years away
        let page = bounds(point(0., 0.), size(wide, high)).dilate(12.);
        self.parts.retain(|(_, at)| page.contains(&at.center()));
        self.readable();
        let parts = self.parts;
        let room = wide * high;
        let of = |b: &Bounds<f32>| b.size.width * b.size.height;
        // a box with words in it
        let mut knots: Vec<Knot> = vec![];
        let mut holder: Vec<Option<usize>> = vec![None; parts.len()];
        for (i, (s, at)) in parts.iter().enumerate() {
            let words = matches!(s, Shape::Words { .. });
            let c = at.center();
            let box_of = parts[..i]
                .iter()
                .enumerate()
                .filter(|(_, (s, b))| {
                    matches!(s, Shape::Area { .. })
                        && b.contains(&c)
                        && of(b) < room * 0.45
                        && of(b) > of(at) * 0.9
                })
                .min_by(|a, b| of(&a.1.1).total_cmp(&of(&b.1.1)))
                .map(|(j, _)| j);
            holder[i] = box_of;
            let Some(j) = box_of.filter(|_| words) else {
                continue;
            };
            let b = parts[j].1;
            match knots.iter_mut().find(|k| close(&k.at, &b, 3.)) {
                Some(k) => {
                    k.parts.extend([i, j]);
                }
                None => knots.push(Knot {
                    at: b,
                    parts: BTreeSet::from([i, j]),
                }),
            }
        }
        // edges and lines of a box
        for k in &mut knots {
            let b = k.at.dilate(2.);
            for (i, (s, at)) in parts.iter().enumerate() {
                let inside = b.contains(&at.origin) && b.contains(&at.bottom_right());
                if inside && !matches!(s, Shape::Words { .. }) {
                    k.parts.insert(i);
                }
            }
        }
        // a box around others is not one of them
        let around: Vec<bool> = knots
            .iter()
            .map(|k| {
                let inside = |o: &Knot| of(&o.at) < of(&k.at) && k.at.contains(&o.at.center());
                knots.iter().any(inside)
            })
            .collect();
        let near = |p: Point<f32>| {
            knots
                .iter()
                .enumerate()
                .filter(|(i, k)| !around[*i] && k.at.dilate(9.).contains(&p))
                .min_by(|a, b| {
                    // the label of a short line is close to its end too
                    let far = |k: &Knot| (beside(&k.at, p), of(&k.at));
                    let (a, b) = (far(a.1), far(b.1));
                    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
                })
                .map(|(i, _)| i)
        };
        let mut ties: Vec<(BTreeSet<usize>, [usize; 2])> = vec![];
        // in a large one nobody follows a line with the pointer
        let few = parts.len() <= super::MANY;
        for (i, (s, _)) in parts.iter().enumerate().filter(|_| few) {
            let Shape::Line {
                steps, runs: true, ..
            } = s
            else {
                continue;
            };
            let Some((a, b)) = ends(steps) else {
                continue;
            };
            let (Some(x), Some(y)) = (near(a), near(b)) else {
                continue;
            };
            if x == y && knots[x].parts.contains(&i) {
                continue;
            }
            let mut with = BTreeSet::from([i]);
            // its heads
            with.extend(parts.iter().enumerate().filter_map(|(j, (s, at))| {
                let small = at.size.width < 20. && at.size.height < 20.;
                let c = at.center();
                let head = small
                    && !matches!(s, Shape::Words { .. })
                    && (long(c - a) < 16. || long(c - b) < 16.);
                head.then_some(j)
            }));
            ties.push((with, [x, y]))
        }
        // a label belongs to the line it lies on, and is no box
        let mut label = vec![false; knots.len()];
        for (i, k) in knots.iter().enumerate() {
            if ties.iter().any(|(_, t)| t.contains(&i)) {
                continue;
            }
            let c = k.at.center();
            let under = ties
                .iter_mut()
                .map(|t| {
                    let line = t.0.iter().next().map(|i| &parts[*i].0);
                    let far = line.map_or(f32::MAX, |l| distance(l, c));
                    (far, t)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((far, t)) = under
                && far < 8.
            {
                t.0.extend(&k.parts);
                label[i] = true
            }
        }
        // the boxes are counted anew without labels and without those around others
        let mut to = vec![usize::MAX; knots.len()];
        let mut kept = vec![];
        for (i, k) in knots.into_iter().enumerate() {
            if !label[i] && !around[i] {
                to[i] = kept.len();
                kept.push(k)
            }
        }
        for t in &mut ties {
            t.1 = t.1.map(|i| to[i])
        }

        // ── when each of them comes ──
        let across = wide > high * 1.3;
        let along = |p: Point<f32>| {
            let n = if across { p.x / wide } else { p.y / high };
            n.clamp(0., 1.)
        };
        const TAKES: f32 = 0.22;
        let when = |n: f32| n * (1. - TAKES);
        let mut times: Vec<(f32, f32)> = parts
            .iter()
            .enumerate()
            .map(|(i, (s, at))| {
                let from = match s {
                    Shape::Line {
                        steps, runs: true, ..
                    } => {
                        let (a, b) = ends(steps).unwrap_or((at.origin, at.origin));
                        // it sets off when the box it begins in is there
                        when(along(a).min(along(b))) + TAKES * 0.35
                    }
                    _ => {
                        let b = holder[i].map_or(at, |j| &parts[j].1);
                        when(along(b.origin)) + if holder[i].is_some() { 0.04 } else { 0. }
                    }
                };
                let from = from.min(1. - TAKES);
                (from, from + TAKES)
            })
            .collect();
        for (with, _) in &ties {
            let line = *with.iter().next().unwrap_or(&0);
            let line = with
                .iter()
                .find(|i| matches!(parts[**i].0, Shape::Line { runs: true, .. }))
                .unwrap_or(&line);
            let end = times[*line];
            for i in with.iter().filter(|i| *i != line) {
                times[*i] = (end.0 + TAKES * 0.6, end.1)
            }
        }
        let parts = parts
            .into_iter()
            .enumerate()
            .map(|(i, (shape, at))| Part {
                shape,
                at,
                from: times[i].0,
                to: times[i].1,
                middle: at.center(),
            })
            .collect::<Vec<_>>();
        let middles: Vec<_> = (0..parts.len())
            .map(|i| parts[holder[i].unwrap_or(i)].at.center())
            .collect();
        let mut parts = parts;
        for (p, m) in parts.iter_mut().zip(middles) {
            p.middle = m
        }
        Drawing {
            wide,
            high,
            parts,
            knots: kept,
            ties,
        }
    }

    /// A diagram that paints a box itself seldom says how its words are to be read on that.
    fn readable(&mut self) {
        for i in 0..self.parts.len() {
            let (done, rest) = self.parts.split_at_mut(i);
            let (Shape::Words { color, .. }, at) = &mut rest[0] else {
                continue;
            };
            let under = done.iter().rev().find_map(|(s, b)| match s {
                Shape::Area { color, .. } if color.a > 0.9 && b.contains(&at.center()) => {
                    Some(*color)
                }
                _ => None,
            });
            if let Some(under) = under
                && contrast(*color, under) < 3.2
            {
                let (dark, light) = (gpui::hsla(0., 0., 0.1, 1.), gpui::hsla(0., 0., 1., 1.));
                *color = if contrast(dark, under) > contrast(light, under) {
                    dark
                } else {
                    light
                }
            }
        }
    }
}
fn long(p: Point<f32>) -> f32 {
    p.x.hypot(p.y)
}
/// How far a point is from a box, in whole steps; nothing for what is in it.
fn beside(b: &Bounds<f32>, p: Point<f32>) -> f32 {
    let (low, high) = (b.origin - p, p - b.bottom_right());
    low.x.max(high.x).max(low.y).max(high.y).max(0.).round()
}
fn close(a: &Bounds<f32>, b: &Bounds<f32>, by: f32) -> bool {
    long(a.origin - b.origin) < by && long(a.bottom_right() - b.bottom_right()) < by
}
fn contrast(a: Hsla, b: Hsla) -> f32 {
    let light = |c: Hsla| {
        let c = Rgba::from(c);
        let n = |x: f32| {
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * n(c.r) + 0.7152 * n(c.g) + 0.0722 * n(c.b)
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A line as points that are close to each other.
pub fn points(steps: &[Step]) -> Vec<Point<f32>> {
    let mut out: Vec<Point<f32>> = vec![];
    let p = |x: f64, y: f64| point(x as f32, y as f32);
    for s in steps {
        let from = out.last().copied();
        match *s {
            Step::MoveTo { x, y } | Step::LineTo { x, y } => out.push(p(x, y)),
            Step::QuadTo { x1, y1, x, y } => {
                let (a, b, c) = (from.unwrap_or(p(x1, y1)), p(x1, y1), p(x, y));
                out.extend((1..=10).map(|i| {
                    let t = i as f32 / 10.;
                    let q = 1. - t;
                    a * (q * q) + b * (2. * q * t) + c * (t * t)
                }))
            }
            Step::CubicTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let (a, b) = (from.unwrap_or(p(x1, y1)), p(x1, y1));
                let (c, d) = (p(x2, y2), p(x, y));
                out.extend((1..=14).map(|i| {
                    let t = i as f32 / 14.;
                    let q = 1. - t;
                    a * (q * q * q) + b * (3. * q * q * t) + c * (3. * q * t * t) + d * (t * t * t)
                }))
            }
            Step::Close => out.extend(out.first().copied()),
        }
    }
    out
}
fn distance(line: &Shape, c: Point<f32>) -> f32 {
    let Shape::Line { steps, .. } = line else {
        return f32::MAX;
    };
    points(steps)
        .windows(2)
        .map(|w| {
            let (a, d) = (w[0], w[1] - w[0]);
            let all = d.x * d.x + d.y * d.y;
            let t = if all > 0. {
                (((c.x - a.x) * d.x + (c.y - a.y) * d.y) / all).clamp(0., 1.)
            } else {
                0.
            };
            long(c - (a + d * t))
        })
        .fold(f32::MAX, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::Value;
    use std::time::Instant;

    const LONG_ENOUGH: Duration = Duration::from_secs(20);
    const FLOW: &str = r#"flowchart LR
    A[You ask] --> B{Is it in the cache?}
    B -->|yes| C[Answer at once]
    B -->|no| D[(Database)]
    subgraph engine [The engine]
      D --> E([Model])
      E -.-> F{{Tools}}
      F ==> E
    end
    E --> C
    C --> G((Done))
    style G fill:#4ade80,color:#052e16"#;
    /// Something of every kind, and a word that has to be in it.
    const ALL: [(&str, &str); 19] = [
        (FLOW, "Is it in the cache?"),
        (
            "graph TD\n a[\"Вопрос\"] -- да --> b[\"Сразу<br/>без модели\"]",
            "без модели",
        ),
        ("flowchart LR\n A-->A\n A--oB\n A--xB\n A o--o B", "A"),
        (
            "flowchart TD\n A[fa:fa-car <b>Drive</b> home] --> B[\"`**bold** text`\"]",
            "Drive home",
        ),
        (
            "%%{init: {'theme':'forest','look':'handDrawn'}}%%\nflowchart LR\n A --> B\n click A \"https://x.y\"",
            "A",
        ),
        (
            "---\ntitle: Hello\nconfig:\n  look: neo\n  theme: dark\n---\nsequenceDiagram\n A->>B: hi",
            "hi",
        ),
        (
            "sequenceDiagram\n autonumber\n participant U as You\n actor E as Engine\n U->>+E: ask {text}\n loop work\n E->>E: run\n end\n E--)-U: done\n U--xE: no\n Note over U,E: one socket",
            "ask {text}",
        ),
        (
            "sequenceDiagram\n box blue team\n participant X\n end\n alt ok\n X->>Y: one\n else no\n X-->>Y: two\n end",
            "two",
        ),
        (
            "classDiagram\n class Chat {\n +String id\n +Vec~Message~ all\n +send(text) Result\n }\n Chat \"1\" *-- \"many\" Message : holds\n Engine <|-- Local",
            "holds",
        ),
        (
            "stateDiagram-v2\n [*] --> Idle\n Idle --> Working : ask\n state Working {\n [*] --> Thinking\n Thinking --> Tool\n }\n Working --> [*]",
            "Thinking",
        ),
        (
            "erDiagram\n CUSTOMER ||--o{ ORDER : places\n ORDER {\n int id PK\n date created\n }",
            "places",
        ),
        (
            "gantt\n title Release\n dateFormat YYYY-MM-DD\n section Engine\n Git page :done, a1, 2026-12-20, 5d\n Film :crit, after a1, 4d",
            "Git page",
        ),
        (
            "pie showData title Tokens\n \"Cache\" : 72\n \"Input\" : 28",
            "Tokens",
        ),
        (
            "mindmap\n root((Argonaut))\n  Engine\n   Tools\n  Window",
            "Tools",
        ),
        (
            "gitGraph\n commit id: \"init\"\n branch feature\n commit\n checkout main\n merge feature tag: \"v0.3\"",
            "v0.3",
        ),
        (
            "xychart-beta\n title \"Requests\"\n x-axis [jan, feb]\n y-axis \"count\" 0 --> 100\n bar [20, 45]\n line [15, 40]",
            "jan",
        ),
        (
            "timeline\n title History\n 2026 : first : second\n 2027 : third",
            "third",
        ),
        (
            "quadrantChart\n title Reach\n x-axis Low --> High\n y-axis Few --> Many\n A: [0.3, 0.6]",
            "Reach",
        ),
        (
            "journey\n title My day\n section Work\n Make tea: 5: Me\n Write: 3: Me, Cat",
            "Make tea",
        ),
    ];

    fn dress(dark: bool) -> Dress {
        let no = Value::Null;
        Dress::new(&Look::from(Default::default(), &no, &no, dark))
    }
    fn drawn(source: &str) -> Drawing {
        read(source, &dress(true), LONG_ENOUGH).unwrap_or_else(|e| panic!("{e}: {source}"))
    }
    fn words(d: &Drawing) -> Vec<&str> {
        d.parts
            .iter()
            .filter_map(|p| match &p.shape {
                Shape::Words { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
    /// the box with that word in it
    fn with<'a>(d: &'a Drawing, word: &str) -> (usize, &'a Knot) {
        let has = |k: &Knot| {
            k.parts
                .iter()
                .any(|i| matches!(&d.parts[*i].shape, Shape::Words { text, .. } if text == word))
        };
        let mut all = d.knots.iter().enumerate().filter(|k| has(k.1));
        all.next().unwrap_or_else(|| panic!("no box with {word}"))
    }

    #[test]
    fn every_kind_is_drawn() {
        for (source, word) in ALL {
            for dark in [false, true] {
                let d = read(source, &dress(dark), LONG_ENOUGH)
                    .unwrap_or_else(|e| panic!("{e}: {source}"));
                let all = words(&d).join(" ");
                assert!(all.contains(word), "{word} is not in {all}");
                let place = bounds(point(0., 0.), size(d.wide, d.high)).dilate(12.);
                for p in &d.parts {
                    assert!(p.from >= 0. && p.to <= 1.001 && p.from < p.to, "{source}");
                    assert!(place.contains(&p.at.center()), "{:?} in {source}", p.at);
                    assert_eq!((p.come(0.), p.come(1.)), (0., p.come(1.)));
                    assert!(p.come(1.) > 0.99)
                }
            }
        }
    }
    #[test]
    fn a_line_ties_the_boxes_it_runs_between() {
        let d = drawn(FLOW);
        let tied = |a: &str, b: &str| {
            let (a, b) = (with(&d, a).0, with(&d, b).0);
            d.ties.iter().filter(|t| t.1 == [a, b]).count()
        };
        assert_eq!(tied("You ask", "Is it in the cache?"), 1);
        assert_eq!(tied("Database", "Model"), 1);
        assert_eq!(tied("Model", "Tools") + tied("Tools", "Model"), 2);
        assert_eq!(tied("You ask", "Done"), 0);
        // the label goes with its line and is no box, nor is what lies around the others
        assert_eq!(d.ties.len(), 8);
        assert_eq!(d.knots.len(), 7);
        let (ask, answer) = (
            with(&d, "Is it in the cache?").0,
            with(&d, "Answer at once").0,
        );
        let yes = d.ties.iter().find(|t| t.1 == [ask, answer]).unwrap();
        let said = yes
            .0
            .iter()
            .any(|i| matches!(&d.parts[*i].shape, Shape::Words { text, .. } if text == "yes"));
        assert!(said)
    }
    #[test]
    fn a_line_is_drawn_when_its_first_box_is_there() {
        let d = drawn(FLOW);
        for (with, [a, _]) in &d.ties {
            let first = d.knots[*a].parts.iter().map(|i| d.parts[*i].from);
            let first = first.fold(f32::MAX, f32::min);
            assert!(with.iter().all(|i| d.parts[*i].from > first))
        }
    }
    #[test]
    fn everything_can_be_read() {
        for dark in [false, true] {
            for (source, _) in ALL {
                let d = read(source, &dress(dark), LONG_ENOUGH).unwrap();
                for (i, p) in d.parts.iter().enumerate() {
                    let Shape::Words { color, text, .. } = &p.shape else {
                        continue;
                    };
                    let under = d.parts[..i].iter().rev().find_map(|u| match &u.shape {
                        Shape::Area { color, .. }
                            if color.a > 0.9 && u.at.contains(&p.at.center()) =>
                        {
                            Some(*color)
                        }
                        _ => None,
                    });
                    let under = under.unwrap_or(dress(dark).back);
                    let n = contrast(*color, under);
                    assert!(n > 2.8, "{text}: {n} in {source}")
                }
            }
        }
    }
    /// A diagram may say how its boxes look, but not what belongs to the window.
    #[test]
    fn it_keeps_the_look_of_the_window() {
        let plain = drawn("flowchart LR\n A --> B");
        let asked = drawn(
            "%%{init: {'theme':'forest','look':'handDrawn','themeVariables':{'lineColor':'#ff0000'}}}%%\nflowchart LR\n A --> B",
        );
        let lines = |d: &Drawing| {
            let of = |p: &Part| match p.shape {
                Shape::Line { color, .. } => Some(hex(color)),
                _ => None,
            };
            d.parts.iter().filter_map(of).collect::<Vec<_>>()
        };
        assert_eq!(lines(&plain), lines(&asked));
        let green = drawn("flowchart LR\n A\n style A fill:#4ade80");
        let has =
            |p: &Part| matches!(p.shape, Shape::Area { color, .. } if hex(color) == "#4ADE80");
        assert!(green.parts.iter().any(has))
    }
    #[test]
    fn a_wrong_one_says_why() {
        for s in [
            "flowchart TD\n A[You ask] --> B{Is it",
            "what is this",
            "",
            "sequenceDiagram\n A->>",
        ] {
            let e = read(s, &dress(true), LONG_ENOUGH).expect_err(s);
            assert!(
                !e.is_empty() && e.chars().count() <= 160 && !e.contains('\n'),
                "{e}"
            )
        }
        let long = format!("flowchart TD\n{}", "A-->B\n".repeat(LONG / 6));
        assert!(read(&long, &dress(true), LONG_ENOUGH).is_err())
    }
    /// Nothing that somebody can write stops the window: it is drawn or it is not.
    #[test]
    fn half_of_it_does_no_harm() {
        for (source, _) in ALL {
            let all: Vec<_> = source.char_indices().map(|c| c.0).collect();
            for end in all.iter().step_by(7) {
                let _ = read(&source[..*end], &dress(true), LONG_ENOUGH);
            }
            let _ = read(
                &source.replace([']', ')', '\n'], "<"),
                &dress(true),
                LONG_ENOUGH,
            );
        }
    }
    #[test]
    fn a_heavy_one_ends_in_time() {
        let mut s = "flowchart TD\n".to_string();
        for i in 0..900 {
            s += &format!(" n{i}[box {i}] --> n{}\n", (i * 7 + 3) % 900)
        }
        let from = Instant::now();
        let _ = read(&s, &dress(true), Duration::from_millis(300));
        // a test is not built to be fast
        assert!(
            from.elapsed() < Duration::from_secs(25),
            "{:?}",
            from.elapsed()
        )
    }
    #[test]
    fn a_picture_opens_no_files() {
        let d = drawn("flowchart LR\n A@{ img: \"file:///etc/passwd\", label: \"me\" }\n A --> B");
        assert!(words(&d).contains(&"B"))
    }
    #[test]
    fn what_only_a_browser_knows_goes() {
        assert_eq!(simple("a <b>x</b> y"), "a x y");
        assert_eq!(simple("fa:fa-car go, fab:fa-git"), "go, ");
        assert_eq!(simple("alfa:fa-car"), "alfa:fa-car");
        // what is not a tag stays, and a break is known
        assert_eq!(simple("A <--> B<br/>c < d > e"), "A <--> B<br/>c < d > e");
        assert_eq!(simple("Vec<i32> <bold>"), "Vec<i32> <bold>");
        assert_eq!(simple("<b"), "<b");
        assert_eq!(simple("<span style='x'>да</span>"), "да");
    }
    #[test]
    fn points_follow_the_line() {
        let all = points(&[
            Step::MoveTo { x: 0., y: 0. },
            Step::LineTo { x: 10., y: 0. },
            Step::CubicTo {
                x1: 20.,
                y1: 0.,
                x2: 20.,
                y2: 10.,
                x: 20.,
                y: 20.,
            },
        ]);
        assert_eq!((all[0], all[1]), (point(0., 0.), point(10., 0.)));
        assert_eq!(*all.last().unwrap(), point(20., 20.));
        let line = Shape::Line {
            steps: vec![
                Step::MoveTo { x: 0., y: 0. },
                Step::LineTo { x: 10., y: 0. },
            ],
            color: gpui::black(),
            wide: 1.,
            dash: vec![],
            runs: true,
        };
        assert_eq!(distance(&line, point(5., 3.)), 3.);
        assert_eq!(distance(&line, point(13., 4.)), 5.);
    }
}
