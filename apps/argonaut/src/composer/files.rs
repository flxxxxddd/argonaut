//! Files that go along: pictures as they are, the rest by name. They glide to their places when one goes.
use std::{path::Path, rc::Rc};

use argonaut_client::protocol::{Pointed, Text};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

const HIGH: f32 = 62.;
const GAP: f32 = 8.;
const NAMED: f32 = 196.;

fn pictured(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default().to_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "bmp", "svg", "avif"].contains(&&*end)
}
/// Where each one stands in a row of this width, and how high all of them are.
fn places(wide: f32, sizes: &[f32]) -> (Vec<(f32, f32)>, f32) {
    let (mut x, mut y, mut out) = (0., 0., vec![]);
    for &w in sizes {
        if x > 0. && x + w > wide {
            (x, y) = (0., y + HIGH + GAP)
        }
        out.push((x, y));
        x += w + GAP
    }
    (out, if sizes.is_empty() { 0. } else { y + HIGH })
}

pub type Remove = Rc<dyn Fn(&Text, &mut Window, &mut App)>;
/// `names` are what they were called, when the path is a copy. With `remove` a click takes one away, without it a
/// click opens it.
pub fn tray(
    id: &'static str,
    files: &[(Text, Option<Text>)],
    remove: Option<Remove>,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let name_of = |f: &(Text, Option<Text>)| -> String {
        f.1.as_ref()
            .map(|n| n.to_string())
            .unwrap_or_else(|| f.0.rsplit('/').next().unwrap_or_default().into())
    };
    let sizes: Vec<_> = files
        .iter()
        .map(|f| if pictured(&name_of(f)) { HIGH } else { NAMED })
        .collect();
    let all: f32 = sizes.iter().map(|w| w + GAP).sum::<f32>() - GAP;
    let seen = window.use_keyed_state((id, 0usize), cx, |_, _| 600f32);
    let wide = *seen.read(cx);
    let (spots, high) = places(wide, &sizes);
    let removing = remove.is_some();
    let measure = canvas(
        move |b, w, cx| {
            let now = f32::from(b.size.width) / f32::from(at(1., w));
            if (*seen.read(cx) - now).abs() > 0.5 {
                seen.update(cx, |s, _| *s = now);
                w.refresh()
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    div()
        .id(id)
        .relative()
        .w_full()
        .h(u(high))
        .child(measure)
        .child(
            // what the user has said stands on the right
            div()
                .absolute()
                .top_0()
                .left(u(if removing { 0. } else { (wide - all).max(0.) }))
                .children(files.iter().zip(sizes).zip(spots).enumerate().map(
                    |(i, ((f, w), (x, y)))| {
                        let name = name_of(f);
                        let k = key((id, &f.0));
                        let x = motion::go(key((k, "x")), x, 300., Ease::Back(1.7));
                        let y = motion::go(key((k, "y")), y, 300., Ease::Back(1.7));
                        let one = file(k, f.0.clone(), name, w, remove.clone(), l);
                        let one = if removing {
                            arrive(first_seen(k, window, cx))
                                .index(i)
                                .from(0.)
                                .small(0.7)
                                .wrap(one)
                        } else {
                            one
                        };
                        div()
                            .absolute()
                            .left(u(x))
                            .top(u(y))
                            .w(u(w))
                            .h(u(HIGH))
                            .child(one)
                    },
                )),
        )
}
fn first_seen(k: u64, window: &mut Window, cx: &mut App) -> std::time::Instant {
    *window
        .use_keyed_state(("seen", k), cx, |_, _| motion::now())
        .read(cx)
}

fn file(
    k: u64,
    path: Text,
    name: String,
    wide: f32,
    remove: Option<Remove>,
    l: &Look,
) -> AnyElement {
    let hot = motion::is_hot(k);
    let picture = pictured(&name);
    let removing = remove.is_some();
    let dim = motion::turn(key((k, "dim")), hot && removing, 140., Ease::Linear);
    let big = 1. + 0.1 * motion::turn(key((k, "big")), hot, 260., Ease::Back(1.7));
    let kind = name
        .rsplit_once('.')
        .map_or("file".to_owned(), |(_, e)| e.to_lowercase());
    let round = u(l.round(16.));
    warmed(div().id(("file", k)), k)
        .relative()
        .w(u(wide))
        .h(u(HIGH))
        .rounded(round)
        .bg(l.card)
        .cursor_pointer()
        .overflow_hidden()
        .map(|d| {
            if picture {
                let muted = l.muted;
                d.child(
                    img(Path::new(&*path).to_path_buf())
                        .size_full()
                        .rounded(round)
                        .object_fit(ObjectFit::Cover)
                        .with_fallback(move || {
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon("photo", 22., muted))
                                .into_any_element()
                        }),
                )
            } else {
                d.child(
                    row()
                        .size_full()
                        .p(u(11.))
                        .gap(u(10.))
                        .child(badge("file", 40., l.accent, l.control))
                        .child(
                            col()
                                .flex_1()
                                .min_w_0()
                                .child(said(name.clone()))
                                .child(label(kind).text_size(u(12.)).text_color(l.muted)),
                        ),
                )
            }
        })
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(round)
                .bg(l.bg.alpha(0.5 * dim))
                .border_1()
                .border_color(if hot { l.accent } else { l.line }),
        )
        .when(removing, |d| {
            let side = 22. * big;
            d.child(
                div()
                    .absolute()
                    .right(u(5. - (side - 22.) / 2.))
                    .top(u(5. - (side - 22.) / 2.))
                    .size(u(side))
                    .rounded_full()
                    .bg(if hot { l.accent } else { l.bg })
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("x", 13., if hot { l.accent_fg } else { l.fg })),
            )
        })
        .on_click(move |_, w, cx| {
            cx.stop_propagation();
            match &remove {
                Some(f) => f(&path, w, cx),
                None => cx.open_with_system(Path::new(&*path)),
            }
        })
        .into_any_element()
}

/// Things on a screen that were pointed at, each with its picture and its name. A click takes one away.
pub fn pointed(
    all: &[Pointed],
    remove: impl Fn(usize, &mut Window, &mut App) + 'static,
    l: &Look,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let remove = Rc::new(remove);
    let all: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(i, p)| {
            // the same thing can be pointed at twice
            let k = key(("pointed", &p.path, &p.name));
            let hot = motion::is_hot(k);
            let edge = motion::dye(key((k, "edge")), if hot { l.accent } else { l.line }, 140.);
            let (remove, ink) = (remove.clone(), l.accent);
            let one = warmed(div().id(("pointed", i)), k)
                .flex()
                .items_center()
                .h(u(46.))
                .pl(u(6.))
                .pr(u(11.))
                .gap(u(9.))
                .rounded(u(l.round(14.)))
                .bg(l.card)
                .border_1()
                .border_color(edge)
                .cursor_pointer()
                .child(
                    div()
                        .flex_none()
                        .size(u(34.))
                        .rounded(u(l.round(9.)))
                        .overflow_hidden()
                        .bg(l.control)
                        .child(
                            img(Path::new(&*p.path).to_path_buf())
                                .size_full()
                                .rounded(u(l.round(9.)))
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(move || {
                                    div()
                                        .size_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(icon("pointer", 16., ink))
                                        .into_any_element()
                                }),
                        ),
                )
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .child(said(one_line(&p.name)).text_size(u(12.)))
                        .child(
                            label("pointed at")
                                .text_size(u(11.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(l.muted),
                        ),
                )
                .child(icon("x", 13., if hot { l.accent } else { l.muted }).flex_none())
                .aria_label(SharedString::from(format!(
                    "leave {} out",
                    one_line(&p.name)
                )))
                .on_click(move |_, w, cx| {
                    cx.stop_propagation();
                    remove(i, w, cx)
                });
            let name = measure(&one_line(&p.name), 12., FontWeight::SEMIBOLD, window);
            div()
                .flex_none()
                .w(u((name + 84.).clamp(150., 260.)))
                .child(
                    arrive(first_seen(k, window, cx))
                        .index(i)
                        .from(0.)
                        .small(0.7)
                        .wrap(one.w_full()),
                )
        })
        .collect();
    div().w_full().flex().flex_wrap().gap(u(GAP)).children(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn files_stand_in_rows() {
        let (at, high) = places(300., &[62., 62., 196., 62.]);
        assert_eq!(at, [(0., 0.), (70., 0.), (0., 70.), (204., 70.)]);
        assert_eq!(high, 132.);
        assert_eq!(places(300., &[]).1, 0.);
        // one that is wider than the row still has a place
        assert_eq!(places(100., &[196.]).0, [(0., 0.)]);
    }
    #[test]
    fn pictures_are_known_by_their_end() {
        assert!(pictured("a.PNG") && !pictured("a.txt") && !pictured("ng"));
    }
}
