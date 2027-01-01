//! Small pieces that several places of the window are made of.
use argonaut_client::keys;
use argonaut_ui::{
    Look, at, icon_as,
    look::tint,
    motion::{self, Ease},
    own, row, said, u,
};
use gpui::{prelude::*, *};

/// One key as it looks on a keyboard.
pub fn cap(text: impl Into<SharedString>, l: &Look) -> Div {
    div()
        .min_w(u(26.))
        .h(u(24.))
        .px(u(8.))
        .rounded(u(8.))
        .bg(l.control)
        .border_b_2()
        .border_color(l.line)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(said(text).text_size(u(12.)))
}
/// All keys of a shortcut, `main-shift-t`.
pub fn caps(chord: &str, mac: bool, l: &Look) -> Div {
    row().flex_none().gap(u(4.)).children(
        keys::caps(chord)
            .into_iter()
            .map(|k| cap(keys::cap(k, mac).to_owned(), l)),
    )
}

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

/// Who was chosen, one over the edge of the other. A new one jumps out.
pub fn faces(
    id: &'static str,
    brands: &[&'static str],
    side: f32,
    back: Hsla,
    l: &Look,
    window: &mut Window,
) -> Div {
    let k = own(&id.into(), window);
    let over = side * 0.24;
    row()
        .flex_none()
        .pl(u(over))
        .children(brands.iter().enumerate().map(|(i, brand)| {
            let size = motion::go_from(motion::key((k, i)), 0.3, 1., 320., Ease::Back(2.4));
            div()
                .ml(u(-over))
                .size(u(side))
                .flex_none()
                .rounded_full()
                .bg(tint(back, l.fg.alpha(0.1)))
                .border(u(1.5))
                .border_color(back)
                .flex()
                .items_center()
                .justify_center()
                .child(icon_as(brand, side * 0.56, l.fg, size, 0.))
        }))
}
/// How wide that is.
pub fn faces_wide(n: usize, side: f32) -> f32 {
    side + (n.max(1) - 1) as f32 * side * 0.76
}
