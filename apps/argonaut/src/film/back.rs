//! Back to a moment: first one sees what becomes of each file, then it is done. That is a step as well, so the way
//! forward again is the same one.
use argonaut_client::protocol::{Returns, WentBack};
use argonaut_ui::{
    motion::{Ease, key},
    sets::empty,
    *,
};
use gpui::{prelude::*, *};

use super::{Film, k, parted};
use crate::repo::sums;

const WIDE: f32 = 430.;
const HIGH: f32 = 44.;

/// What becomes of a file, and whether it stays as it is.
fn says(how: &str) -> (&'static str, bool) {
    match how {
        "goes" => ("is not there yet then, so it goes", false),
        "joined" => ("as it was, and what was written there since stays", false),
        "over" => ("as it was, what was written there since goes too", false),
        "conflict" => ("somebody has changed it since, so it stays", true),
        "outside" => ("is not in the project, so it stays", true),
        "lost" => ("there is no copy of it any more, so it stays", true),
        _ => ("as it was", false),
    }
}

impl Film {
    /// What would be, or nothing more of it.
    pub(super) fn asks_back(&mut self, done: usize, cx: &mut Context<Self>) {
        (self.plays, self.goes) = (false, None);
        if self.back.take().is_none() {
            self.back = Some(done);
            self.returns.to_top();
            self.host
                .update(cx, |h, cx| h.with_desk(cx, |d| d.film_back(done, true)))
        }
        cx.notify()
    }
    /// What would be is known, and something would.
    fn told(&self) -> Option<&WentBack> {
        let b = self.reel.back.as_deref()?;
        (b.preview || b.done || !b.problem.is_empty()).then_some(b)
    }
    fn may(&self, cx: &App) -> bool {
        let some = |b: &WentBack| b.files.iter().any(|f| !says(&f.how).1);
        let goes = self
            .told()
            .is_some_and(|b| b.problem.is_empty() && !b.done && some(b));
        goes && self.back.is_some() && !self.busy(cx)
    }
    pub(super) fn goes_back(&mut self, cx: &mut Context<Self>) {
        if let Some(done) = self.back.filter(|_| self.may(cx)) {
            self.host
                .update(cx, |h, cx| h.with_desk(cx, |d| d.film_back(done, false)))
        }
    }
    pub(super) fn returns(
        &self,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let open = self.back.is_some();
        let shown = motion::rise(
            k("back", cx),
            open,
            (300., Ease::Back(1.1)),
            (150., Ease::In),
        );
        if shown <= 0. {
            return None;
        }
        let n = self.back.unwrap_or(0);
        let title = match n {
            _ if !open => String::new(),
            0 => "back to how it was at first".into(),
            n => format!("back to how it was after step {n}"),
        };
        let body = match self.told() {
            None => col()
                .w_full()
                .h(u(92.))
                .items_center()
                .justify_center()
                .child(mark("looks", marks::Kind::Run).size(22.)),
            Some(b) if !b.problem.is_empty() => {
                empty("alert-triangle", b.problem.to_string(), l).text_color(l.danger)
            }
            Some(b) if b.files.is_empty() => empty("check", "the files are like that already", l),
            Some(b) => {
                let rows = b.files.iter().enumerate().map(|(i, f)| file(i, f, l));
                let high = (b.files.len() as f32 * HIGH).min(HIGH * 6.5);
                let all = col().w_full().children(rows);
                let back = look::tint(l.bg.alpha(1.), l.float);
                div().w_full().h(u(high)).child(scroller(
                    "returns",
                    &self.returns,
                    back,
                    all,
                    window,
                ))
            }
        };
        let can = self.may(cx);
        let card = frost(l)
            .w(u(WIDE))
            .max_w_full()
            .rounded(u(l.round(20.)))
            .p(u(14.))
            .child(
                label(title)
                    .px(u(6.))
                    .mb(u(8.))
                    .text_size(u(15.))
                    .font_weight(FontWeight::BOLD),
            )
            .child(body)
            .child(
                row()
                    .w_full()
                    .pt(u(12.))
                    .gap(u(10.))
                    .child(
                        quiet("this is a step too: after it you can go forward again", l)
                            .px(u(6.))
                            .flex_1(),
                    )
                    .child(
                        btn("goes-back")
                            .high(40.)
                            .icon("arrow-back-up", 16.)
                            .text("put it back")
                            .selected(can)
                            .enabled(can)
                            .on_click(cx.listener(|f, _, _, cx| f.goes_back(cx))),
                    ),
            );
        Some(
            div()
                .absolute()
                .right_0()
                .bottom(relative(1.))
                .mb(u(10. - 14. * (1. - shown)))
                .max_w_full()
                .opacity(shown.clamp(0., 1.))
                .child(card),
        )
    }
}
fn file(i: usize, f: &Returns, l: &Look) -> impl IntoElement + use<> {
    let (folder, name) = parted(&f.path);
    let (text, stays) = says(&f.how);
    let (sign, ink) = match &*f.how {
        _ if stays => ("lock", l.muted),
        "goes" => ("trash", l.danger),
        "joined" | "over" => ("arrow-back-up", l.amber),
        _ => ("arrow-back-up", l.accent),
    };
    let come = motion::go_from(key(("returns", i, &f.path)), 0., 1., 260., Ease::Out);
    row()
        .w_full()
        .h(u(HIGH))
        .flex_none()
        .px(u(6.))
        .gap(u(11.))
        .opacity(come)
        .child(icon(sign, 16., ink))
        .child(
            col()
                .flex_1()
                .min_w_0()
                .child(
                    row()
                        .w_full()
                        .gap(u(7.))
                        .child(said(name.to_owned()).flex_none().max_w(relative(0.75)))
                        .child(
                            said(folder.to_owned())
                                .min_w_0()
                                .text_size(u(11.))
                                .text_color(l.muted),
                        ),
                )
                .child(
                    label(text)
                        .text_size(u(11.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                ),
        )
        .child(sums(f.added, f.removed, l))
}
