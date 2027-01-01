//! text that can be selected and copied, across the paragraphs that belong together, and links in it
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::*;
use unicode_segmentation::UnicodeSegmentation;

use crate::look::Look;

/// a place in a group of texts: which of them, and the byte in it
type Place = (usize, usize);

/// what is selected. There is only one at a time
#[derive(Default)]
struct Selection {
    group: u64,
    from: Place,
    to: Place,
    drags: bool,
    texts: BTreeMap<usize, SharedString>,
    /// where each text of the group is on the screen
    spots: BTreeMap<usize, Bounds<Pixels>>,
}
impl Global for Selection {}

impl Selection {
    fn ends(&self) -> (Place, Place) {
        if self.from <= self.to {
            (self.from, self.to)
        } else {
            (self.to, self.from)
        }
    }
    fn within(&self, group: u64, order: usize, len: usize) -> Option<Range<usize>> {
        if self.group != group || self.from == self.to {
            return None;
        }
        let (a, z) = self.ends();
        if order < a.0 || order > z.0 {
            return None;
        }
        let from = if order == a.0 { a.1.min(len) } else { 0 };
        let to = if order == z.0 { z.1.min(len) } else { len };
        (from < to).then_some(from..to)
    }
    /// the text that is the closest to a point, first by its height
    fn nearest(&self, p: Point<Pixels>) -> Option<usize> {
        let off = |a: Pixels, z: Pixels, x: Pixels| (a - x).max(x - z).max(px(0.));
        self.spots
            .iter()
            .map(|(i, b)| {
                (
                    off(b.top(), b.bottom(), p.y),
                    off(b.left(), b.right(), p.x),
                    *i,
                )
            })
            .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
            .map(|x| x.2)
    }
    fn text(&self) -> String {
        self.texts
            .iter()
            .filter_map(|(order, t)| self.within(self.group, *order, t.len()).map(|r| &t[r]))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// the text that is selected in the window, if any
pub fn selected(cx: &App) -> Option<String> {
    cx.try_global::<Selection>()
        .map(Selection::text)
        .filter(|t| !t.is_empty())
}
pub fn unselect(cx: &mut App) {
    if cx.has_global::<Selection>() {
        cx.set_global(Selection::default())
    }
}

// ── what is looked for ──
pub type Places = Rc<dyn Fn(&str) -> Rc<Vec<Range<usize>>>>;
type Seen = Rc<dyn Fn(Spot, &mut Window, &mut App)>;
/// Places that are lit in all the texts of an element.
#[derive(Clone)]
pub struct Sought {
    /// where they are in a text
    pub places: Places,
    /// the one that is looked at, counted through the texts in the order they are drawn
    pub at: Option<usize>,
    /// 0 to 1: how far it has come since it is that one, and how much of the light there is
    pub pop: f32,
    pub shown: f32,
    /// it is told where that one was drawn
    pub seen: Seen,
}
pub struct Spot {
    pub at: Bounds<Pixels>,
    /// what it can be scrolled in, besides the talk
    pub inside: Option<ScrollHandle>,
}
thread_local! {
    /// what is lit while an element is painted, and how many places there were before
    static LIT: RefCell<Option<(Sought, usize)>> = const { RefCell::new(None) };
}
/// Every text in it shows what is looked for.
pub fn sought(s: Option<Sought>, inside: AnyElement) -> AnyElement {
    match s {
        Some(s) => Lit { s, inside }.into_any_element(),
        None => inside,
    }
}
struct Lit {
    s: Sought,
    inside: AnyElement,
}
impl Element for Lit {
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
        (self.inside.request_layout(window, cx), ())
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
        self.inside.prepaint(window, cx);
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
        LIT.set(Some((self.s.clone(), 0)));
        self.inside.paint(window, cx);
        LIT.set(None)
    }
}
/// So many are lit in one text, besides the one that is looked at.
const MANY: usize = 400;

type Open = Rc<dyn Fn(&str, &mut Window, &mut App)>;

pub struct Words {
    text: SharedString,
    styled: StyledText,
    group: u64,
    order: usize,
    links: Vec<(Range<usize>, SharedString)>,
    open: Option<Open>,
    /// where the last letter is, for a pen that writes
    pen: bool,
    scroll: Option<ScrollHandle>,
    lit: Option<Hsla>,
}

pub fn words(text: impl Into<SharedString>, group: u64, order: usize) -> Words {
    let text: SharedString = text.into();
    Words {
        styled: StyledText::new(text.clone()),
        text,
        group,
        order,
        links: vec![],
        open: None,
        pen: false,
        scroll: None,
        lit: None,
    }
}

impl Words {
    pub fn runs(mut self, runs: Vec<TextRun>) -> Self {
        if !self.text.is_empty() {
            self.styled = StyledText::new(self.text.clone()).with_runs(runs)
        }
        self
    }
    pub fn highlights(mut self, h: Vec<(Range<usize>, HighlightStyle)>) -> Self {
        self.styled = StyledText::new(self.text.clone()).with_highlights(h);
        self
    }
    pub fn links(
        mut self,
        links: Vec<(Range<usize>, SharedString)>,
        open: impl Fn(&str, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.links = links;
        self.open = Some(Rc::new(open));
        self
    }
    /// what it is scrolled in, so a place in it can be brought into view
    pub fn within(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }
    /// the light of what is looked for, where the usual one is not seen
    pub fn lit(mut self, ink: Hsla) -> Self {
        self.lit = Some(ink);
        self
    }
    /// a dot after the last letter that breathes
    pub fn pen(mut self, on: bool) -> Self {
        self.pen = on;
        self
    }
}

fn index(layout: &TextLayout, p: Point<Pixels>, text: &str) -> usize {
    let i = match layout.index_for_position(p) {
        Ok(i) | Err(i) => i.min(text.len()),
    };
    (0..=i)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0)
}
/// What a piece of the text covers, line by line.
fn lines(layout: &TextLayout, b: Bounds<Pixels>, r: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let (Some(p), Some(q)) = (
        layout.position_for_index(r.start),
        layout.position_for_index(r.end),
    ) else {
        return vec![];
    };
    let high = layout.line_height();
    let mut out = vec![];
    let mut y = p.y;
    while y <= q.y {
        let from = if y == p.y { p.x } else { b.left() };
        let to = if y == q.y { q.x } else { b.right() };
        if to > from {
            out.push(Bounds::from_corners(point(from, y), point(to, y + high)))
        }
        y += high
    }
    out
}
fn word(text: &str, i: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .find(|(a, w)| *a <= i && i < a + w.len())
        .map_or(i..i, |(a, w)| a..a + w.len())
}

impl Words {
    /// What is looked for has a light under it, and the one that is looked at a stronger one.
    fn light(&self, layout: &TextLayout, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let Some((s, before)) = LIT.with_borrow(Clone::clone) else {
            return;
        };
        let places = (s.places)(&self.text);
        if places.is_empty() {
            return;
        }
        LIT.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.1 += places.len()
            }
        });
        let here = s.at.and_then(|at| at.checked_sub(before));
        let ink = self.lit.unwrap_or(cx.global::<Look>().amber);
        let one = window.rem_size() / 16.;
        let seen = window.content_mask().bounds;
        for (i, r) in places.iter().enumerate() {
            if i >= MANY && here != Some(i) {
                continue;
            }
            for (n, line) in lines(layout, b, r).into_iter().enumerate() {
                if here == Some(i) {
                    if n == 0 {
                        let inside = self.scroll.clone();
                        (s.seen)(Spot { at: line, inside }, window, cx)
                    }
                    let line = line.dilate(one * (1. + 5. * (1. - s.pop)));
                    window.paint_quad(
                        fill(line, ink.alpha(0.5 * s.shown))
                            .corner_radii(one * 5.)
                            .border_widths(one * 1.5)
                            .border_color(ink.alpha(0.95 * s.shown)),
                    )
                } else if line.intersects(&seen) {
                    window.paint_quad(fill(line, ink.alpha(0.24 * s.shown)).corner_radii(one * 4.))
                }
            }
        }
    }
}

impl Element for Words {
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
        id: Option<&GlobalElementId>,
        i: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.styled.request_layout(id, i, window, cx)
    }
    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        i: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        s: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.styled.prepaint(id, i, b, s, window, cx);
        window.insert_hitbox(b, HitboxBehavior::Normal)
    }
    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        i: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        s: &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let (group, order, text) = (self.group, self.order, self.text.clone());
        let accent = cx.global::<Look>().accent;
        if !cx.has_global::<Selection>() {
            cx.set_global(Selection::default())
        }
        // ── what is selected lies under the letters ──
        if cx.global::<Selection>().group == group {
            let all = cx.global_mut::<Selection>();
            all.texts.insert(order, text.clone());
            all.spots.insert(order, b);
        }
        if let Some(r) = cx.global::<Selection>().within(group, order, text.len()) {
            for line in lines(&layout, b, &r) {
                window.paint_quad(fill(line, accent.alpha(0.3)).corner_radii(px(3.)))
            }
        }
        self.light(&layout, b, window, cx);
        self.styled.paint(id, i, b, s, &mut (), window, cx);
        if self.pen
            && let Some(p) = layout.position_for_index(text.len())
        {
            let size = if crate::motion::moves() {
                crate::motion::steady();
                1. - 0.45 * crate::motion::breath(920.)
            } else {
                1.
            };
            let d = window.rem_size() * (9. / 16.);
            let c = p + point(d * 0.55 + px(5.), layout.line_height() / 2.);
            window.paint_quad(
                fill(
                    Bounds::centered_at(c, gpui::size(d * size, d * size)),
                    accent,
                )
                .corner_radii(d * size / 2.),
            )
        }

        // ── the pointer ──
        let link = {
            let (links, layout) = (self.links.clone(), layout.clone());
            move |p: Point<Pixels>| {
                let i = layout.index_for_position(p).ok()?;
                links
                    .iter()
                    .find(|(r, _)| r.contains(&i))
                    .map(|(_, l)| l.clone())
            }
        };
        let over = hitbox.is_hovered(window) && link(window.mouse_position()).is_some();
        window.set_cursor_style(
            if over {
                CursorStyle::PointingHand
            } else {
                CursorStyle::IBeam
            },
            hitbox,
        );
        {
            let (hitbox, layout, text) = (hitbox.clone(), layout.clone(), text.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                    return;
                }
                if !hitbox.is_hovered(window) {
                    return;
                }
                let i = index(&layout, e.position, &text);
                let r = match e.click_count {
                    1 => i..i,
                    2 => word(&text, i),
                    _ => 0..text.len(),
                };
                let was = cx.global::<Selection>();
                let from = if e.modifiers.shift && was.group == group {
                    was.from
                } else {
                    (order, r.start)
                };
                cx.set_global(Selection {
                    group,
                    from,
                    to: (order, r.end),
                    drags: e.click_count == 1,
                    texts: BTreeMap::from([(order, text.clone())]),
                    spots: BTreeMap::from([(order, b)]),
                });
                window.refresh();
            });
        }
        {
            let (layout, text) = (layout.clone(), text.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let s = cx.global::<Selection>();
                if !s.drags || s.group != group {
                    return;
                }
                if e.pressed_button != Some(MouseButton::Left) {
                    cx.global_mut::<Selection>().drags = false;
                    return;
                }
                // the closest text takes it, and the ones between are whole
                if s.nearest(e.position) != Some(order) {
                    return;
                }
                let to = (order, index(&layout, e.position, &text));
                if s.to != to {
                    cx.global_mut::<Selection>().to = to;
                    window.refresh()
                }
            });
        }
        let open = self.open.clone();
        let hitbox = hitbox.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            let s = cx.global_mut::<Selection>();
            if s.group != group {
                return;
            }
            s.drags = false;
            if s.from == s.to
                && hitbox.is_hovered(window)
                && let Some(l) = link(e.position)
                && let Some(f) = &open
            {
                f(&l, window, cx)
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_selection_goes_over_paragraphs_in_both_directions() {
        let texts: BTreeMap<usize, SharedString> = [(0, "first line"), (1, "второй"), (2, "third")]
            .into_iter()
            .map(|(i, t)| (i, t.into()))
            .collect();
        let mut s = Selection {
            group: 1,
            from: (0, 6),
            to: (2, 2),
            drags: false,
            texts,
            spots: BTreeMap::new(),
        };
        assert_eq!(s.text(), "line\nвторой\nth");
        std::mem::swap(&mut s.from, &mut s.to);
        assert_eq!(s.text(), "line\nвторой\nth");
        assert_eq!(s.within(2, 0, 5), None);
        s.to = s.from;
        assert_eq!(s.text(), "");
        let line = |y: f32| Bounds::new(point(px(0.), px(y)), size(px(50.), px(20.)));
        s.spots = BTreeMap::from([(0, line(0.)), (1, line(30.)), (2, line(60.))]);
        let near = |y: f32| s.nearest(point(px(90.), px(y)));
        assert_eq!(
            (near(-5.), near(24.), near(27.), near(900.)),
            (Some(0), Some(0), Some(1), Some(2))
        );
    }

    #[test]
    fn a_word_is_found_under_the_pointer() {
        assert_eq!(word("read the file", 6), 5..8);
        assert_eq!(word("", 0), 0..0);
    }
}
