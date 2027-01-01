//! the small pieces that everything is drawn with
use gpui::prelude::*;
use gpui::*;

use crate::look::{Look, lighter, tint};
use crate::motion::{self, Ease, key};
use crate::scaled::scaled;

/// a length as it is meant at the usual size of the window
pub fn u(n: f32) -> Rems {
    rems(n / 16.)
}
/// the same in pixels of now
pub fn at(n: f32, window: &Window) -> Pixels {
    window.rem_size() * (n / 16.)
}

pub fn look(cx: &App) -> Look {
    cx.global::<Look>().clone()
}

/// the key of the movement of an element: its name and the names of all that it lies in
pub fn own(id: &ElementId, window: &mut Window) -> u64 {
    window.with_global_id(id.clone(), |g, _| key(g))
}

pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// letters stay as they are written: `--check` is no dash and a check
pub fn letters() -> FontFeatures {
    static OFF: std::sync::LazyLock<FontFeatures> = std::sync::LazyLock::new(|| {
        FontFeatures(std::sync::Arc::new(vec![
            ("calt".into(), 0),
            ("liga".into(), 0),
        ]))
    });
    OFF.clone()
}
/// how wide a line of text is, in the lengths of `u`
pub fn measure(text: &str, size: f32, weight: FontWeight, window: &Window) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let k = window.rem_size() / px(16.);
    let style = window.text_style();
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..style.font()
        },
        color: black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text.to_string().into(), px(size * k), &[run], None);
    line.width() / px(k)
}

// ── text ──

/// a line of the window itself: all of it in small letters
pub fn label(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    said(text.to_lowercase())
}
/// a line that is not ours: it stays as it was written
pub fn said(text: impl Into<SharedString>) -> Div {
    line().child(text.into())
}
/// a line of the usual size, for what is more than a text
pub fn line() -> Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(13.))
        .line_height(relative(1.4))
}
/// a quiet explanation of several lines
pub fn quiet(text: impl Into<SharedString>, l: &Look) -> Div {
    div()
        .w_full()
        .min_w_0()
        .text_size(u(12.))
        .line_height(relative(1.4))
        .font_weight(FontWeight::MEDIUM)
        .text_color(l.muted)
        .child(text.into())
}

pub fn icon(name: &str, size: f32, color: impl Into<Hsla>) -> Svg {
    svg()
        .path(format!("{name}.svg"))
        .size(u(size))
        .flex_none()
        .text_color(color)
}
/// the same, larger or smaller and turned by degrees
pub fn icon_as(name: &str, size: f32, color: impl Into<Hsla>, scale: f32, degrees: f32) -> Svg {
    let mut t = Transformation::scale(gpui::size(scale, scale));
    if degrees != 0. {
        t = t.with_rotation(radians(degrees.to_radians()))
    }
    icon(name, size, color).with_transformation(t)
}

/// a thin line between things
pub fn rule(l: &Look) -> Div {
    div().h(px(1.)).w_full().flex_none().bg(l.line)
}

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}

/// it knows about the pointer over it and the finger on it
pub fn lively(d: Stateful<Div>, k: u64) -> Stateful<Div> {
    warmed(d, k)
        .on_mouse_down(MouseButton::Left, move |_, w, _| {
            motion::press(k, true);
            w.refresh()
        })
        .on_mouse_up(MouseButton::Left, move |_, w, _| {
            motion::press(k, false);
            w.refresh()
        })
        .on_mouse_up_out(MouseButton::Left, move |_, w, _| {
            if motion::is_down(k) {
                motion::press(k, false);
                w.refresh()
            }
        })
}
/// It can be reached with the keyboard. A press of the mouse leaves the focus where it is: one writes on.
pub fn reached(d: Stateful<Div>, round: f32, l: &Look) -> Stateful<Div> {
    let ring = l.accent;
    d.tab_index(0)
        .rounded(u(round))
        .focus_visible(move |s| s.border_2().border_color(ring))
        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
}
/// only the pointer
pub fn warmed(d: Stateful<Div>, k: u64) -> Stateful<Div> {
    d.on_hover(move |h, w, _| {
        motion::hot(k, *h);
        w.refresh()
    })
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// ── a button: icon, text or both ──
#[derive(IntoElement)]
pub struct Btn {
    id: ElementId,
    icon: SharedString,
    text: SharedString,
    icon_size: f32,
    icon_turn: f32,
    icon_flip: bool,
    font: f32,
    pad: f32,
    high: f32,
    wide: Option<f32>,
    least: f32,
    most: f32,
    round: Option<f32>,
    base: Option<Hsla>,
    face: Option<Hsla>,
    selected: bool,
    enabled: bool,
    verbatim: bool,
    warm: Option<f32>,
    about: SharedString,
    focus: Option<FocusHandle>,
    drawn: Option<AnyElement>,
    after: Option<(SharedString, f32, Hsla, f32)>,
    click: Option<Click>,
}

pub fn btn(id: impl Into<ElementId>) -> Btn {
    Btn {
        id: id.into(),
        icon: "".into(),
        text: "".into(),
        icon_size: 18.,
        icon_turn: 0.,
        icon_flip: false,
        font: 13.,
        pad: 22.,
        high: 32.,
        wide: None,
        least: 0.,
        most: f32::MAX,
        round: None,
        base: None,
        face: None,
        selected: false,
        enabled: true,
        verbatim: false,
        warm: None,
        about: "".into(),
        focus: None,
        drawn: None,
        after: None,
        click: None,
    }
}

impl Btn {
    /// one more icon behind the text, turned by degrees
    pub fn icon_after(
        mut self,
        name: impl Into<SharedString>,
        size: f32,
        ink: Hsla,
        turn: f32,
    ) -> Self {
        self.after = Some((name.into(), size, ink, turn));
        self
    }
    /// a picture of your own in the place of an icon
    pub fn drawn(mut self, face: impl IntoElement) -> Self {
        self.drawn = Some(face.into_any_element());
        self
    }
    pub fn icon(mut self, name: impl Into<SharedString>, size: f32) -> Self {
        (self.icon, self.icon_size) = (name.into(), size);
        self
    }
    pub fn turned(mut self, degrees: f32) -> Self {
        self.icon_turn = degrees;
        self
    }
    /// the icon as in a mirror
    pub fn flipped(mut self) -> Self {
        self.icon_flip = true;
        self
    }
    /// the icon turns this far while the pointer is over it
    pub fn turns(mut self, degrees: f32) -> Self {
        self.warm = Some(degrees);
        self
    }
    pub fn text(mut self, text: impl Into<SharedString>) -> Self {
        self.text = text.into();
        self
    }
    /// the text is not ours
    pub fn verbatim(mut self) -> Self {
        self.verbatim = true;
        self
    }
    pub fn font(mut self, size: f32) -> Self {
        self.font = size;
        self
    }
    pub fn pad(mut self, pad: f32) -> Self {
        self.pad = pad;
        self
    }
    pub fn high(mut self, high: f32) -> Self {
        self.high = high;
        self
    }
    pub fn wide(mut self, wide: f32) -> Self {
        self.wide = Some(wide);
        self
    }
    pub fn square(self, side: f32) -> Self {
        self.high(side).wide(side)
    }
    pub fn least(mut self, wide: f32) -> Self {
        self.least = wide;
        self
    }
    pub fn most(mut self, wide: f32) -> Self {
        self.most = wide;
        self
    }
    pub fn round(mut self, radius: f32) -> Self {
        self.round = Some(radius);
        self
    }
    pub fn base(mut self, color: Hsla) -> Self {
        self.base = Some(color);
        self
    }
    /// nothing behind it until the pointer comes
    pub fn bare(self) -> Self {
        self.base(transparent_black())
    }
    pub fn face(mut self, color: Hsla) -> Self {
        self.face = Some(color);
        self
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    /// what it does, for those who do not see it
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = text.into();
        self
    }
    /// the keyboard can be sent to it
    pub fn focus(mut self, handle: &FocusHandle) -> Self {
        self.focus = Some(handle.clone());
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
    /// how wide it will be
    pub fn width(&self, window: &Window) -> f32 {
        self.needs(window).min(self.most)
    }
    /// how wide it would be with all of its text
    pub fn needs(&self, window: &Window) -> f32 {
        self.wide.unwrap_or_else(|| {
            if self.text.is_empty() {
                return self.high;
            }
            let text = if self.verbatim {
                self.text.to_string()
            } else {
                self.text.to_lowercase()
            };
            let icon = if self.icon.is_empty() {
                0.
            } else {
                self.icon_size + 7.
            };
            let after = self.after.as_ref().map_or(0., |a| a.1 + 7.);
            (measure(&text, self.font, FontWeight::SEMIBOLD, window) + 1. + icon + after + self.pad)
                .max(self.least)
        })
    }
}

/// the colour of something that can be clicked
pub fn surface(k: u64, base: Hsla, selected: bool, enabled: bool, l: &Look) -> Hsla {
    let hot = motion::is_hot(k) && enabled;
    let to = match (selected, hot) {
        (true, true) => lighter(l.accent, 1.06),
        (true, false) => l.accent,
        (false, true) if base.a == 0. => l.accent.alpha(0.18),
        (false, true) => tint(base, l.accent.alpha(0.18)),
        (false, false) if base.a == 0. => l.accent.alpha(0.),
        (false, false) => base,
    };
    motion::dye(key((k, "surface")), to, 150.)
}

impl RenderOnce for Btn {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let needs = self.needs(window);
        let wide = needs.min(self.most);
        let bg = surface(
            k,
            self.base.unwrap_or(l.control),
            self.selected,
            self.enabled,
            &l,
        );
        let ink = self
            .face
            .unwrap_or(if self.selected { l.accent_fg } else { l.fg });
        let ink = motion::dye(key((k, "ink")), ink, 150.);
        let turn = self.icon_turn
            + self.warm.map_or(0., |by| {
                by * motion::turn(key((k, "warm")), motion::is_hot(k), 420., Ease::Back(1.7))
            });
        let size = motion::squeeze(k);
        let name = self.id.to_string();
        let shape = row()
            .h(u(self.high))
            .w(u(wide))
            .justify_center()
            .gap(u(7.))
            // what is left of a text that is cut does not touch the edges
            .when(needs > wide, |d| d.px(u(self.pad / 2.)))
            .rounded(u(self.round.unwrap_or((self.high * 0.36).min(14.))))
            .bg(bg)
            .children(self.drawn)
            .when(!self.icon.is_empty(), |d| {
                let mut t =
                    Transformation::scale(gpui::size(if self.icon_flip { -1. } else { 1. }, 1.));
                if turn != 0. {
                    t = t.with_rotation(radians(turn.to_radians()))
                }
                d.child(icon(&self.icon, self.icon_size, ink).with_transformation(t))
            })
            .when(!self.text.is_empty(), |d| {
                d.child(
                    if self.verbatim {
                        said(self.text.clone())
                    } else {
                        label(self.text.clone())
                    }
                    .text_size(u(self.font))
                    .text_color(ink),
                )
            })
            .when_some(self.after, |d, (name, size, ink, turn)| {
                d.child(icon_as(&name, size, ink, 1., turn))
            });
        let about = if self.about.is_empty() {
            self.text.clone()
        } else {
            self.about.clone()
        };
        let enabled = self.enabled;
        let round = self.round.unwrap_or((self.high * 0.36).min(14.));
        let place = lively(
            div()
                .id(self.id)
                .debug_selector(move || name)
                .role(Role::Button)
                .aria_label(about)
                .flex_none()
                .h(u(self.high))
                .w(u(wide))
                .flex()
                .items_center()
                .justify_center()
                .opacity(if enabled { 1. } else { 0.45 }),
            k,
        );
        if enabled {
            reached(place, round, &l)
        } else {
            place
        }
        .when_some(self.focus, |d, f| d.track_focus(&f))
        .when(enabled, |d| d.cursor_pointer())
        .child(scaled(size, shape))
        .when_some(self.click.filter(|_| enabled), |d, f| {
            d.on_click(move |e, w, cx| {
                cx.stop_propagation();
                f(e, w, cx)
            })
        })
    }
}

// ── anything clickable with a rounded background ──

/// How a tile looks at rest.
pub struct Tile {
    pub base: Hsla,
    pub selected: bool,
    pub enabled: bool,
    pub radius: f32,
}
impl Tile {
    pub fn new(base: Hsla, radius: f32) -> Self {
        Self {
            base,
            selected: false,
            enabled: true,
            radius,
        }
    }
    pub fn selected(mut self, on: bool) -> Self {
        self.selected = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
}
/// `inside` is drawn in a box that sinks a little under the finger. It is told whether the pointer is over it.
pub fn tile(
    id: impl Into<ElementId>,
    how: Tile,
    window: &mut Window,
    cx: &App,
    inside: impl FnOnce(Div, bool) -> Div,
) -> Stateful<Div> {
    let Tile {
        base,
        selected,
        enabled,
        radius,
    } = how;
    let (id, l) = (id.into(), look(cx));
    let k = own(&id, window);
    let bg = surface(k, base, selected, enabled, &l);
    let name = id.to_string();
    let size = motion::squeeze(k);
    let hot = motion::is_hot(k);
    lively(
        div()
            .id(id)
            .debug_selector(move || name)
            .role(Role::Button)
            .opacity(if enabled { 1. } else { 0.45 }),
        k,
    )
    .when(enabled, |d| d.cursor_pointer())
    .child(
        div()
            .size_full()
            .relative()
            .left(relative((1. - size) / 2.))
            .top(relative((1. - size) / 2.))
            .w(relative(size))
            .h(relative(size))
            .child(scaled(
                size,
                inside(div().size_full().rounded(u(radius)).bg(bg), hot),
            )),
    )
}

// ── on or off ──
type Flip = Box<dyn Fn(bool, &mut Window, &mut App)>;
#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    enabled: bool,
    click: Option<Flip>,
}
pub fn toggle(id: impl Into<ElementId>, on: bool) -> Toggle {
    Toggle {
        id: id.into(),
        on,
        enabled: true,
        click: None,
    }
}
impl Toggle {
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn on_flip(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.click = Some(Box::new(f));
        self
    }
}
impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let bg = motion::dye(k, if self.on { l.accent } else { l.control }, 150.);
        let ink = motion::dye(
            key((k, "knob")),
            if self.on { l.accent_fg } else { l.muted },
            150.,
        );
        // it stretches faster than it moves, so the end of the track holds it
        let wide = motion::go(
            key((k, "wide")),
            if motion::is_down(k) { 24. } else { 18. },
            150.,
            Ease::Out,
        );
        let x = motion::go(
            key((k, "x")),
            if self.on { 1. } else { 0. },
            320.,
            Ease::Back(1.6),
        );
        let x = (4. + (44. - wide - 8.) * x).clamp(2., 44. - wide - 2.);
        let (on, enabled, name) = (self.on, self.enabled, self.id.to_string());
        lively(
            div()
                .id(self.id)
                .debug_selector(move || name)
                .role(Role::Switch)
                .flex_none()
                .relative()
                .w(u(44.))
                .h(u(26.))
                .rounded(u(13.))
                .bg(bg)
                .opacity(if enabled { 1. } else { 0.4 }),
            k,
        )
        .when(enabled, |d| d.cursor_pointer())
        .child(
            div()
                .absolute()
                .top(u(4.))
                .left(u(x))
                .w(u(wide))
                .h(u(18.))
                .rounded(u(9.))
                .bg(ink),
        )
        .when_some(self.click.filter(|_| enabled), |d, f| {
            d.on_click(move |_, w, cx| {
                cx.stop_propagation();
                f(!on, w, cx)
            })
        })
    }
}

// ── one of a few ──
pub type Pick = Box<dyn Fn(&'static str, &mut Window, &mut App)>;
#[derive(IntoElement)]
pub struct Seg {
    id: ElementId,
    options: Vec<(&'static str, SharedString)>,
    value: SharedString,
    pick: Option<Pick>,
}
/// `options`: the value and what is written
pub fn seg(
    id: impl Into<ElementId>,
    options: impl IntoIterator<Item = (&'static str, &'static str)>,
    value: impl Into<SharedString>,
) -> Seg {
    Seg {
        id: id.into(),
        options: options.into_iter().map(|(v, t)| (v, t.into())).collect(),
        value: value.into(),
        pick: None,
    }
}
impl Seg {
    pub fn on_pick(mut self, f: impl Fn(&'static str, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Some(Box::new(f));
        self
    }
}
impl RenderOnce for Seg {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&self.id, window);
        let wide: Vec<f32> = self
            .options
            .iter()
            .map(|(_, t)| measure(&t.to_lowercase(), 12., FontWeight::SEMIBOLD, window) + 25.)
            .collect();
        // the light goes over to the one that was picked
        let at = self.options.iter().position(|o| *o.0 == *self.value);
        let (to, size) = at.map_or((0., 0.), |i| (wide[..i].iter().sum::<f32>(), wide[i]));
        let x = motion::go(key((k, "x")), to, 280., Ease::Back(1.2));
        let w = motion::go(key((k, "w")), size, 280., Ease::Out);
        let pick = self.pick.map(std::rc::Rc::new);
        div()
            .id(self.id)
            .flex_none()
            .relative()
            .h(u(34.))
            .p(u(3.))
            .rounded(u(12.))
            .bg(l.control)
            .flex()
            .child(
                div()
                    .absolute()
                    .top(u(3.))
                    .left(u(3. + x))
                    .w(u(w))
                    .h(u(28.))
                    .rounded(u(10.))
                    .bg(l.accent),
            )
            .children(self.options.into_iter().enumerate().map(|(i, (v, t))| {
                let on = at == Some(i);
                let hot = {
                    let k = key((k, i));
                    (k, motion::is_hot(k))
                };
                let ink = if on {
                    l.accent_fg
                } else if hot.1 {
                    l.fg
                } else {
                    l.muted
                };
                let pick = pick.clone();
                lively(
                    div()
                        .id(("seg", i))
                        .debug_selector(move || format!("seg-{v}"))
                        .w(u(wide[i]))
                        .h(u(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        // the window is not moved by it where it stands on a handle
                        .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default()),
                    hot.0,
                )
                .child(
                    label(t)
                        .text_size(u(12.))
                        .text_color(motion::dye(hot.0, ink, 150.)),
                )
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    if let Some(f) = &pick {
                        f(v, w, cx)
                    }
                })
            }))
    }
}

/// what lies over a page that waits behind it. It has no edge at the top
pub fn veil(force: f32, l: &Look) -> Div {
    let dim = l.bg.alpha(0.4 * force);
    div()
        .absolute()
        .inset_0()
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(relative(0.12))
                .bg(linear_gradient(
                    180.,
                    linear_color_stop(dim.alpha(0.), 0.),
                    linear_color_stop(dim, 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w_full()
                .h(relative(0.88))
                .bg(dim),
        )
}

/// the back of a card that hangs over a page
pub fn frost(l: &Look) -> Div {
    // nothing can be blurred inside of a window, so nothing may show through either
    let back = tint(l.bg.alpha(1.), l.float);
    div()
        .rounded(u(l.radius))
        .bg(linear_gradient(
            180.,
            linear_color_stop(tint(back, l.accent.alpha(0.08)), 0.),
            linear_color_stop(back, 1.),
        ))
        .border_1()
        .border_color(l.border)
        .shadow(l.shadow())
        .occlude()
}

/// for a page that scrolls: it thins out where there is more of it. `color` is what lies behind
pub fn fade(top: f32, bottom: f32, color: Hsla) -> Div {
    let edge = |high: f32, angle: f32| {
        div()
            .absolute()
            .left_0()
            .w_full()
            .h(u(high))
            .bg(linear_gradient(
                angle,
                linear_color_stop(color, 0.),
                linear_color_stop(color.alpha(0.), 1.),
            ))
    };
    div()
        .absolute()
        .inset_0()
        .when(top > 0.5, |d| d.child(edge(top, 180.).top_0()))
        .when(bottom > 0.5, |d| d.child(edge(bottom, 0.).bottom_0()))
}
