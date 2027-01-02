//! What the agent has seen of its work: the pictures of a step, and how a screen was before an answer and after it.
use std::path::Path;

use argonaut_client::protocol::{Message, SceneShot, Text};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{hands::Hands, stage::split::split};

/// How high the pictures of a step are.
const HIGH: f32 = 168.;
/// A screen before and after is not larger than this.
const MOST: f32 = 400.;

fn sized(w: f64, h: f64, room: (f32, f32)) -> (f32, f32) {
    let (w, h) = (w.max(1.) as f32, h.max(1.) as f32);
    let part = (room.0 / w).min(room.1 / h).min(1.);
    (w * part, h * part)
}
/// The pictures of a step side by side. A click opens one as it is.
pub fn shots(all: &[SceneShot], l: &Look) -> Div {
    let named = all.len() > 1;
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .gap(u(10.))
        .children(all.iter().enumerate().map(|(i, s)| {
            let (w, h) = sized(s.w, s.h, (420., HIGH));
            let path = s.path.clone();
            let (muted, back) = (l.muted, l.control);
            let name = one_line(&s.name);
            col()
                .flex_none()
                .gap(u(4.))
                .child(
                    div()
                        .id(("shot", i))
                        .w(u(w))
                        .h(u(h))
                        .max_w_full()
                        .rounded(u(l.round(10.)))
                        .overflow_hidden()
                        .border_1()
                        .border_color(l.line)
                        .bg(back)
                        .cursor_pointer()
                        .hover(|d| d.border_color(l.accent))
                        .child(
                            img(Path::new(&*s.path).to_path_buf())
                                .size_full()
                                .rounded(u(l.round(10.)))
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(move || gone(muted)),
                        )
                        .on_click(move |_, _, cx| cx.open_with_system(Path::new(&*path))),
                )
                .when(named && !name.is_empty(), |d| {
                    d.child(said(name).max_w(u(w)).text_size(u(11.)).text_color(l.muted))
                })
        }))
}
fn gone(ink: Hsla) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .child(icon("photo", 22., ink))
        .into_any_element()
}
/// What was recorded.
pub fn video(path: &Text) -> Div {
    let path = path.clone();
    row().child(
        btn("video")
            .high(36.)
            .icon("video", 16.)
            .text("watch the video")
            .on_click(move |_, _, cx| cx.open_with_system(Path::new(&*path))),
    )
}

/// So much of the picture, in words.
fn so_much(part: f64) -> String {
    match part * 100. {
        p if p >= 99.5 => "all of it is new".into(),
        p if p < 1. => "less than 1% is new".into(),
        p => format!("{p:.0}% is new"),
    }
}
/// How the screen was before the first edit, and how it is at the end, with a line between them that one pulls.
pub fn before_after(
    m: &Message,
    last: bool,
    to: &Hands,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let s = m.seen.as_ref()?;
    let id = key(("seen", &m.id));
    let k = own(&("seen", id).into(), window);
    // the newest one is open, until one says something else
    let wish = window.use_keyed_state(("seen-wish", id), cx, |_, _| None::<bool>);
    let open = wish.read(cx).unwrap_or(last);
    let room = window.use_keyed_state(("seen-room", id), cx, |_, _| 0f32);
    let wide = *room.read(cx);
    let part = motion::turn(key((k, "open")), open, 320., Ease::Quint);
    let arrow = 180. * motion::turn(key((k, "arrow")), open, 300., Ease::Back(1.7));
    let place = s.place.split_once("://").map_or(&*s.place, |p| p.1);
    let place = one_line(place.trim_end_matches('/'));
    let much = so_much(s.part);
    let column = to.column.clone();
    let head = tile(
        ("seen-head", id),
        Tile::new(transparent_black(), l.round(15.)),
        window,
        cx,
        |d, _| {
            d.flex()
                .items_center()
                .px(u(14.))
                .gap(u(9.))
                .child(icon("layers-difference", 17., l.accent).flex_none())
                .child(label("before and after").flex_none())
                .child(
                    said(place)
                        .flex_1()
                        .min_w_0()
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
                .child(
                    label(much)
                        .flex_none()
                        .text_size(u(12.))
                        .text_color(l.accent),
                )
                .child(icon_as("chevron-down", 14., l.muted, 1., arrow))
        },
    )
    .aria_label("the screen before and after this answer")
    .w_full()
    .h(u(44.))
    .on_click(move |_, _, cx| {
        column.update(cx, |c, _| c.hold()).ok();
        wish.update(cx, |w, cx| {
            *w = Some(!open);
            cx.notify()
        })
    });
    let halves = (part > 0. && wide > 0.).then(|| {
        let size = sized(s.w, s.h, (wide, MOST));
        let word = |text: &'static str| {
            label(text)
                .flex_none()
                .text_size(u(11.))
                .text_color(l.muted)
        };
        col()
            .w_full()
            .items_center()
            .px(u(8.))
            .pb(u(10.))
            .gap(u(6.))
            .child(split(
                ("seen-split", id),
                size,
                Path::new(&*s.before).to_path_buf(),
                Some(Path::new(&*s.after).to_path_buf()),
                l.round(12.),
                window,
                cx,
            ))
            .child(
                row()
                    .w(u(size.0))
                    .justify_between()
                    .child(word("before"))
                    .child(word("after")),
            )
    });
    let measure = canvas(
        move |b, w, cx| {
            let now = f32::from(b.size.width) / f32::from(at(1., w));
            if (*room.read(cx) - now).abs() > 0.5 {
                room.update(cx, |r, _| *r = now);
                w.refresh()
            }
        },
        |_, _, _, _| {},
    );
    Some(
        col()
            .w_full()
            .rounded(u(l.round(18.)))
            .bg(l.card)
            .overflow_hidden()
            .child(head)
            .child(
                // as wide as the pictures may be
                div().w_full().px(u(8.)).child(
                    div()
                        .w_full()
                        .h(px(0.))
                        .relative()
                        .child(measure.absolute().inset_0()),
                ),
            )
            .children(halves.map(|h| unfold(("seen-fold", id), part, h)))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn a_picture_fits_and_never_grows() {
        assert_eq!(sized(1280., 800., (640., 400.)), (640., 400.));
        assert_eq!(sized(390., 844., (640., 422.)), (195., 422.));
        assert_eq!(sized(100., 50., (640., 400.)), (100., 50.));
    }
    #[test]
    fn what_is_new_is_said_in_words() {
        assert_eq!(so_much(0.004), "less than 1% is new");
        assert_eq!(so_much(0.124), "12% is new");
        assert_eq!(so_much(1.), "all of it is new");
    }
}
