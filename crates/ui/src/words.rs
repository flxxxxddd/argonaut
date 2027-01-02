//! text that can be selected and copied, across the paragraphs that belong together, and links in it
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::*;
use unicode_segmentation::UnicodeSegmentation;

use crate::formula::Formula;
use crate::look::Look;

/// a place in a group of texts: which of them, and the byte in it
type Place = (usize, usize);

/// What a text says, where it is not what is drawn: a formula has empty space in the line it stands in, and is
/// copied and found as it was written
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    text: SharedString,
    /// a piece that is drawn, and what it says
    swaps: Rc<[(Range<usize>, Range<usize>)]>,
}
impl Told {
    /// where a place of what is drawn is in what is said; in the middle of a swap it is one of its ends
    fn told(&self, i: usize, end: bool) -> usize {
        let mut more = 0;
        for (a, b) in self.swaps.iter() {
            if i <= a.start {
                break;
            }
            if i < a.end {
                return if end { b.end } else { b.start };
            }
            more = b.end as isize - a.end as isize
        }
        (i as isize + more) as usize
    }
    fn drawn(&self, r: &Range<usize>) -> Range<usize> {
        let at = |i: usize, end: bool| {
            let mut more = 0;
            for (a, b) in self.swaps.iter() {
                if i <= b.start {
                    break;
                }
                if i < b.end {
                    return if end { a.end } else { a.start };
                }
                more = a.end as isize - b.end as isize
            }
            (i as isize + more) as usize
        };
        at(r.start, false)..at(r.end, true)
    }
    fn says(&self, r: Range<usize>) -> &str {
        let r = self.told(r.start, false)..self.told(r.end, true);
        self.text.get(r).unwrap_or_default()
    }
    /// a place in the middle of a swap is the end of it that is closer
    fn whole(&self, i: usize) -> usize {
        match self.swaps.iter().find(|(a, _)| a.start < i && i < a.end) {
            Some((a, _)) if i - a.start < a.end - i => a.start,
            Some((a, _)) => a.end,
            None => i,
        }
    }
}
/// a formula in a line
#[derive(Clone, Debug)]
pub struct Inlay {
    /// the empty space that is left for it, and what it says
    pub at: Range<usize>,
    pub told: Range<usize>,
    pub formula: Rc<Formula>,
    /// where the space of each of its pieces begins, and how wide one letter of it is
    pub cells: Vec<usize>,
    pub cell: Pixels,
    pub em: Pixels,
    pub ink: Hsla,
    /// 0 to 1, from its beginning
    pub shown: f32,
}

/// what is selected. There is only one at a time
#[derive(Default)]
struct Selection {
    group: u64,
    from: Place,
    to: Place,
    drags: bool,
    texts: BTreeMap<usize, (Told, usize)>,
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
            .filter_map(|(order, (t, len))| {
                self.within(self.group, *order, *len).map(|r| t.says(r))
            })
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
/// The keys that copy, for what is marked. False when they are others, or nothing is marked.
pub fn copies(e: &KeyDownEvent, cx: &mut App) -> bool {
    let k = &e.keystroke;
    if !matches!(&*k.key, "c" | "insert") || !k.modifiers.secondary(cx) || k.modifiers.shift {
        return false;
    }
    let Some(t) = selected(cx) else { return false };
    cx.write_to_clipboard(ClipboardItem::new_string(t));
    true
}
pub fn unselect(cx: &mut App) {
    if cx.has_global::<Selection>() {
        cx.set_global(Selection::default())
    }
}

// ── what is looked for ──
pub type Places = Rc<dyn Fn(&str) -> Rc<Vec<Range<usize>>>>;
pub type Seen = Rc<dyn Fn(Spot, &mut Window, &mut App)>;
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
/// A sentence that is read aloud right now, in one of the texts of an element.
#[derive(Clone)]
pub struct Aloud {
    /// which text it is, as `prose::aloud` counts them, and where in it
    pub order: usize,
    pub at: Range<usize>,
    /// how far the voice is in it, and how much of the light there is, 0 to 1
    pub part: f32,
    pub shown: f32,
    /// it is told where it was drawn
    pub seen: Option<Seen>,
}
thread_local! {
    /// what is lit while an element is painted, and how many places there were before
    static LIT: RefCell<Option<(Sought, usize)>> = const { RefCell::new(None) };
    static ALOUD: RefCell<Vec<Aloud>> = const { RefCell::new(vec![]) };
}
/// Every text in it shows what is looked for.
pub fn sought(s: Option<Sought>, inside: AnyElement) -> AnyElement {
    match s {
        Some(s) => lit(Some(s), vec![], inside),
        None => inside,
    }
}
/// The same with what is read aloud in it: the sentence that goes, and the one that comes.
pub fn lit(sought: Option<Sought>, aloud: Vec<Aloud>, inside: AnyElement) -> AnyElement {
    if sought.is_none() && aloud.is_empty() {
        return inside;
    }
    Lit {
        sought,
        aloud,
        inside,
    }
    .into_any_element()
}
struct Lit {
    sought: Option<Sought>,
    aloud: Vec<Aloud>,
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
        LIT.set(self.sought.clone().map(|s| (s, 0)));
        ALOUD.set(self.aloud.clone());
        self.inside.paint(window, cx);
        ALOUD.set(vec![]);
        LIT.set(None)
    }
}
/// A picture says the same as a text that is not drawn: the one that is looked at is the whole picture.
pub(crate) fn sought_in(text: &str, b: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let Some((s, before)) = LIT.with_borrow(Clone::clone) else {
        return;
    };
    let places = (s.places)(text).len();
    LIT.with_borrow_mut(|l| {
        if let Some(l) = l {
            l.1 += places
        }
    });
    if s.at
        .and_then(|at| at.checked_sub(before))
        .is_some_and(|i| i < places)
    {
        (s.seen)(
            Spot {
                at: b,
                inside: None,
            },
            window,
            cx,
        )
    }
}
/// A word of such a picture has a light when it is looked for.
pub(crate) fn lit_word(text: &str, b: Bounds<Pixels>, window: &mut Window, cx: &App) {
    let Some((s, _)) = LIT.with_borrow(Clone::clone) else {
        return;
    };
    if !(s.places)(text).is_empty() {
        let one = window.rem_size() / 16.;
        let ink = cx.global::<Look>().amber.alpha(0.4 * s.shown);
        window.paint_quad(fill(b.dilate(one * 2.), ink).corner_radii(one * 4.))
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
    told: Told,
    inlays: Vec<Inlay>,
}

pub fn words(text: impl Into<SharedString>, group: u64, order: usize) -> Words {
    let text: SharedString = text.into();
    Words {
        styled: StyledText::new(text.clone()),
        told: Told {
            text: text.clone(),
            ..Default::default()
        },
        inlays: vec![],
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
    /// It has formulas in it, and with them it says something else than what is drawn.
    pub fn inlays(mut self, all: Vec<Inlay>, says: impl Into<SharedString>) -> Self {
        self.told = Told {
            text: says.into(),
            swaps: all.iter().map(|i| (i.at.clone(), i.told.clone())).collect(),
        };
        self.inlays = all;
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

/// Where the letters are. The layout knows it only for a text that begins at the left.
#[derive(Clone)]
struct Letters {
    layout: TextLayout,
    at: Bounds<Pixels>,
    /// how far each row is from the left
    leans: Rc<[Pixels]>,
}
impl Letters {
    fn new(layout: TextLayout, at: Bounds<Pixels>, align: TextAlign) -> Self {
        let share = match align {
            TextAlign::Left => 0.,
            TextAlign::Center => 0.5,
            TextAlign::Right => 1.,
        };
        let mut leans = vec![];
        if share > 0. {
            for line in layout.line_layouts() {
                let all = &line.unwrapped_layout;
                let ends = line
                    .wrap_boundaries
                    .iter()
                    .map(|w| all.runs[w.run_ix].glyphs[w.glyph_ix].position.x)
                    .chain([all.width]);
                let mut from = px(0.);
                for end in ends {
                    leans.push((at.size.width - (end - from)) * share);
                    from = end
                }
            }
        }
        Letters {
            layout,
            at,
            leans: leans.into(),
        }
    }
    fn lean(&self, y: Pixels) -> Pixels {
        let row = ((y - self.at.top()) / self.layout.line_height()).max(0.) as usize;
        let last = self.leans.last().copied().unwrap_or_default();
        self.leans.get(row).copied().unwrap_or(last)
    }
    fn of(&self, i: usize) -> Option<Point<Pixels>> {
        let p = self.layout.position_for_index(i)?;
        let middle = p.y + self.layout.line_height() / 2.;
        Some(point(p.x + self.lean(middle), p.y))
    }
    fn index(&self, p: Point<Pixels>) -> Result<usize, usize> {
        self.layout
            .index_for_position(point(p.x - self.lean(p.y), p.y))
    }
    fn nearest(&self, p: Point<Pixels>, text: &str) -> usize {
        let i = match self.index(p) {
            Ok(i) | Err(i) => i.min(text.len()),
        };
        (0..=i)
            .rev()
            .find(|i| text.is_char_boundary(*i))
            .unwrap_or(0)
    }
    /// What a piece of the text covers, line by line.
    fn lines(&self, r: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let (Some(p), Some(q)) = (self.of(r.start), self.of(r.end)) else {
            return vec![];
        };
        let high = self.layout.line_height();
        let mut out = vec![];
        let mut y = p.y;
        while y <= q.y {
            let lean = self.lean(y + high / 2.);
            let from = if y == p.y { p.x } else { self.at.left() + lean };
            let to = if y == q.y { q.x } else { self.at.right() };
            if to > from {
                out.push(Bounds::from_corners(point(from, y), point(to, y + high)))
            }
            y += high
        }
        out
    }
}
fn word(text: &str, i: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .find(|(a, w)| *a <= i && i < a + w.len())
        .map_or(i..i, |(a, w)| a..a + w.len())
}

impl Words {
    /// What is looked for has a light under it, and the one that is looked at a stronger one.
    fn light(&self, all: &Letters, window: &mut Window, cx: &mut App) {
        let Some((s, before)) = LIT.with_borrow(Clone::clone) else {
            return;
        };
        let places = (s.places)(&self.told.text);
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
            let r = self.told.drawn(r);
            for (n, line) in all.lines(&r).into_iter().enumerate() {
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

impl Words {
    /// The sentence that is heard has a light under it, and the voice moves through it.
    fn voiced(&self, all: &Letters, window: &mut Window, cx: &mut App) {
        let now = ALOUD.with_borrow(|a| a.iter().find(|a| a.order == self.order).cloned());
        let Some(a) = now else { return };
        let accent = cx.global::<Look>().accent;
        let one = window.rem_size() / 16.;
        let lines = all.lines(&self.told.drawn(&a.at));
        let whole: Pixels = lines.iter().map(|l| l.size.width).sum();
        let mut left = whole * a.part;
        for (n, line) in lines.into_iter().enumerate() {
            if n == 0
                && let Some(seen) = &a.seen
            {
                let inside = self.scroll.clone();
                seen(Spot { at: line, inside }, window, cx)
            }
            let done = left.clamp(px(0.), line.size.width);
            left -= done;
            // the lines stand close, so a little air is between them
            let mut line = line;
            line.origin.x -= one * 3.;
            line.origin.y += one * 1.;
            line.size.width += one * 6.;
            line.size.height -= one * 2.;
            let round = one * 6.;
            window.paint_quad(fill(line, accent.alpha(0.13 * a.shown)).corner_radii(round));
            if done > px(0.) {
                let mut line = line;
                line.size.width = (done + one * 6.).min(line.size.width);
                window.paint_quad(fill(line, accent.alpha(0.19 * a.shown)).corner_radii(round))
            }
        }
    }
    fn formulas(&self, all: &Letters, window: &mut Window, cx: &mut App) {
        let layout = &all.layout;
        for i in &self.inlays {
            let Some(line) = layout.line_layout_for_index(i.at.start) else {
                continue;
            };
            let line = &line.unwrapped_layout;
            let high = layout.line_height();
            let base = (high - line.ascent - line.descent) / 2. + line.ascent;
            let pieces = i.formula.pieces();
            // the first one on this line: the others keep their distance to it
            let mut first: Option<(Point<Pixels>, f32)> = None;
            for (n, (cell, piece)) in i.cells.iter().zip(&pieces).enumerate() {
                let one = self.text[*cell..].chars().next().map_or(0, char::len_utf8);
                let Some(p) = all.of(cell + one) else {
                    continue;
                };
                let (from, start) = match first {
                    Some((q, start)) if q.y == p.y => (q, start),
                    _ => {
                        let q = point(p.x - i.cell, p.y);
                        first = Some((q, piece.start));
                        (q, piece.start)
                    }
                };
                let at = point(from.x + i.em * (piece.start - start), from.y + base);
                let room = i.em * 0.2;
                let up = i.em * i.formula.high + room;
                let all = Bounds::new(
                    point(at.x - room, at.y - up),
                    size(
                        i.em * (piece.end - piece.start) + room * 2.,
                        up + i.em * i.formula.deep + room,
                    ),
                );
                if !all.intersects(&window.content_mask().bounds) {
                    continue;
                }
                let mut paint = |window: &mut Window| {
                    i.formula
                        .paint(n, at, i.em, i.ink.alpha(i.ink.a * i.shown), window, cx)
                };
                if i.shown < 1. {
                    let mut bounds = all;
                    bounds.size.width *= i.shown;
                    window.with_content_mask(Some(ContentMask { bounds }), paint)
                } else {
                    paint(window)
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
        let align = window.text_style().text_align;
        let layout = Letters::new(self.styled.layout().clone(), b, align);
        let (group, order, text) = (self.group, self.order, self.text.clone());
        let accent = cx.global::<Look>().accent;
        if !cx.has_global::<Selection>() {
            cx.set_global(Selection::default())
        }
        // ── what is selected lies under the letters ──
        if cx.global::<Selection>().group == group {
            let all = cx.global_mut::<Selection>();
            all.texts.insert(order, (self.told.clone(), text.len()));
            all.spots.insert(order, b);
        }
        if let Some(r) = cx.global::<Selection>().within(group, order, text.len()) {
            for line in layout.lines(&r) {
                window.paint_quad(fill(line, accent.alpha(0.3)).corner_radii(px(3.)))
            }
        }
        self.voiced(&layout, window, cx);
        self.light(&layout, window, cx);
        self.styled.paint(id, i, b, s, &mut (), window, cx);
        self.formulas(&layout, window, cx);
        if self.pen
            && let Some(p) = layout.of(text.len())
        {
            let size = if crate::motion::moves() {
                crate::motion::steady();
                1. - 0.45 * crate::motion::breath(920.)
            } else {
                1.
            };
            let d = window.rem_size() * (9. / 16.);
            let c = p + point(d * 0.55 + px(5.), layout.layout.line_height() / 2.);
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
                let i = layout.index(p).ok()?;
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
            let told = self.told.clone();
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                    return;
                }
                if !hitbox.is_hovered(window) {
                    return;
                }
                let i = layout.nearest(e.position, &text);
                let inside = told.swaps.iter().find(|(a, _)| a.contains(&i));
                let r = match (e.click_count, inside) {
                    (1, _) => {
                        let i = told.whole(i);
                        i..i
                    }
                    (2, Some((a, _))) => a.clone(),
                    (2, None) => word(&text, i),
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
                    texts: BTreeMap::from([(order, (told.clone(), text.len()))]),
                    spots: BTreeMap::from([(order, b)]),
                });
                window.refresh();
            });
        }
        {
            let (layout, text, told) = (layout.clone(), text.clone(), self.told.clone());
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
                let to = (order, told.whole(layout.nearest(e.position, &text)));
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
            #[cfg(target_os = "linux")]
            let drew = s.drags && s.from != s.to;
            s.drags = false;
            #[cfg(target_os = "linux")]
            if drew && let Some(t) = selected(cx) {
                // the middle button puts it in, in any program
                cx.write_to_primary(ClipboardItem::new_string(t))
            }
            let s = cx.global::<Selection>();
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
        let texts = [(0, "first line"), (1, "второй"), (2, "third")]
            .into_iter()
            .map(|(i, t)| {
                let told = Told {
                    text: t.into(),
                    ..Default::default()
                };
                (i, (told, t.len()))
            })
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
    fn a_formula_says_what_it_was_written_as() {
        // "so ___ and __!" is drawn, and "so $x^2$ and $y$!" is said
        let t = Told {
            text: "so $x^2$ and $y$!".into(),
            swaps: Rc::new([(3..6, 3..8), (11..13, 13..16)]),
        };
        assert_eq!(t.says(0..14), "so $x^2$ and $y$!");
        assert_eq!(t.says(0..4), "so $x^2$", "a part of it is all of it");
        assert_eq!(t.says(5..8), "$x^2$ a");
        assert_eq!(t.says(6..11), " and ");
        assert_eq!(
            (t.whole(4), t.whole(5), t.whole(6), t.whole(8)),
            (3, 6, 6, 8)
        );
        assert_eq!(t.drawn(&(9..12)), 7..10);
        assert_eq!(t.drawn(&(5..6)), 3..6);
        assert_eq!(t.drawn(&(16..17)), 13..14);
    }

    #[test]
    fn a_word_is_found_under_the_pointer() {
        assert_eq!(word("read the file", 6), 5..8);
        assert_eq!(word("", 0), 0..0);
    }
}
