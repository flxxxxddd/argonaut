//! How the window looks. What is not chosen here follows the desktop.
use argonaut_ui::{
    look::{Choice, choose, hex},
    motion::{self, Ease, key},
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::parts::two;

/// Colours to choose from, those that can be read on both backs.
const INKS: [(&str, &str); 8] = [
    ("coral", "#ef8f82"),
    ("amber", "#f0b26b"),
    ("moss", "#a3c585"),
    ("mint", "#7fcfb4"),
    ("sky", "#83bdf0"),
    ("iris", "#a9a8f5"),
    ("orchid", "#d49be4"),
    ("rose", "#f191b2"),
];
/// So big, in hundredths.
const SIZES: &[u64] = &[80, 90, 100, 110, 125, 150, 175];

#[derive(Default)]
pub struct Appearance {
    /// it could not be kept
    error: String,
}
impl Appearance {
    fn choose(&mut self, change: impl FnOnce(&mut Choice), cx: &mut Context<Self>) {
        self.error = choose(change, cx)
            .err()
            .map_or(String::new(), |e| e.to_string());
        cx.refresh_windows();
        cx.notify()
    }
    /// What a row does with what was picked.
    fn does<T: 'static>(
        cx: &Context<Self>,
        f: impl Fn(&mut Choice, T) + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let me = cx.weak_entity();
        move |v, _, cx| {
            me.update(cx, |a, cx| a.choose(|c| f(c, v), cx)).ok();
        }
    }
    fn inks(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let now = l.choice.accent.clone();
        let mut all = vec![];
        for (name, color) in INKS {
            let on = now.as_deref() == Some(color);
            let id = ElementId::from(name);
            let k = own(&id, window);
            let size = motion::turn(key((k, "on")), on, 320., Ease::Back(2.4));
            let hot = motion::turn(key((k, "hot")), motion::is_hot(k), 160., Ease::Out);
            let Some(ink) = hex(color) else { continue };
            all.push(
                reached(lively(div().id(id), k), 18., l)
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .size(u(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(u(24. + 4. * hot + 8. * size))
                            .rounded_full()
                            .bg(ink)
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(size > 0., |d| {
                                d.child(icon_as(
                                    "check",
                                    16.,
                                    hex("#201215").unwrap_or(l.bg),
                                    size,
                                    0.,
                                ))
                            }),
                    )
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.choose(|c| c.accent = Some(color.into()), cx)
                    })),
            )
        }
        row()
            .w_full()
            .flex_wrap()
            .px(u(14.))
            .pb(u(14.))
            .gap(u(4.))
            .children(all)
    }
}
impl Render for Appearance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let c = l.choice.clone();
        let own = c != Choice::default();
        let inks = self.inks(&l, window, cx);
        let accent = entry("accent")
            .detail(if c.accent.is_some() {
                "one of your own"
            } else {
                "the one of the desktop"
            })
            .when(c.accent.is_some(), |r| {
                r.end(
                    btn("no-accent")
                        .text("as the desktop")
                        .on_click(cx.listener(|a, _, _, cx| a.choose(|c| c.accent = None, cx))),
                )
            })
            .below(inks);
        let left = col()
            .child(
                set("theme")
                    .row(entry("mode").seg(
                        [("", "as the desktop"), ("light", "light"), ("dark", "dark")],
                        c.mode.clone().unwrap_or_default(),
                        Self::does(cx, |c, v: &'static str| {
                            c.mode = (!v.is_empty()).then(|| v.to_owned())
                        }),
                    ))
                    .row(accent),
            )
            .child(
                set("background").index(1).row(
                    entry("panels")
                        .detail(if l.glass {
                            "one sees through a little"
                        } else {
                            "nothing shines through"
                        })
                        .seg(
                            [("solid", "solid"), ("glass", "glass")],
                            if l.glass { "glass" } else { "solid" },
                            Self::does(cx, |c, v: &'static str| c.glass = Some(v == "glass")),
                        ),
                ),
            );
        let speed = match l.speed {
            s if s > 1.3 => "1.6",
            s if s < 0.8 => "0.6",
            _ => "1",
        };
        let right = col()
            .child(
                set("size").row(entry("size of everything").detail("in hundredths").count(
                    Some((l.zoom * 100.).round() as u64),
                    SIZES,
                    Self::does(cx, |c, v: Option<u64>| {
                        c.zoom = v.map(|n| (n as f32 / 100.).clamp(0.7, 2.))
                    }),
                )),
            )
            .child(
                set("motion")
                    .index(1)
                    .row(entry("animations").switch(
                        l.speed > 0.01,
                        Self::does(cx, |c, on: bool| c.speed = Some(on as u8 as f32)),
                    ))
                    .rows((l.speed > 0.01).then(|| {
                        entry("speed").seg(
                            [("1.6", "calm"), ("1", "normal"), ("0.6", "fast")],
                            speed,
                            Self::does(cx, |c, v: &'static str| c.speed = v.parse().ok()),
                        )
                    })),
            )
            .when(own, |d| {
                d.child(
                    btn("as-it-was")
                        .bare()
                        .icon("arrow-back-up", 15.)
                        .text("all of it as the desktop has it")
                        .on_click(
                            cx.listener(|a, _, _, cx| a.choose(|c| *c = Choice::default(), cx)),
                        ),
                )
            })
            .when(!self.error.is_empty(), |d| {
                d.child(quiet(self.error.clone(), &l).px(u(6.)).text_color(l.danger))
            });
        two(window, left, right)
    }
}
