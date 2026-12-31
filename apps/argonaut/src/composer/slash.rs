//! The menu of commands. It opens upwards from the composer while a slash is typed.
use argonaut_client::slash::{Slash, rows, typing};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands};

const LINE: f32 = 46.;

impl Column {
    /// What is offered right now.
    fn offers(&self, window: &Window, cx: &App) -> Vec<&'static Slash> {
        let area = self.foot.area.read(cx);
        if self.foot.dismissed || !area.focused(window) || typing(area.text()).is_none() {
            return vec![];
        }
        rows(area.text())
    }
    /// True when the menu has taken the key.
    pub fn slash_key(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all = self.offers(window, cx);
        if all.is_empty() {
            return false;
        }
        let (at, n) = (self.foot.at.min(all.len() - 1), all.len());
        match k {
            "up" => self.foot.at = (at + n - 1) % n,
            "down" => self.foot.at = (at + 1) % n,
            "escape" => self.foot.dismissed = true,
            "tab" => {
                let c = all[at];
                let text = format!("/{}{}", c.name, if c.args.is_empty() { "" } else { " " });
                self.act(cx, |t, _, now| t.write(text, now));
                self.follow_draft(cx)
            }
            "enter" => self.run_slash(all[at].name, "", window, cx),
            _ => return false,
        }
        true
    }
    fn run_slash(&mut self, name: &str, rest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (name, rest) = (name.to_owned(), rest.to_owned());
        self.page(window, cx, move |p, w, cx| {
            if p.off(&name, cx).is_empty() {
                p.command(&name, &rest, w, cx)
            }
        })
    }
    pub fn slash_menu(
        &mut self,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let l = look(cx);
        let all = self.offers(window, cx);
        let shown = !all.is_empty();
        if shown {
            // what was in it stays until it is closed
            self.offered = all
        }
        let k = own(&"slash".into(), window);
        let rise = motion::rise(
            key((k, "rise")),
            shown,
            (320., Ease::Back(1.)),
            (150., Ease::In),
        );
        if rise <= 0. {
            return None;
        }
        let all = self.offered.clone();
        let n = all.len();
        let at = self.foot.at.min(n - 1);
        let high = motion::go(
            key((k, "high")),
            (n as f32 * LINE + 14.).min(330.),
            220.,
            Ease::Out,
        );
        let glide = motion::go(key((k, "glide")), at as f32 * LINE, 170., Ease::Out);
        let scroll = window
            .use_keyed_state("slash-scroll", cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        // the line that is picked stays in sight
        if motion::since(key((k, "at")), at) == Some(0.) {
            let one = at_(1., window);
            let (top, room) = (at as f32 * LINE, high - 14.);
            let now = -f32::from(scroll.offset().y) / one;
            let to = now.min(top).max(top + LINE - room);
            scroll.set_offset(point(px(0.), px(-to * one)))
        }
        let why: Vec<String> = {
            let page = to.page.upgrade();
            all.iter()
                .map(|c| {
                    page.as_ref()
                        .map_or(String::new(), |p| p.read(cx).off(c.name, cx).to_string())
                })
                .collect()
        };
        let lines = all.iter().zip(why).enumerate().map(|(i, (c, why))| {
            let now = i == at;
            let off = !why.is_empty();
            let about = if off {
                why
            } else if c.paid {
                format!("{} · asks the model", c.about)
            } else {
                c.about.into()
            };
            let name = c.name;
            row()
                .id(("slash", i))
                .h(u(LINE))
                .w_full()
                .px(u(14.))
                .gap(u(12.))
                .cursor_pointer()
                .opacity(if off { 0.45 } else { 1. })
                .child(icon(c.icon, 18., if now { l.accent } else { l.muted }))
                .child(
                    said(format!("/{}", c.name))
                        .flex_none()
                        .text_size(u(14.))
                        .text_color(if now { l.accent } else { l.fg }),
                )
                .when(!c.args.is_empty(), |d| {
                    d.child(
                        said(c.args)
                            .flex_none()
                            .text_size(u(12.))
                            .text_color(l.muted.alpha(0.7)),
                    )
                })
                .child(
                    label(about)
                        .flex_1()
                        .text_right()
                        .text_size(u(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                )
                .on_mouse_move(cx.listener(move |c, _, _, cx| {
                    if c.foot.at != i {
                        c.foot.at = i;
                        cx.notify()
                    }
                }))
                .on_click(cx.listener(move |c, _, w, cx| {
                    cx.stop_propagation();
                    c.run_slash(name, "", w, cx)
                }))
        });
        let card = frost(&l)
            .rounded(u(l.round(22.)))
            .w_full()
            .h(u(high))
            .p(u(7.))
            .child(
                div()
                    .id("slash-list")
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(u(glide))
                            .h(u(LINE))
                            .rounded(u(l.round(15.)))
                            .bg(l.accent.alpha(0.16)),
                    )
                    .child(col().w_full().children(lines)),
            );
        let small = 0.94 + 0.06 * rise;
        Some(
            div()
                .absolute()
                .left_0()
                .bottom(relative(1.))
                .w(relative(small))
                .pb(u(8.))
                .opacity((rise * 1.6).clamp(0., 1.))
                .child(
                    div()
                        .relative()
                        .top(u(14. * (1. - rise)))
                        .child(scaled(small, card)),
                )
                .into_any_element(),
        )
    }
}
fn at_(n: f32, window: &Window) -> f32 {
    f32::from(argonaut_ui::at(n, window))
}
