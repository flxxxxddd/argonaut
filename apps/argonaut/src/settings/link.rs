//! The same chats on the other computers. They are sealed here: the server in between keeps them and cannot read them.
use std::{sync::Arc, time::Duration};

use argonaut_client::{
    protocol::{Command, LinkAct, LinkNow, Linking, Text},
    words::{bytes, one_line},
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::{Entry, entry, set, shown},
    *,
};
use gpui::{prelude::*, *};

use super::parts::{Sure, short};
use crate::{hands::Hands, time};

/// What is being filled in.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// this is the first computer
    Start,
    /// another one has given a code
    Join,
}
pub struct Link {
    to: Hands,
    way: Option<Way>,
    server: Entity<Area>,
    invite: Entity<Area>,
    code: Entity<Area>,
    name: Entity<Area>,
    was: bool,
    /// the last thing that went wrong, it is read while it goes
    trouble: Text,
    copied: Option<Task<()>>,
    sure: Sure,
    _subs: Vec<Subscription>,
}
impl Link {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        to.tell(Command::Link(LinkAct::Tell {}), cx);
        let mut area = |f: fn(Area) -> Area| cx.new(|cx| f(Area::new(window, cx).line()));
        let server = area(|a| a.hinted("sync.example.org"));
        let invite = area(|a| a.secret());
        let code = area(|a| a.secret().hinted("argonaut-link:…"));
        let name = area(|a| a.hinted("another name"));
        let mut subs = vec![cx.observe(&to.host, |l, _, cx| l.follow(cx))];
        type Then = fn(&mut Link, &mut Window, &mut Context<Link>);
        let hears: [(&Entity<Area>, Then); 4] = [
            (&server, |l, w, cx| w.focus(&l.invite.focus_handle(cx), cx)),
            (&invite, |l, _, cx| l.start(cx)),
            (&code, |l, _, cx| l.join(cx)),
            (&name, |l, w, cx| {
                let name = l.take(|l| &l.name, cx);
                w.blur(cx);
                if !name.is_empty() {
                    l.tell(LinkAct::Name { name }, cx)
                }
            }),
        ];
        for (a, then) in hears {
            subs.push(cx.subscribe_in(a, window, move |l, _, e, window, cx| {
                match e {
                    AreaEvent::Submit => then(l, window, cx),
                    AreaEvent::Escape => window.blur(cx),
                    AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                    AreaEvent::Turn(_) => window.focus_prev(cx),
                    _ => {}
                }
                cx.notify()
            }))
        }
        Self {
            to,
            way: None,
            server,
            invite,
            code,
            name,
            was: false,
            trouble: "".into(),
            copied: None,
            sure: Sure::default(),
            _subs: subs,
        }
    }
    fn tell(&self, act: LinkAct, cx: &mut App) {
        self.to.tell(Command::Link(act), cx)
    }
    /// What is written in it, and it is empty then.
    fn take(&self, of: fn(&Self) -> &Entity<Area>, cx: &mut Context<Self>) -> String {
        of(self).clone().update(cx, |a, cx| {
            let text = a.text().trim().to_owned();
            a.set("", cx);
            text
        })
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let desk = &self.to.host.read(cx).desk;
        let on = desk.link.as_ref().is_some_and(|l| l.on);
        let (code, error) = (desk.linking.code.to_string(), desk.linking.error.clone());
        if !error.is_empty() {
            self.trouble = error
        }
        if on != self.was {
            self.was = on;
            self.way = None;
            for a in [&self.code, &self.invite] {
                a.clone().update(cx, |a, cx| a.set("", cx))
            }
        }
        // the code opens all of the chats: it is asked for, copied, and not kept in here
        if !code.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(code));
            let to = self.to.clone();
            cx.defer(move |cx| forget(&to, cx));
            self.copied = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2600))
                    .await;
                this.update(cx, |l, cx| {
                    l.copied = None;
                    cx.notify()
                })
                .ok();
            }))
        }
    }
    fn start(&mut self, cx: &mut Context<Self>) {
        let server = self.server.read(cx).text().trim().to_owned();
        if !server.is_empty() {
            let invite = self.invite.read(cx).text().trim().to_owned();
            self.tell(LinkAct::Start { server, invite }, cx)
        }
    }
    fn join(&mut self, cx: &mut Context<Self>) {
        let code = self.code.read(cx).text().trim().to_owned();
        if !code.is_empty() {
            self.tell(LinkAct::Join { code }, cx)
        }
    }
    fn go(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        self.way = (self.way != Some(way)).then_some(way);
        forget(&self.to, cx);
        let first = match self.way {
            Some(Way::Start) => &self.server,
            Some(Way::Join) => &self.code,
            None => return cx.notify(),
        };
        window.focus(&first.focus_handle(cx), cx);
        cx.notify()
    }
    /// A button that turns while the engine is at it.
    fn yes(id: &'static str, about: &'static str, busy: bool, on: bool) -> Btn {
        let b = btn(id).square(36.).about(about).enabled(on && !busy);
        if busy {
            b.drawn(mark("busy", Kind::Run).size(15.))
        } else {
            b.icon("check", 15.)
        }
    }
    fn alone(&self, busy: bool, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let way = self.way;
        let head = entry("only here so far")
            .icon("link")
            .detail(if way.is_some() {
                "the server cannot read them"
            } else {
                "a chat from here goes on there, and back"
            })
            .end(
                btn("start")
                    .text("start")
                    .selected(way == Some(Way::Start))
                    .about("this is the first computer")
                    .on_click(cx.listener(|l, _, w, cx| l.go(Way::Start, w, cx))),
            )
            .end(
                btn("join")
                    .icon("key", 15.)
                    .text("i have a code")
                    .selected(way == Some(Way::Join))
                    .about("another computer has it already")
                    .on_click(cx.listener(|l, _, w, cx| l.go(Way::Join, w, cx))),
            );
        let some = |a: &Entity<Area>| !a.read(cx).text().trim().is_empty();
        let (at, code) = (some(&self.server), some(&self.code));
        let start = col()
            .w_full()
            .child(
                entry("server")
                    .detail("of the sync, it only keeps boxes")
                    .end(short(&self.server, 220., window, cx)),
            )
            .child(
                entry("invite")
                    .detail("if it wants one")
                    .end(short(&self.invite, 178., window, cx))
                    .end(
                        Self::yes("begin", "start", busy, at)
                            .on_click(cx.listener(|l, _, _, cx| l.start(cx))),
                    ),
            );
        let join = entry("the code")
            .detail("from the other one")
            .end(short(&self.code, 220., window, cx))
            .end(
                Self::yes("enter", "join", busy, code)
                    .on_click(cx.listener(|l, _, _, cx| l.join(cx))),
            );
        let mut all = vec![head.into_any_element()];
        let start = shown("starts", way == Some(Way::Start), start, window);
        all.extend(start.map(|s| s.into_any_element()));
        let join = shown("joins", way == Some(Way::Join), join, window);
        all.extend(join.map(|j| j.into_any_element()));
        all
    }
    fn together(
        &self,
        l: &Look,
        now: &LinkNow,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let works = &*now.state == "busy";
        let well = works || &*now.state == "ok";
        let chats = match now.chats {
            1 => "1 chat".into(),
            n => format!("{n} chats"),
        };
        let about = [Some(chats), now.bytes.map(bytes), now.at.map(time::ago)];
        let about: Vec<String> = about.into_iter().flatten().collect();
        let head = entry(match &*now.state {
            "busy" => "catching up",
            "ok" => "in step",
            "away" => "waits for the server",
            _ => "it stopped",
        })
        .id("state")
        .icon(if well { "cloud" } else { "alert-triangle" })
        .detail(if now.text.is_empty() {
            about.join(" · ")
        } else {
            now.text.to_string()
        })
        .danger(!well)
        .end(if works {
            div()
                .p(u(10.))
                .child(mark("works", Kind::Run).size(15.))
                .into_any_element()
        } else {
            btn("now")
                .icon("refresh", 15.)
                .turns(180.)
                .about("look now")
                .on_click(self.to.says(|_| Command::Link(LinkAct::Now)))
                .into_any_element()
        });
        let mut all = vec![head.into_any_element()];
        for (i, d) in now.devices.iter().enumerate() {
            let row: Entry = entry(d.name.to_string())
                .id(("device", i))
                .verbatim()
                .icon(if &*d.os == "macos" {
                    "device-laptop"
                } else {
                    "device-desktop"
                })
                .detail(if d.here {
                    "this one".into()
                } else {
                    format!("was there {}", time::ago(d.at))
                });
            let row = row.when(d.here, |r| r.end(short(&self.name, 150., window, cx)));
            all.push(row.into_any_element())
        }
        for left in &now.left {
            all.push(bad(&format!("stays here: {left}"), l).into_any_element())
        }
        let copied = self.copied.is_some();
        all.push(
            entry("one more computer")
                .icon("key")
                .detail(if copied {
                    "enter it there. who has it can read every chat"
                } else {
                    "its settings, chats, ask for a code"
                })
                .end(
                    btn("code")
                        .icon(if copied { "check" } else { "copy" }, 15.)
                        .text(if copied { "copied" } else { "copy the code" })
                        .on_click(self.to.says(|_| Command::Link(LinkAct::Code))),
                )
                .into_any_element(),
        );
        let (stop, erase) = (self.sure.is("stop"), self.sure.is("erase"));
        all.push(
            entry("go alone again")
                .detail(if erase {
                    "it stops on all of your computers"
                } else {
                    "the chats stay on this computer"
                })
                .end(
                    btn("stop")
                        .text(if stop { "yes, stop" } else { "stop here" })
                        .on_click(cx.listener(|l, _, _, cx| {
                            if l.sure.ask("stop", |l| &mut l.sure, cx) {
                                l.tell(LinkAct::Stop, cx)
                            }
                        })),
                )
                .end(
                    btn("erase")
                        .when(!erase, |b| b.icon("trash", 15.))
                        .text(if erase { "erase it there" } else { "" })
                        .about("erase everything at the server")
                        .on_click(cx.listener(|l, _, _, cx| {
                            if l.sure.ask("erase", |l| &mut l.sure, cx) {
                                l.tell(LinkAct::Erase, cx)
                            }
                        })),
                )
                .into_any_element(),
        );
        all
    }
}
fn forget(to: &Hands, cx: &mut App) {
    to.act(cx, |_, d, _| d.linking = Linking::default());
}
/// What went wrong, on a red ground.
fn bad(text: &str, l: &Look) -> Div {
    div().w_full().px(u(12.)).py(u(5.)).child(
        row()
            .w_full()
            .h(u(36.))
            .px(u(12.))
            .gap(u(10.))
            .rounded(u(l.round(12.)))
            .bg(l.danger.alpha(0.14))
            .child(icon("alert-triangle", 16., l.danger))
            .child(label(one_line(text)).text_size(u(12.))),
    )
}
impl Render for Link {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let desk = &self.to.host.read(cx).desk;
        let now: Arc<LinkNow> = desk.link.clone().unwrap_or_default();
        let (busy, wrong) = (desk.linking.busy, !desk.linking.error.is_empty());
        let rows = if now.on {
            self.together(&l, &now, window, cx)
        } else {
            self.alone(busy, window, cx)
        };
        // it comes in from above, and pushes the rows down
        let trouble = shown("trouble", wrong, bad(&self.trouble, &l), window);
        set("the same chats on my computers")
            .rows(trouble)
            .rows(rows)
    }
}
