//! New lines do not jump in: all of the talk moves up smoothly by what was added.
use std::{cell::Cell, rc::Rc, time::Instant};

use argonaut_ui::{at, motion, motion::Ease};
use gpui::{prelude::*, *};

/// How far the talk may be behind, and how much taller than its place the list is, so there is something to see above.
pub const MOST: f32 = 120.;

/// It lives as long as the column.
#[derive(Clone, Default)]
pub struct Lag(Rc<Cell<State>>);
#[derive(Clone, Copy, Default)]
struct State {
    /// how high the line that is written was, and which one
    tall: Pixels,
    whose: u64,
    from: f32,
    at: Option<Instant>,
    ms: f32,
    quint: bool,
}
impl Lag {
    /// Another chat comes in from a little below.
    pub fn enter(&self) {
        self.0.set(State {
            from: 34.,
            at: Some(motion::now()),
            ms: 460.,
            quint: true,
            ..Default::default()
        })
    }
    fn now(&self) -> f32 {
        let s = self.0.get();
        let ease = if s.quint { Ease::Quint } else { Ease::Out };
        s.at.map_or(0., |t| {
            s.from * (1. - motion::after(t, 0., s.ms.max(1.), ease))
        })
    }
    fn grown(&self, whose: u64, tall: Pixels, one: Pixels, room: Pixels) {
        let mut s = self.0.get();
        let by = tall - s.tall;
        if s.whose == whose && s.tall > one && by > px(0.) && by < room && motion::moves() {
            s.from = (self.now() + by / one).min(MOST);
            (s.at, s.ms, s.quint) = (Some(motion::now()), 320., false)
        }
        (s.whose, s.tall) = (whose, tall);
        self.0.set(s)
    }
}

/// The list with its lag. `last` is the line that is being written once more: how high it has got has to be known
/// before the list is laid out.
pub fn lagging(lag: Lag, last: Option<(u64, AnyElement)>, list: List) -> impl IntoElement {
    div().size_full().relative().overflow_hidden().child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .top(argonaut_ui::u(-MOST))
            .child(Lagging {
                lag,
                last,
                list: list.size_full().into_any_element(),
            }),
    )
}
struct Lagging {
    lag: Lag,
    last: Option<(u64, AnyElement)>,
    list: AnyElement,
}
impl Element for Lagging {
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
        let style = Style {
            size: size(relative(1.).into(), relative(1.).into()),
            ..Default::default()
        };
        let inside = self.list.request_layout(window, cx);
        (window.request_layout(style, [inside], cx), ())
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
        if let Some((whose, mut last)) = self.last.take() {
            let room = size(
                AvailableSpace::Definite(b.size.width),
                AvailableSpace::MinContent,
            );
            let tall = last.layout_as_root(room, window, cx).height;
            self.lag.grown(whose, tall, one, b.size.height)
        }
        // whole pixels: letters between them would shimmer
        let k = window.scale_factor();
        let by = px((self.lag.now() * f32::from(one) * k).round() / k);
        window.with_element_offset(point(px(0.), by), |window| {
            self.list.prepaint(window, cx);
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
        self.list.paint(window, cx)
    }
}
