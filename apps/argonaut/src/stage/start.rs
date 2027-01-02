//! Nothing is open yet, or one more is wanted: what can be opened on this computer, the project itself first. What is
//! missing says why, and how it comes here.
use argonaut_client::protocol::{Can, Phone, SceneOpen, Text};
use argonaut_ui::{area::field, motion::Ease, motion::key, sets::entry, *};
use gpui::{prelude::*, *};

use super::{
    Stage,
    gets::{self, Part},
};

fn shape(p: &Phone) -> &'static str {
    match (&*p.kind, &*p.shape) {
        ("android", _) => "brand-android",
        (_, "tablet") => "device-tablet",
        _ => "device-mobile",
    }
}
/// Those that run come first, then phones before tablets, and watches not at all: one sees nothing of use there.
fn order(all: &[Phone]) -> Vec<&Phone> {
    let mut out: Vec<_> = all
        .iter()
        .filter(|p| !matches!(&*p.shape, "watch" | "tv"))
        .collect();
    out.sort_by_key(|p| (!p.on, !p.real, &*p.shape == "tablet"));
    out
}
impl Stage {
    fn open(&mut self, what: SceneOpen, window: &mut Window, cx: &mut Context<Self>) {
        self.show(what, cx);
        window.focus(&self.glass, cx)
    }
    /// Asked once, since it takes long.
    fn looks_for_phones(&mut self, can: &Can, cx: &mut Context<Self>) {
        let some = can.xcode || can.x86sim || can.adb;
        let desk = &self.host.read(cx).desk.stage;
        if some && desk.phones.is_none() && !desk.seeks {
            let host = self.host.clone();
            cx.defer(move |cx| {
                host.update(cx, |h, cx| h.with_desk(cx, |d| d.seek_phones()));
            })
        }
    }
    fn get(&self, name: &'static str, cx: &mut Context<Self>) {
        self.host.update(cx, |h, cx| {
            let front = h.desk.front;
            h.with_talk(front, cx, |t, d, _| {
                d.screens_with(t, None, Some(name.into()))
            });
        })
    }
    pub(super) fn start(
        &mut self,
        room: (f32, f32),
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let desk = &self.host.read(cx).desk.stage;
        let (can, phones, seeks) = (
            desk.can.clone().unwrap_or_default(),
            desk.phones.clone(),
            desk.seeks,
        );
        let (note, opens) = (desk.note.clone(), desk.opens);
        let gets = desk.gets.clone();
        let some = desk.of(&desk.whose).next().is_some();
        self.looks_for_phones(&can, cx);
        let none = can.browsers.is_empty();
        let born = self.born;
        let mut i = 0;
        let mut come = |it: AnyElement| {
            i += 1;
            arrive(born).index(i).from(14.).step(40.).wrap(it)
        };
        let mut out: Vec<AnyElement> = vec![];

        out.push(come(
            col()
                .w_full()
                .items_center()
                .gap(u(6.))
                .pt(u(8.))
                .child(badge("devices", 52., l.accent, l.card))
                .child(
                    label("what do you want to see?")
                        .text_size(u(20.))
                        .font_weight(FontWeight::BOLD),
                )
                .child(
                    quiet("the agent sees the same and can use it, and you can too", l)
                        .text_center(),
                )
                .into_any_element(),
        ));
        if opens {
            out.push(come(
                row()
                    .justify_center()
                    .gap(u(10.))
                    .child(mark("opens", Kind::Run).size(18.))
                    .child(label("it opens").text_color(l.muted))
                    .into_any_element(),
            ))
        }
        if let Some(n) = note.filter(|n| !n.good) {
            out.push(come(
                row()
                    .w_full()
                    .items_start()
                    .gap(u(11.))
                    .p(u(14.))
                    .rounded(u(l.round(16.)))
                    .bg(l.danger.alpha(0.12))
                    .child(icon("alert-triangle", 17., l.danger).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(u(13.))
                            .line_height(u(19.))
                            .child(n.text.to_string()),
                    )
                    .into_any_element(),
            ))
        }

        // the project itself
        let mut own = sets::set("this project");
        let ways = can.ways.iter().take(4).cloned();
        for (i, w) in ways.enumerate() {
            let files = w.command.is_empty();
            let command = w.command.clone();
            let go = btn(("way", i))
                .high(36.)
                .icon("player-play", 15.)
                .text("open")
                .selected(i == 0)
                .enabled(!none)
                .on_click(cx.listener(move |s, _, w, cx| {
                    let command = (!command.is_empty()).then(|| command.clone());
                    s.open(
                        SceneOpen {
                            serve: true,
                            command,
                            ..Default::default()
                        },
                        w,
                        cx,
                    )
                }));
            own = own.row(
                entry(w.name.to_string())
                    .id(("way-row", i))
                    .icon(if files { "file-code" } else { "player-play" })
                    .detail(match files {
                        true => "its files as they are".to_owned(),
                        false => w.command.to_string(),
                    })
                    .detail_verbatim()
                    .end(go),
            )
        }
        let writes = div()
            .w_full()
            .p(u(8.))
            .child(field(&self.address, "world", window, cx));
        out.push(come(own.row(writes).into_any_element()));
        if let Some(p) = gets::obscura(&can, "a browser for it").filter(|_| none) {
            out.push(come(self.part(p, &gets, cx)))
        }

        // phones
        let all = phones.as_ref().map(|p| order(&p.rows)).unwrap_or_default();
        let knows = can.xcode || can.x86sim || can.adb;
        let mut set = sets::set("phones and tablets");
        for (i, p) in all.iter().take(14).enumerate() {
            let id = p.id.clone();
            let mut about = vec![p.os.to_string()];
            if p.real {
                about.push("on the cable".into())
            }
            if p.on {
                about.push("it runs".into())
            }
            set = set.row(
                entry(p.name.to_string())
                    .id(("phone", i))
                    .icon(shape(p))
                    .verbatim()
                    .detail(about.join(" · "))
                    .end(
                        btn(("phone-open", i))
                            .high(34.)
                            .text("open")
                            .base(if p.on {
                                l.accent.alpha(0.16)
                            } else {
                                l.control
                            })
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let device = Some(id.clone());
                                s.open(
                                    SceneOpen {
                                        device,
                                        ..Default::default()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                    ),
            )
        }
        if seeks {
            set = set.row(
                entry("looks for them")
                    .icon("search")
                    .end(mark("seeks", Kind::Run).size(18.)),
            )
        } else if knows {
            let text = match all.is_empty() {
                true => "none is here",
                false => "another one is here now?",
            };
            set = set.row(
                entry(text).icon("refresh").end(
                    btn("phones-again")
                        .high(34.)
                        .text("look again")
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.host
                                .update(cx, |h, cx| h.with_desk(cx, |d| d.seek_phones()))
                        })),
                ),
            )
        }
        let lacks = gets::lacks(&can);
        if knows {
            out.push(come(set.into_any_element()))
        }
        if let Some(p) = lacks {
            out.push(come(self.part(p, &gets, cx)))
        }
        if !knows && can.mac {
            out.push(come(
                sets::set("phones and tablets")
                    .row(
                        entry("simulators need Xcode").icon("device-mobile").detail(
                            "it is free in the App Store, and is found as soon as it is here",
                        ),
                    )
                    .into_any_element(),
            ))
        }

        // programs with windows of their own
        let why = can.desktop.clone().filter(|t| !t.is_empty());
        if !can.mac {
            let set = sets::set("a program of the desktop");
            let set = match why {
                Some(why) => set.row(
                    entry("no hidden screen for them")
                        .icon("app-window")
                        .below(gets::whole(why.to_string(), false, l)),
                ),
                None => set.row(div().w_full().p(u(8.)).child(field(
                    &self.program,
                    "app-window",
                    window,
                    cx,
                ))),
            };
            out.push(come(set.into_any_element()))
        }
        out.push(come(
            row()
                .w_full()
                .justify_center()
                .gap(u(6.))
                .when(some, |d| {
                    d.child(
                        btn("seek-back")
                            .high(36.)
                            .bare()
                            .icon("arrow-left", 15.)
                            .text("back to what is open")
                            .on_click(cx.listener(|s, _, w, cx| s.back(w, cx))),
                    )
                })
                .child(
                    btn("seek-more")
                        .high(36.)
                        .bare()
                        .icon("settings", 15.)
                        .text("which browser, and more")
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.with_page(w, cx, |p, w, cx| p.settings("screens", w, cx))
                        })),
                )
                .into_any_element(),
        ));
        let part = motion::turn(key((k, "start")), true, 200., Ease::Out);
        let wide = (room.0 - 8.).min(620.);
        let body = col()
            .w_full()
            .items_center()
            .pb(u(20.))
            .child(col().w(u(wide)).gap(u(18.)).children(out));
        div().size_full().opacity(part).child(scroller(
            "start-roll",
            &self.roll,
            l.panel,
            body,
            window,
        ))
    }
    /// It can be loaded, and how far that is.
    fn part(
        &self,
        p: Part,
        gets: &std::collections::HashMap<Text, argonaut_client::protocol::SceneGet>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = p.name;
        let get = cx.listener(move |s, _, _, cx| s.get(name, cx));
        sets::set("")
            .row(gets::part(p, gets, get, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    fn phone(name: &str, shape: &str, on: bool) -> Phone {
        Phone {
            name: name.into(),
            shape: shape.into(),
            on,
            ..Default::default()
        }
    }
    #[test]
    fn the_one_that_runs_is_first_and_a_watch_is_not_there() {
        let all = [
            phone("pad", "tablet", false),
            phone("w", "watch", true),
            phone("a", "phone", false),
            phone("b", "phone", true),
        ];
        let names: Vec<_> = order(&all).iter().map(|p| p.name.to_string()).collect();
        assert_eq!(names, ["b", "a", "pad"]);
    }
}
