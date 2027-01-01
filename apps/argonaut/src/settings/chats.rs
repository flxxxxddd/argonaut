//! What is kept of the chats, and on which computers.
use argonaut_client::{protocol::Command, words::bytes};
use argonaut_ui::{
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::{
    link::Link,
    parts::{Sure, two},
};
use crate::hands::Hands;

const MB: u64 = 1 << 20;

pub struct Kept {
    to: Hands,
    link: Entity<Link>,
    sure: Sure,
    _sub: Subscription,
}
fn ask() -> Command {
    Command::Copies {
        days: None,
        limit_bytes: None,
    }
}
impl Kept {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        to.tell(ask(), cx);
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            link: cx.new(|cx| Link::new(to.clone(), window, cx)),
            to,
            sure: Sure::default(),
        }
    }
}
impl Render for Kept {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = &self.to.host.read(cx).desk;
        let linked = desk.link.as_ref().is_some_and(|l| l.on);
        let (typed, brings) = (desk.typed, desk.brings);
        let count = match desk.chats.len() {
            1 => "1 chat".into(),
            n => format!("{n} chats"),
        };
        let some = !desk.chats.is_empty();
        let copies = desk
            .talk(self.to.id)
            .and_then(|t| t.known.copies.clone())
            .unwrap_or_default();
        let all = self.sure.is("chats");
        let history = entry("history")
            .icon("message")
            .detail(if linked {
                format!("{count}, also on your other computers")
            } else {
                format!("{count}, only on this computer")
            })
            .end(btn("open").text("open").on_click(
                cx.listener(|k, _, w, cx| k.to.later(w, cx, |p, w, cx| p.shut_settings(w, cx))),
            ))
            .end(
                btn("wipe")
                    .enabled(some)
                    .when(!all, |b| b.icon("trash", 15.))
                    .text(match (all, linked) {
                        (false, _) => "",
                        (_, true) => "delete them everywhere",
                        _ => "delete all of them",
                    })
                    .about("delete all chats")
                    .on_click(cx.listener(|k, _, _, cx| {
                        if k.sure.ask("chats", |k| &mut k.sure, cx) {
                            k.to.host.update(cx, |h, cx| {
                                h.with_desk(cx, |d| {
                                    d.fresh();
                                    d.tell(Command::Wipe)
                                })
                            })
                        }
                    })),
            );
        let others = entry("chats of other agents")
            .icon("download")
            .detail("from Claude Code and Codex, to go on with them here")
            .end(
                btn("others")
                    .text("look")
                    .on_click(cx.listener(|k, _, w, cx| {
                        k.to.later(w, cx, |p, w, cx| p.command("import", "", w, cx))
                    })),
            );
        let old = self.sure.is("copies");
        let undo = entry("copies for undo")
            .icon("arrow-back-up")
            .detail(match copies.count {
                _ if !copies.error.is_empty() => copies.error.to_string(),
                0 => "none yet".into(),
                1 => format!("1 edit, {}", bytes(copies.bytes)),
                n => format!("{n} edits, {}", bytes(copies.bytes)),
            })
            .end(
                btn("drop")
                    .enabled(copies.count > 0)
                    .text(if old { "delete them" } else { "drop old ones" })
                    .about(
                        "delete copies older than 30 days, those edits cannot be taken back then",
                    )
                    .on_click(cx.listener(|k, _, _, cx| {
                        if k.sure.ask("copies", |k| &mut k.sure, cx) {
                            let c = Command::Copies {
                                days: Some(30),
                                limit_bytes: None,
                            };
                            k.to.tell(c, cx)
                        }
                    })),
            );
        let to = self.to.clone();
        let space = entry("space for them, MB")
            .detail("when it is full, edits wait")
            .count(
                copies.limit_bytes.map(|b| b.div_ceil(MB)),
                &[64, 128, 256, 512, 1024, 4096],
                move |v, _, cx| {
                    let c = Command::Copies {
                        days: None,
                        limit_bytes: Some(v.map(|n| n * MB)),
                    };
                    to.tell(c, cx)
                },
            );
        let left = set("what is kept")
            .row(history)
            .when(brings, |s| s.row(others))
            .when(typed, |s| s.row(undo).row(space));
        two(
            window,
            left,
            col().when(typed, |d| d.child(self.link.clone())),
        )
    }
}
