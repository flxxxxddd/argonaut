//! A card above the composer that waits for the user: it comes up from there, folds to its head, and leaves when it
//! was answered.
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::parts::tall;

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Card {
    pub icon: &'static str,
    pub title: SharedString,
    /// the title is not ours
    pub verbatim: bool,
    pub dye: Hsla,
    pub open: bool,
    /// how high it may get
    pub most: f32,
    /// the keyboard is in it
    pub lit: bool,
    pub roll: Roll,
    /// what stands in its head
    pub extras: AnyElement,
    pub rows: AnyElement,
    /// the buttons: they stay in sight while the rest scrolls
    pub ends: AnyElement,
    pub on_fold: Click,
}
impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let l = look(cx);
        let k = own(&"card".into(), window);
        let (inside, rows) = tall("card-rows", self.rows, window, cx);
        let (foot, ends) = tall("card-ends", self.ends, window, cx);
        let known = inside > 0.;
        let full = 56. + inside + 12. + foot + 16.;
        let high = motion::go(
            key((k, "high")),
            if self.open { full.min(self.most) } else { 52. },
            if known { 300. } else { 0. },
            Ease::Back(0.8),
        );
        let shown = motion::turn(key((k, "shown")), self.open, 180., Ease::Out);
        let arrow = 180. * motion::turn(key((k, "arrow")), !self.open, 300., Ease::Back(1.7));
        let edge = motion::dye(
            key((k, "edge")),
            self.dye.alpha(if self.lit { 0.9 } else { 0.45 }),
            180.,
        );
        let back = l.waiting(self.dye);
        div()
            .w_full()
            .h(u(high))
            .relative()
            .overflow_hidden()
            .rounded(u(l.round(22.)))
            .bg(back)
            .child(
                row()
                    .id("card-head")
                    .w_full()
                    .h(u(52.))
                    .pl(u(14.))
                    .pr(u(18.))
                    .gap(u(12.))
                    .cursor_pointer()
                    .on_click(self.on_fold)
                    .child(
                        badge(self.icon, 28., self.dye, self.dye.alpha(0.18))
                            .rounded(u(l.round(10.))),
                    )
                    .child(
                        if self.verbatim {
                            said(self.title)
                        } else {
                            label(self.title)
                        }
                        .flex_1()
                        .text_size(u(14.)),
                    )
                    .child(self.extras)
                    .child(icon_as("chevron-down", 16., l.muted, 1., arrow)),
            )
            .when(shown > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .top(u(56.))
                        .left_0()
                        .right_0()
                        .h(u((high - 56. - 12. - foot - 16.).max(0.)))
                        .opacity(shown)
                        .child(scroller(
                            "card-scroll",
                            &self.roll,
                            l.under(back),
                            div().px(u(16.)).child(rows),
                            window,
                        )),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(u(16.))
                        .left(u(16.))
                        .right(u(16.))
                        .opacity(shown)
                        .child(ends),
                )
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(u(l.round(22.)))
                    .border(px(if self.lit { 1.5 } else { 1. }))
                    .border_color(edge),
            )
    }
}
