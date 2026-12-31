//! The edge of the window. A Mac and most desktops draw one. Where nobody does, there is a shadow, corners, a strip with
//! the buttons, and edges to pull.
use argonaut_ui::*;
use gpui::{prelude::*, *};

/// The buttons of a Mac stand in its corner, and so much room they take there.
pub const LIGHTS: f32 = if cfg!(target_os = "macos") { 70. } else { 0. };
/// Where they stand: in one line with our own buttons.
pub const LIGHTS_AT: (f32, f32) = (20., 27.);

/// How far the shadow goes, and from where the window can be pulled.
const SHADOW: f32 = 12.;
const CORNER: f32 = 14.;
const STRIP: f32 = 34.;

/// What is drawn by us, nothing when the desktop does it.
fn ours(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } if cfg!(not(target_os = "macos")) => Some(tiling),
        _ => None,
    }
}
/// How large the inside is, in the lengths of `u`.
pub fn room(window: &Window) -> (f32, f32) {
    let one = f32::from(at(1., window));
    let size = window.viewport_size();
    let (wide, high) = (f32::from(size.width) / one, f32::from(size.height) / one);
    let Some(t) = ours(window).filter(|_| !window.is_fullscreen()) else {
        return (wide, high);
    };
    let edge = |tiled: bool| if tiled { 0. } else { SHADOW / one };
    (
        wide - edge(t.left) - edge(t.right),
        high - edge(t.top) - edge(t.bottom) - STRIP,
    )
}
/// How round its lower corners are, for all that reaches into them.
pub fn corner(window: &Window) -> f32 {
    match ours(window) {
        Some(t) if !t.is_tiled() && !window.is_fullscreen() => CORNER,
        _ => 0.,
    }
}

/// The strip at the top that the window is moved by.
pub fn handle() -> impl IntoElement {
    div()
        .id("handle")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(u(56.))
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, pull)
}
fn pull(e: &MouseDownEvent, window: &mut Window, _: &mut App) {
    // a button or a field that stands on it has taken this press
    if window.default_prevented() {
        return;
    }
    if e.click_count == 2 {
        window.zoom_window()
    } else {
        window.start_window_move()
    }
}

/// The window with all that nobody else draws around it.
pub fn framed(inner: impl IntoElement, l: &Look, window: &mut Window, cx: &App) -> AnyElement {
    let Some(t) = ours(window) else {
        return inner.into_any_element();
    };
    if window.is_fullscreen() {
        window.set_client_inset(px(0.));
        return inner.into_any_element();
    }
    let round = u(corner(window));
    window.set_client_inset(px(SHADOW));
    let shadow = BoxShadow::new(px(0.), px(2.), black().alpha(0.38)).blur_radius(px(SHADOW * 0.8));
    div()
        .id("frame")
        .size_full()
        .when(!t.top, |d| d.pt(px(SHADOW)))
        .when(!t.bottom, |d| d.pb(px(SHADOW)))
        .when(!t.left, |d| d.pl(px(SHADOW)))
        .when(!t.right, |d| d.pr(px(SHADOW)))
        .child(edges())
        .on_mouse_move(|_, window, _| window.refresh())
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            if let Some(edge) = edge_at(e.position, window.viewport_size()) {
                window.start_window_resize(edge)
            }
        })
        .child(
            col()
                .size_full()
                .rounded(round)
                .when(!t.is_tiled(), |d| d.shadow(vec![shadow]))
                .on_mouse_move(|_, _, cx| cx.stop_propagation())
                .child(strip(round, l, window, cx))
                .child(div().w_full().flex_1().min_h_0().child(inner)),
        )
        .into_any_element()
}
fn strip(round: Rems, l: &Look, window: &Window, cx: &App) -> impl IntoElement + use<> {
    let can = window.window_controls();
    let button = |b: WindowButton| {
        let (sign, about) = match b {
            WindowButton::Minimize => ("minus", "put it away"),
            WindowButton::Maximize => ("square", "as large as it can be"),
            WindowButton::Close => ("x", "close"),
        };
        let there = match b {
            WindowButton::Minimize => can.minimize,
            WindowButton::Maximize => can.maximize,
            WindowButton::Close => true,
        };
        there.then(|| {
            btn(b.id())
                .square(26.)
                .round(13.)
                .bare()
                .icon(sign, 14.)
                .about(about)
                .on_click(move |_, window, _| match b {
                    WindowButton::Minimize => window.minimize_window(),
                    WindowButton::Maximize => window.zoom_window(),
                    WindowButton::Close => window.remove_window(),
                })
        })
    };
    let (left, right) = sides(cx);
    let side = |all: Vec<WindowButton>| {
        row()
            .min_w(u(90.))
            .gap(u(2.))
            .children(all.into_iter().filter_map(button))
    };
    row()
        .id("strip")
        .w_full()
        .h(u(STRIP))
        .flex_none()
        .px(u(6.))
        .rounded_t(round)
        .bg(l.panel)
        .on_mouse_down(MouseButton::Left, pull)
        .on_mouse_down(MouseButton::Right, |e, window, _| {
            window.show_window_menu(e.position)
        })
        .child(side(left))
        .child(
            label("argonaut")
                .flex_1()
                .text_center()
                .text_size(u(12.))
                .text_color(l.muted),
        )
        .child(side(right).justify_end())
}
/// The buttons where the desktop wants them.
fn sides(cx: &App) -> (Vec<WindowButton>, Vec<WindowButton>) {
    match cx.button_layout() {
        Some(b) => (
            b.left.into_iter().flatten().collect(),
            b.right.into_iter().flatten().collect(),
        ),
        None => (
            vec![],
            vec![
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close,
            ],
        ),
    }
}
/// The hand shows which way an edge can be pulled.
fn edges() -> impl IntoElement {
    canvas(
        |_, window, _| {
            let all = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
            window.insert_hitbox(all, HitboxBehavior::Normal)
        },
        |_, hitbox, window, _| {
            let Some(edge) = edge_at(window.mouse_position(), window.viewport_size()) else {
                return;
            };
            let hand = match edge {
                ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
                ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
            };
            window.set_cursor_style(hand, &hitbox)
        },
    )
    .absolute()
    .size_full()
}
fn edge_at(p: Point<Pixels>, size: Size<Pixels>) -> Option<ResizeEdge> {
    let near = px(SHADOW);
    let (top, bottom) = (p.y < near, p.y > size.height - near);
    let (left, right) = (p.x < near, p.x > size.width - near);
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        (.., true) => ResizeEdge::Right,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn an_edge_is_found_by_its_place() {
        let all = size(px(800.), px(600.));
        let at = |x: f32, y: f32| edge_at(point(px(x), px(y)), all);
        assert_eq!(at(3., 3.), Some(ResizeEdge::TopLeft));
        assert_eq!(at(797., 597.), Some(ResizeEdge::BottomRight));
        assert_eq!(at(400., 2.), Some(ResizeEdge::Top));
        assert_eq!(at(799., 300.), Some(ResizeEdge::Right));
        assert_eq!(at(400., 300.), None);
    }
}
