//! Formulas and diagrams for a window that paints them by itself: what it is told on its standard input comes back on
//! its standard output as shapes, one JSON object in a line.
//!
//!     {"id": "a", "sum": "E = mc^2", "wide": true, "open": false, "dark": true}
//!     {"id": "b", "diagram": "flowchart LR\n A --> B", "look": {"mode": "dark", "colors": {"bg": "#131219", …}}}
//!
//! A formula is counted in ems, a diagram in points. What cannot be drawn has a `problem`, which is empty when there is
//! nothing to say about it. It ends with its input.
use std::{
    io::{self, BufRead, Write},
    thread,
    time::Duration,
};

use argonaut_ui::{
    Look,
    diagram::{
        self, Dress,
        read::{self, Drawing, Shape},
    },
    formula::{self, Plain},
};
use gpui::{Bounds, Hsla, Rgba};
use ratex_types::path_command::PathCommand as Step;
use serde::Deserialize;
use serde_json::{Value, json};

/// A diagram that needs longer than that is not worth it.
const MOST: Duration = Duration::from_secs(4);
/// The layout goes deep into what is nested.
const STACK: usize = 32 << 20;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wish {
    id: Value,
    sum: Option<String>,
    /// it has lines of its own
    wide: bool,
    /// its end has not been written yet
    open: bool,
    dark: bool,
    diagram: Option<String>,
    /// the palette of a desktop shell
    look: Value,
}

fn tell(v: &Value) {
    let mut out = io::stdout().lock();
    writeln!(out, "{v}").and_then(|()| out.flush()).ok();
}
fn main() {
    let mut works = vec![];
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(w) = serde_json::from_str::<Wish>(&line) else {
            continue;
        };
        if w.sum.is_some() {
            tell(&sum(&w));
            continue;
        }
        // a formula does not wait for a diagram
        let work = move || tell(&drawing(&w));
        works.retain(|w: &thread::JoinHandle<()>| !w.is_finished());
        works.extend(thread::Builder::new().stack_size(STACK).spawn(work));
    }
    // what was asked for is still told
    for w in works {
        w.join().ok();
    }
}

fn short(n: f32) -> Value {
    json!((n as f64 * 1000.).round() / 1000.)
}
/// As the paths of a picture are written.
fn path(steps: &[Step]) -> String {
    let n = |x: f64| ((x * 1000.).round() / 1000.).to_string();
    let all = steps.iter().map(|s| match *s {
        Step::MoveTo { x, y } => format!("M{} {}", n(x), n(y)),
        Step::LineTo { x, y } => format!("L{} {}", n(x), n(y)),
        Step::QuadTo { x1, y1, x, y } => format!("Q{} {} {} {}", n(x1), n(y1), n(x), n(y)),
        Step::CubicTo {
            x1,
            y1,
            x2,
            y2,
            x,
            y,
        } => {
            let all = [x1, y1, x2, y2, x, y].map(n);
            format!("C{}", all.join(" "))
        }
        Step::Close => "Z".into(),
    });
    all.collect()
}
/// `#rrggbb`, and how much of it there is.
fn ink(c: Hsla) -> Value {
    let c = Rgba::from(c);
    let n = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    json!([
        format!("#{:02x}{:02x}{:02x}", n(c.r), n(c.g), n(c.b)),
        short(c.a)
    ])
}

fn sum(w: &Wish) -> Value {
    let tex = w.sum.as_deref().unwrap_or_default();
    let f = match w.open {
        true => formula::so_far(tex),
        false => formula::formula(tex, w.wide),
    };
    let Some(f) = f else {
        return json!({"id": w.id, "problem": ""});
    };
    let pieces = f.pieces().into_iter().enumerate().map(|(i, r)| {
        let parts = f.plain(i, w.dark).into_iter().map(|p| match p {
            Plain::Area { steps, color } => json!({"d": path(&steps), "ink": color.map(ink)}),
            Plain::Line { steps, wide, color } => {
                json!({"d": path(&steps), "line": short(wide), "ink": color.map(ink)})
            }
            Plain::Letter {
                x,
                y,
                size,
                letter,
                color,
            } => {
                json!({"text": letter, "x": short(x), "y": short(y), "size": short(size), "ink": color.map(ink)})
            }
        });
        json!({"wide": short(r.end - r.start), "parts": parts.collect::<Vec<_>>()})
    });
    json!({"id": w.id, "wide": short(f.wide), "high": short(f.high), "deep": short(f.deep),
        "pieces": pieces.collect::<Vec<_>>()})
}

fn drawing(w: &Wish) -> Value {
    let source = w.diagram.as_deref().unwrap_or_default();
    let look = Look::from(Default::default(), &w.look, &w.look, w.dark);
    let kind = diagram::kind(source);
    match read::read(source, &Dress::new(&look), MOST) {
        Ok(d) => {
            let mut v = told(&w.id, kind, &d);
            // what it has to lie on
            v["back"] = ink(diagram::sheet(&look));
            v
        }
        Err(e) => json!({"id": w.id, "kind": kind, "problem": e}),
    }
}
fn place(b: Bounds<f32>) -> Value {
    json!(
        [b.origin.x, b.origin.y, b.size.width, b.size.height]
            .map(short)
            .to_vec()
    )
}
fn told(id: &Value, kind: &str, d: &Drawing) -> Value {
    let parts = d.parts.iter().map(|p| {
        let mut v = match &p.shape {
            Shape::Area {
                steps,
                color,
                even_odd,
            } => json!({"d": path(steps), "ink": ink(*color), "even": even_odd}),
            Shape::Line {
                steps,
                color,
                wide,
                dash,
                runs,
            } => {
                let dash: Vec<_> = dash.iter().map(|n| short(*n)).collect();
                json!({"d": path(steps), "ink": ink(*color), "line": short(*wide), "dash": dash, "runs": runs})
            }
            Shape::Words {
                text,
                size,
                runs,
                color,
                at,
                before,
            } => {
                let weights: Vec<_> = runs
                    .iter()
                    .filter_map(|(r, w, slant)| Some(json!([text.get(r.clone())?, if *slant { w.0.max(600.) } else { w.0 }])))
                    .collect();
                json!({"text": text, "runs": weights, "size": short(*size), "ink": ink(*color),
                    "x": short(at.x), "y": short(at.y), "before": before})
            }
        };
        v["at"] = place(p.at);
        v["when"] = json!([short(p.from), short(p.to)]);
        v["middle"] = json!([short(p.middle.x), short(p.middle.y)]);
        v
    });
    let knots = d
        .knots
        .iter()
        .map(|k| json!({"at": place(k.at), "parts": k.parts}));
    let ties = d
        .ties
        .iter()
        .map(|(parts, ends)| json!({"parts": parts, "ends": ends}));
    json!({"id": id, "kind": kind, "wide": short(d.wide), "high": short(d.high), "takes": diagram::takes(d),
        "parts": parts.collect::<Vec<_>>(), "knots": knots.collect::<Vec<_>>(), "ties": ties.collect::<Vec<_>>()})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(v: Value) -> Wish {
        serde_json::from_value(v).unwrap()
    }
    #[test]
    fn a_formula_comes_back_in_pieces() {
        let v = sum(&wish(json!({"id": 7, "sum": "a = b", "dark": true})));
        let all = v["pieces"].as_array().unwrap();
        assert_eq!((&v["id"], all.len()), (&json!(7), 2), "{v}");
        let wide: f64 = all.iter().map(|p| p["wide"].as_f64().unwrap()).sum();
        assert!((wide - v["wide"].as_f64().unwrap()).abs() < 0.01);
        assert!(all[0]["parts"][0]["d"].as_str().unwrap().starts_with('M'));
        assert!(all[0]["parts"][0]["ink"].is_null());
        // as far as it can be read
        let v = sum(&wish(
            json!({"id": 8, "sum": "\\frac{a}{b", "wide": true, "open": true}),
        ));
        assert!(
            v["problem"].is_null() && v["deep"].as_f64().unwrap() > 0.3,
            "{v}"
        );
        let v = sum(&wish(json!({"id": 9, "sum": "\\nothing"})));
        assert_eq!(v, json!({"id": 9, "problem": ""}));
    }
    #[test]
    fn a_diagram_comes_back_as_shapes() {
        let look = json!({"mode": "dark", "colors": {"accent": "#ff0000"}, "radius": 20});
        let v = drawing(&wish(
            json!({"id": 1, "diagram": "flowchart LR\n A[You ask] -->|yes| B", "look": look}),
        ));
        assert_eq!(
            (v["kind"].as_str(), v["knots"].as_array().unwrap().len()),
            (Some("flowchart"), 2)
        );
        let parts = v["parts"].as_array().unwrap();
        assert!(parts.iter().any(|p| p["text"] == "You ask"));
        assert!(parts.iter().any(|p| p["runs"] == true));
        assert_eq!(v["ties"][0]["ends"], json!([0, 1]));
        assert_eq!(v["back"][1], json!(1.));
        let v = drawing(&wish(json!({"id": 2, "diagram": "flowchart LR\n A -->"})));
        assert!(!v["problem"].as_str().unwrap().is_empty(), "{v}");
    }
}
