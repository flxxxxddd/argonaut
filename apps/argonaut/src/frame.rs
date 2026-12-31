//! The edge of the window, where the desktop does not draw one: a handle to move it by, and its buttons.
use argonaut_ui::*;
use gpui::{prelude::*, *};

/// The buttons of a Mac stand in its corner, and so much room they take there.
pub const LIGHTS: f32 = if cfg!(target_os = "macos") { 70. } else { 0. };

/// The strip at the top that the window is moved by.
pub fn handle(window: &Window, _: &App) -> impl IntoElement + use<> {
    let _ = window;
    div()
        .id("handle")
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(u(56.))
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |e, w, _| {
            if e.click_count == 2 {
                w.zoom_window()
            } else {
                w.start_window_move()
            }
        })
}
/// Buttons only where nobody else draws them.
pub fn buttons(window: &Window, cx: &App) -> Option<AnyElement> {
    let Decorations::Client { .. } = window.window_decorations() else {
        return None;
    };
    if cfg!(target_os = "macos") {
        return None;
    }
    let l = look(cx);
    let _ = l;
    None
}
