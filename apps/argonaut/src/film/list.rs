//! The files on the left: which of them are there at this moment, and what has come to them until now.
use argonaut_client::film::Stands;
use argonaut_ui::{motion::key, sets::empty, *};
use gpui::{prelude::*, *};

use super::{Film, parted};
use crate::repo::sums;

const HIGH: f32 = 40.;

impl Film {
    pub(super) fn list(
        &mut self,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let all = self.reel.files(self.t);
        let now = all.iter().position(|f| f.now);
        if let Some(f) = now.map(|i| &all[i])
            && f.path != self.shown
        {
            self.shown = f.path.clone();
            self.reveal(now.unwrap_or(0), window)
        }
        let n = all.iter().filter(|f| f.touched).count();
        let sum = |f: fn(&Stands) -> u64| all.iter().map(f).sum::<u64>();
        let (added, removed) = (sum(|f| f.added), sum(|f| f.removed));
        let rows: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, f)| self.entry(i, f, l, window, cx))
            .collect();
        col()
            .size_full()
            .rounded(u(l.round(20.)))
            .bg(l.card)
            .border_1()
            .border_color(l.line)
            .overflow_hidden()
            .child(
                row()
                    .w_full()
                    .h(u(50.))
                    .flex_none()
                    .pl(u(18.))
                    .pr(u(16.))
                    .child(
                        label(format!("{n} of {} files", all.len()))
                            .flex_1()
                            .text_color(l.muted),
                    )
                    .child(sums(added, removed, l)),
            )
            .child(
                div().flex_1().min_h_0().child(match all.is_empty() {
                    true if self.reel.came => {
                        empty("file", "no file was changed here", l).into_any_element()
                    }
                    true => div().into_any_element(),
                    false => scroller(
                        "files",
                        &self.files,
                        look::tint(l.panel, l.card),
                        col().w_full().px(u(6.)).pb(u(8.)).children(rows),
                        window,
                    )
                    .into_any_element(),
                }),
            )
    }
    fn reveal(&self, i: usize, window: &Window) {
        let one = f32::from(at(1., window));
        let seen = f32::from(self.files.handle.bounds().size.height);
        let (y, now) = (
            i as f32 * HIGH * one,
            -f32::from(self.files.handle.offset().y),
        );
        if y < now {
            self.files.to(y - 10. * one)
        } else if y + HIGH * one > now + seen {
            self.files.to(y + (HIGH + 10.) * one - seen)
        }
    }
    fn entry(
        &self,
        i: usize,
        f: &Stands,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = ElementId::from(SharedString::from(format!("file-{}", f.path)));
        let k = own(&id, window);
        let back = match () {
            _ if f.now => l.accent.alpha(0.17),
            _ if motion::is_hot(k) => l.accent.alpha(0.08),
            _ => l.accent.alpha(0.),
        };
        let (folder, name) = parted(&f.path);
        let there = motion::go(
            key((k, "there")),
            if f.there { 1. } else { 0.38 },
            240.,
            motion::Ease::Out,
        );
        let (sign, ink) = match () {
            _ if f.now => ("pencil", l.accent),
            _ if f.touched && !f.there => ("trash", l.danger),
            _ if f.touched => ("file-code", l.accent),
            _ => ("file-code", l.muted),
        };
        let path = f.path.clone();
        let row_ = lively(div().id(id), k)
            .role(Role::Button)
            .aria_label(f.path.to_string())
            .w_full()
            .h(u(HIGH))
            .flex_none()
            .px(u(12.))
            .flex()
            .items_center()
            .gap(u(10.))
            .rounded(u(l.round(13.)))
            .bg(motion::dye(key((k, "back")), back, 180.))
            .cursor_pointer()
            .child(icon(sign, 15., motion::dye(key((k, "ink")), ink, 180.)))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(u(7.))
                    .opacity(there)
                    .child(
                        said(name.to_owned())
                            .flex_none()
                            .max_w(relative(0.75))
                            .when(f.touched && !f.there, |d| d.line_through()),
                    )
                    .child(
                        said(folder.to_owned())
                            .flex_1()
                            .min_w_0()
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    ),
            )
            .child(sums(f.added, f.removed, l))
            .on_click(cx.listener(move |t, _, window, cx| {
                window.focus(&t.focus.clone(), cx);
                let now = t.goes.map_or(t.t, |g| g.2);
                if let Some(to) = t.reel.next_of(&path, now) {
                    t.to(to, cx)
                }
            }));
        arrive(self.came)
            .index(i + 2)
            .step(22.)
            .from(10.)
            .wrap(row_)
    }
}
