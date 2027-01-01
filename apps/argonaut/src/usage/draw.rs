//! What the pictures are drawn with: a place to paint in that knows where the pointer is, and the words that come up.
use std::rc::Rc;

use argonaut_ui::{look, *};
use gpui::{prelude::*, *};

use super::Spots;

pub fn card(l: &Look) -> Div {
    col()
        .p(u(18.))
        .rounded(u(l.round(20.)))
        .bg(l.card)
        .border_1()
        .border_color(l.line)
}
/// Colours for what is told apart, the last one for the rest. In this order neighbours are different for everybody,
/// also for who sees no red or no green.
pub fn hues(l: &Look) -> [Hsla; 5] {
    let all = match l.dark {
        true => ["#338ced", "#e76624", "#00a888", "#d28e05"],
        false => ["#257de0", "#f47230", "#00b894", "#f2a600"],
    };
    let [a, b, c, d] = all.map(|h| look::hex(h).unwrap_or(l.accent));
    [a, b, c, d, l.muted.alpha(0.55)]
}
/// The next number that is easy to read, and its half too.
pub fn round_up(n: f64) -> f64 {
    if n <= 0. {
        return 0.;
    }
    let ten = 10f64.powf(n.log10().floor());
    let by = [1., 1.2, 1.5, 2., 2.5, 3., 4., 5., 6., 8., 10.];
    by.iter().map(|b| b * ten).find(|x| *x >= n).unwrap_or(n)
}

/// It paints in the lengths of `u`, from the corner of its place.
pub struct Pen<'a> {
    from: Point<Pixels>,
    one: Pixels,
    window: &'a mut Window,
}
impl Pen<'_> {
    fn place(&self, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(
            self.from + point(self.one * x, self.one * y),
            size(self.one * w.max(0.), self.one * h.max(0.)),
        )
    }
    pub fn square(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Hsla, round: f32) {
        let b = self.place(x, y, w, h);
        self.window
            .paint_quad(fill(b, ink).corner_radii(self.one * round.max(0.)))
    }
    /// It stands on something: only its upper corners are round.
    pub fn top(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Hsla, round: f32) {
        let r = self.one * round.min(w / 2.).min(h).max(0.);
        let corners = Corners {
            top_left: r,
            top_right: r,
            bottom_left: px(0.),
            bottom_right: px(0.),
        };
        let b = self.place(x, y, w, h);
        self.window.paint_quad(fill(b, ink).corner_radii(corners))
    }
    pub fn ring(&mut self, x: f32, y: f32, w: f32, h: f32, ink: Hsla, round: f32) {
        let b = self.place(x, y, w, h);
        self.window.paint_quad(
            fill(b, transparent_black())
                .corner_radii(self.one * round)
                .border_widths(self.one * 1.5)
                .border_color(ink),
        )
    }
}

/// What is said of the part that the pointer is over.
pub struct Tip {
    /// the middle of its foot, in the picture
    pub x: f32,
    pub y: f32,
    pub title: String,
    pub lines: Vec<String>,
}
type Over = Rc<dyn Fn(Option<(Point<f32>, f32)>, &mut App)>;
type Paint = Box<dyn FnOnce(&mut Pen)>;
pub struct Plot {
    name: &'static str,
    high: f32,
    spots: Spots,
    over: Over,
    paint: Option<Paint>,
    more: Vec<AnyElement>,
}
pub fn plot(
    name: &'static str,
    high: f32,
    spots: Spots,
    over: impl Fn(Option<(Point<f32>, f32)>, &mut App) + 'static,
) -> Plot {
    Plot {
        name,
        high,
        spots,
        over: Rc::new(over),
        paint: None,
        more: vec![],
    }
}
impl Plot {
    pub fn paint(mut self, f: impl FnOnce(&mut Pen) + 'static) -> Self {
        self.paint = Some(Box::new(f));
        self
    }
    pub fn children(mut self, all: impl IntoIterator<Item = Div>) -> Self {
        self.more
            .extend(all.into_iter().map(IntoElement::into_any_element));
        self
    }
    /// It stands above its part, or under it where there is no room, and never leaves the picture to a side.
    pub fn tip(mut self, tip: Option<Tip>, l: &Look) -> Self {
        let Some(t) = tip else { return self };
        let lines = t.lines.len() as f32;
        let (wide, high) = (196., 34. + 17. * lines);
        let over = t.y > high + 10. || self.high < high + t.y + 26.;
        let card = frost(l)
            .rounded(u(l.round(13.)))
            .w(u(wide))
            .px(u(12.))
            .py(u(8.))
            .child(
                said(t.title)
                    .text_size(u(12.))
                    .font_weight(FontWeight::BOLD),
            )
            .children(t.lines.into_iter().map(|t| {
                said(t)
                    .text_size(u(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(l.muted)
            }));
        let y = if over { t.y - high - 8. } else { t.y + 26. };
        // it is drawn after everything else, the next card does not cover it
        self.more.push(
            div()
                .absolute()
                .left(u(t.x))
                .top(u(y))
                .child(deferred(Keeps {
                    child: card.into_any_element(),
                    half: wide / 2.,
                }))
                .into_any_element(),
        );
        self
    }
}
impl IntoElement for Plot {
    type Element = Stateful<Div>;
    fn into_element(self) -> Self::Element {
        let (spots, name, over, paint) = (self.spots, self.name, self.over, self.paint);
        let left = over.clone();
        let seen = spots.clone();
        div()
            .id(name)
            .w_full()
            .h(u(self.high))
            .relative()
            .on_mouse_move(move |e, window, cx| {
                let Some(b) = seen.borrow().get(name).copied() else {
                    return;
                };
                let one = f32::from(at(1., window));
                let p = e.position - b.origin;
                let p = point(f32::from(p.x) / one, f32::from(p.y) / one);
                over(Some((p, f32::from(b.size.width) / one)), cx)
            })
            .on_hover(move |on, _, cx| {
                if !on {
                    left(None, cx)
                }
            })
            .child(
                canvas(
                    move |b, window, _| {
                        let was = spots.borrow_mut().insert(name, b);
                        // the first time, and after the window has got another size, it is drawn once more
                        if was.is_none_or(|w| (w.size.width - b.size.width).abs() > px(0.5)) {
                            window.request_animation_frame()
                        }
                    },
                    move |b, _, window, _| {
                        let one = at(1., window);
                        if let Some(f) = paint {
                            f(&mut Pen {
                                from: b.origin,
                                one,
                                window,
                            })
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.more)
    }
}
/// It hangs in the middle of a point, moved aside so that it stays in the window.
struct Keeps {
    child: AnyElement,
    half: f32,
}
impl Element for Keeps {
    type RequestLayoutState = ();
    type PrepaintState = ();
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
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let one = at(1., window);
        let room = window.viewport_size();
        let edge = one * 14.;
        let x = (b.left() - one * self.half)
            .min(room.width - edge - b.size.width)
            .max(edge);
        let y = b.top().min(room.height - edge - b.size.height).max(edge);
        window.with_element_offset(point(x - b.left(), y - b.top()), |window| {
            self.child.prepaint(window, cx);
        })
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn an_axis_ends_at_a_round_number() {
        let all: Vec<_> = [0., 0.013, 0.9, 1., 7., 21., 1200., 4_400_000.]
            .iter()
            .map(|n| round_up(*n))
            .collect();
        for (n, want) in all.iter().zip([0., 0.015, 1., 1., 8., 25., 1200., 5e6]) {
            assert!((n - want).abs() <= want * 1e-9, "{n} {want}")
        }
    }
}
