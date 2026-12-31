//! Small pieces that several places of the window are made of.
use argonaut_ui::at;
use gpui::{prelude::*, *};

/// How wide something was when it was drawn the last time, in the lengths of `u`.
pub fn wide(id: &'static str, window: &mut Window, cx: &mut App) -> f32 {
    *window
        .use_keyed_state(("wide", key(id)), cx, |_, _| 0f32)
        .read(cx)
}
/// It is drawn as it is, and how wide it was is known afterwards.
pub fn measured(
    id: &'static str,
    child: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let kept = window.use_keyed_state(("wide", key(id)), cx, |_, _| 0f32);
    div().relative().flex_none().child(child).child(
        canvas(
            move |b, w, cx| {
                let now = f32::from(b.size.width) / f32::from(at(1., w));
                if (*kept.read(cx) - now).abs() > 0.5 {
                    kept.update(cx, |k, _| *k = now);
                    w.refresh()
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}
fn key(id: &'static str) -> usize {
    argonaut_ui::motion::key(id) as usize
}

/// How high it was when it was drawn the last time, and the same thing to be drawn now.
pub fn tall(
    id: impl Into<ElementId>,
    child: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> (f32, Div) {
    let kept = window.use_keyed_state(id.into(), cx, |_, _| 0f32);
    let known = *kept.read(cx);
    let measure = canvas(
        move |b, w, cx| {
            let now = f32::from(b.size.height) / f32::from(at(1., w));
            if (*kept.read(cx) - now).abs() > 0.25 {
                kept.update(cx, |k, _| *k = now);
                w.refresh()
            }
        },
        |_, _, _, _| {},
    );
    let it = div()
        .w_full()
        .relative()
        .child(child)
        .child(measure.absolute().inset_0());
    (known, it)
}
