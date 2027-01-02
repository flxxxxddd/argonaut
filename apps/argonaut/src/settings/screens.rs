//! What the agent looks at: whether it may, in which browser pages open, and which phones there are.
use argonaut_client::protocol::{Can, ScreensSet, Text};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::{entry, set, shown},
    *,
};
use gpui::{prelude::*, *};

use super::parts::{short, two};
use crate::{hands::Hands, stage::gets};

pub struct Screens {
    to: Hands,
    address: Entity<Area>,
    _subs: [Subscription; 2],
}
impl Screens {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let at = to.host.read(cx).desk.config.agent.screens.address.clone();
        let address = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("127.0.0.1:9222")
                .with(&at)
        });
        // what there is on this computer can have changed
        to.act(cx, |t, d, _| d.look_for_screens(t));
        Self {
            _subs: [
                cx.observe(&to.host, |_, _, cx| cx.notify()),
                cx.subscribe_in(&address, window, |s, _, e, window, cx| {
                    match e {
                        AreaEvent::Submit => s.keep(cx),
                        AreaEvent::Escape => window.blur(cx),
                        AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                        AreaEvent::Turn(_) => window.focus_prev(cx),
                        _ => {}
                    }
                    cx.notify()
                }),
            ],
            to,
            address,
        }
    }
    fn keep(&mut self, cx: &mut Context<Self>) {
        let address = Some(self.address.read(cx).text().trim().into());
        self.to.act(cx, |t, d, _| {
            d.screens_with(
                t,
                Some(ScreensSet {
                    address,
                    ..Default::default()
                }),
                None,
            )
        });
    }
    fn sets<T: 'static>(
        &self,
        f: impl Fn(T) -> ScreensSet + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let to = self.to.clone();
        move |v, _, cx| {
            let set = f(v);
            to.act(cx, |t, d, _| d.screens_with(t, Some(set), None));
        }
    }
    fn gets(&self, name: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        self.to
            .does(move |t, d, _| d.screens_with(t, None, Some(name.into())))
    }

    fn agent(&self, cx: &App) -> impl IntoElement + use<> {
        let s = self.to.host.read(cx).desk.config.agent.screens.clone();
        let on = s.on != Some(false);
        set("the agent")
            .row(
                entry("sees and uses screens")
                    .icon("devices")
                    .detail("pages, phones and programs, beside the chat")
                    .switch(
                        on,
                        self.sets(|on| ScreensSet {
                            on: Some(on),
                            ..Default::default()
                        }),
                    )
                    .below(
                        div().pl(u(60.)).pr(u(18.)).pb(u(14.)).mt(u(-4.)).child(
                            quiet(
                                "what runs on this computer it uses by itself. for a site of others it asks once in each chat, and for a real phone too",
                                &look(cx),
                            )
                            .text_size(u(11.)),
                        ),
                    ),
            )
            .row(
                entry("looks at its work")
                    .icon("eye-check")
                    .detail("after an edit, and puts right what it sees")
                    .enabled(on)
                    .switch(
                        on && s.look != Some(false),
                        self.sets(|on| ScreensSet {
                            look: Some(on),
                            ..Default::default()
                        }),
                    ),
            )
    }
    fn browser(
        &self,
        can: &Can,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = look(cx);
        let desk = &self.to.host.read(cx).desk;
        let s = desk.config.agent.screens.clone();
        let gets = desk.stage.gets.clone();
        let first = can.browsers.first().map(|b| b.name.to_string());
        let mut all: Vec<(Text, Text)> = vec![(
            "auto".into(),
            match &first {
                Some(name) => format!("the one that is here, {name}").into(),
                None => "the one that is here".into(),
            },
        )];
        all.extend(can.browsers.iter().map(|b| (b.id.clone(), b.name.clone())));
        all.push(("address".into(), "one that runs already".into()));
        let now = match &*s.browser {
            "" => "auto".into(),
            b => b.to_owned(),
        };
        let gone = !all.iter().any(|a| *a.0 == *now);
        let own = now == "address";
        let typed = !self.address.read(cx).text().trim().is_empty();
        let at = col().w_full().child(rule(&l)).child(
            entry("its address")
                .detail("of the port for debugging")
                .end(short(&self.address, 170., window, cx))
                .end(
                    btn("keep-address")
                        .icon("check", 15.)
                        .about("keep it")
                        .enabled(typed || !s.address.is_empty())
                        .on_click(cx.listener(|s, _, _, cx| s.keep(cx))),
                ),
        );
        let at = shown("address", own, at, window);
        let load = gets::obscura(can, "obscura")
            .map(|p| gets::part(p, &gets, self.gets("obscura"), cx).into_any_element());
        set("the browser")
            .index(1)
            .row(
                col()
                    .w_full()
                    .child(
                        entry("pages open in")
                            .icon("world")
                            .danger(gone)
                            .detail(match gone {
                                true => "this one is not here any more",
                                false => "hidden, with a clean profile of its own",
                            })
                            .choice(
                                all.into_iter().map(|(v, t)| (v.to_string(), t.to_string())),
                                now,
                                {
                                    let pick = self.sets(|v: String| ScreensSet {
                                        browser: Some(v.into()),
                                        ..Default::default()
                                    });
                                    move |v, w, cx| pick(v.into(), w, cx)
                                },
                            ),
                    )
                    .children(at),
            )
            .rows(load)
    }
    fn phones(&self, can: &Can, cx: &App) -> impl IntoElement + use<> {
        let gets = self.to.host.read(cx).desk.stage.gets.clone();
        let there = || icon("check", 16., look(cx).accent).mr(u(6.));
        let mut out = set("phones and tablets").index(2);
        if can.mac {
            let (about, here) = match can.xcode {
                true => ("iPhones and iPads through Xcode", true),
                false => ("they need Xcode, which is free in the App Store", false),
            };
            let it = entry("the simulators of Apple")
                .icon("device-mobile")
                .detail(about);
            out = out.row(if here { it.end(there()) } else { it })
        } else if can.x86sim {
            out = out.row(
                entry("iPhones and iPads")
                    .icon("device-mobile")
                    .detail("x86sim runs the simulator of Apple here")
                    .end(there()),
            )
        }
        if let Some(p) = gets::lacks(can) {
            let name = p.name;
            out = out.row(gets::part(p, &gets, self.gets(name), cx))
        }
        let it = entry("android")
            .icon("brand-android")
            .detail(match can.adb {
                true => "phones and emulators that adb knows",
                false => "it needs adb, from the platform tools of Android",
            });
        out.row(if can.adb { it.end(there()) } else { it })
    }
    fn programs(&self, can: &Can, cx: &App) -> Option<impl IntoElement + use<>> {
        if can.mac {
            return None;
        }
        let why = can.desktop.clone().filter(|t| !t.is_empty());
        let it = entry("a hidden screen for them")
            .icon("app-window")
            .detail_verbatim();
        Some(
            set("programs of the desktop").index(3).row(match why {
                Some(why) => it.below(gets::whole(why.to_string(), false, &look(cx))),
                None => it
                    .detail("the agent starts one there, and it is never in your way")
                    .end(icon("check", 16., look(cx).accent).mr(u(6.))),
            }),
        )
    }
}
impl Render for Screens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = &self.to.host.read(cx).desk;
        if !desk.screens {
            return sets::empty(
                "screens",
                "this engine is too old for it, start it anew",
                &look(cx),
            )
            .into_any_element();
        }
        let can = desk.stage.can.clone().unwrap_or_default();
        let first = col()
            .child(self.agent(cx))
            .child(self.browser(&can, window, cx));
        two(
            window,
            first,
            col()
                .child(self.phones(&can, cx))
                .children(self.programs(&can, cx)),
        )
        .into_any_element()
    }
}
