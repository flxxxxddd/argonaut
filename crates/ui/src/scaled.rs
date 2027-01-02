//! Things that are larger or smaller for a moment. Everything here is measured in rems, so a part of the
//! window grows as a whole when the rem inside it does
use std::time::Instant;

use gpui::prelude::*;
use gpui::*;

use crate::motion::{self, Ease};

pub struct Scaled {
    scale: f32,
    child: AnyElement,
}

pub fn scaled(scale: f32, child: impl IntoElement) -> Scaled {
    Scaled {
        scale,
        child: child.into_any_element(),
    }
}

impl Scaled {
    fn rem(&self, window: &Window) -> Option<Pixels> {
        (self.scale != 1.).then(|| window.rem_size() * self.scale.max(0.01))
    }
}

impl Element for Scaled {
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
        let rem = self.rem(window);
        (
            window.with_rem_size(rem, |window| self.child.request_layout(window, cx)),
            (),
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let rem = self.rem(window);
        window.with_rem_size(rem, |window| {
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
        let rem = self.rem(window);
        window.with_rem_size(rem, |window| self.child.paint(window, cx))
    }
}

/// something new comes up into its place; of several each starts a little after the one before it
#[derive(Clone)]
pub struct Arrival {
    pub at: Instant,
    pub index: usize,
    /// how far below it starts, or to the side
    pub from: f32,
    pub aside: f32,
    /// or smaller. Only for what fills the width of its place
    pub small: f32,
    pub step: f32,
}

#[cfg_attr(feature = "pace", track_caller)]
pub fn arrive(at: Instant) -> Arrival {
    #[cfg(feature = "pace")]
    motion::arrives(at, std::panic::Location::caller());
    Arrival {
        at,
        index: 0,
        from: 18.,
        aside: 0.,
        small: 1.,
        step: 40.,
    }
}

impl Arrival {
    pub fn index(mut self, index: usize) -> Self {
        self.index = index;
        self
    }
    pub fn from(mut self, from: f32) -> Self {
        self.from = from;
        self
    }
    pub fn aside(mut self, aside: f32) -> Self {
        self.aside = aside;
        self
    }
    /// how long the next one waits
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }
    pub fn small(mut self, small: f32) -> Self {
        self.small = small;
        self
    }
    pub fn wrap(self, child: impl IntoElement) -> AnyElement {
        let wait = self.step * self.index.min(12) as f32;
        if motion::after(self.at, wait, 420., Ease::Linear) >= 1. {
            return div().w_full().child(child).into_any_element();
        }
        let shown = motion::after(self.at, wait, 220., Ease::Out);
        let up = motion::after(self.at, wait, 420., Ease::Back(1.2));
        let side = motion::after(self.at, wait, 420., Ease::Quint);
        let size = motion::after(self.at, wait, 420., Ease::Back(1.4));
        let k = self.small + (1. - self.small) * size;
        div()
            .w_full()
            .relative()
            .opacity(shown)
            .top(crate::u(self.from * (1. - up)))
            .left(crate::u(self.aside * (1. - side)))
            .child(
                div()
                    .relative()
                    .left(relative((1. - k) / 2.))
                    .w(relative(k))
                    .child(scaled(k, child)),
            )
            .into_any_element()
    }
}
