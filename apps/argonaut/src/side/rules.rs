//! How this chat works: what it may touch, who helps, where a run stops, and the ways to work kept under a name.
use argonaut_client::{
    protocol::{Command, Limits, WorkersSet},
    words::tilde,
};
use argonaut_ui::{
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::Profiles;
use crate::hands::Hands;

/// The steps of the numbers that a run stops at.
pub const STEPS: &[u64] = &[20, 40, 100, 200, 500, 1000];
pub const MINUTES: &[u64] = &[5, 10, 20, 30, 60, 120, 240];
pub const TOKENS: &[u64] = &[50_000, 100_000, 200_000, 500_000, 1_000_000, 2_000_000];

pub struct Rules {
    to: Hands,
    profiles: Entity<Profiles>,
    _sub: Subscription,
}
impl Rules {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        to.say(cx, |chat| Command::Limits {
            chat: Some(chat),
            steps: None,
            minutes: None,
            tokens: None,
            reset: false,
        });
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            profiles: cx.new(|cx| Profiles::new(to.clone(), cx)),
            to,
        }
    }
    /// One of the numbers a run stops at.
    fn stops(
        &self,
        what: &'static str,
        value: Option<u64>,
        ladder: &'static [u64],
    ) -> impl IntoElement {
        let to = self.to.clone();
        entry(what).count(value, ladder, move |v, _, cx| {
            to.say(cx, |chat| {
                let only = |name| (what == name).then_some(v);
                Command::Limits {
                    chat: Some(chat),
                    steps: only("steps"),
                    minutes: only("minutes"),
                    tokens: only("tokens"),
                    reset: false,
                }
            })
        })
    }
}
impl Render for Rules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = &self.to.host.read(cx).desk;
        let Some(t) = desk.talk(self.to.id) else {
            return div().into_any_element();
        };
        let to = &self.to;
        let has = !t.current.is_empty();
        let helped = desk.config.agent.workers.on != Some(false);
        let project = t.project.to_string();
        let now = t.limits.as_ref().map(|l| l.now.clone()).unwrap_or_default();
        let own = t
            .limits
            .as_ref()
            .and_then(|l| l.own.clone())
            .is_some_and(|l| l != Limits::default());
        let folder = if project.is_empty() {
            entry("no project").detail(if has {
                "file tools see only this folder"
            } else {
                "after the first message"
            })
        } else {
            entry(project.rsplit('/').next().unwrap_or_default().to_owned())
                .verbatim()
                .detail(tilde(&project))
                .detail_verbatim()
                .end(
                    btn("none")
                        .wide(32.)
                        .bare()
                        .icon("x", 15.)
                        .about("no project")
                        .on_click(to.says(|chat| Command::Project {
                            chat,
                            path: String::new(),
                        })),
                )
        };
        let choose = {
            let to = to.clone();
            btn("project")
                .text(if project.is_empty() {
                    "choose"
                } else {
                    "change"
                })
                .enabled(has)
                .on_click(move |_, _, cx| to.choose_project(cx))
        };
        let trust = {
            let to = to.clone();
            entry("trust it")
                .icon("shield-check")
                .detail(if t.trusted {
                    "until you log out. root always asks"
                } else {
                    "commands and edits would not ask"
                })
                .enabled(has)
                .switch(t.trusted, move |on, _, cx| {
                    to.act(cx, |t, d, _| t.trust(on, d));
                })
        };
        let helpers = {
            let to = to.clone();
            entry("helpers")
                .icon("stack-2")
                .detail("look into parts side by side")
                .enabled(has && !t.busy(desk) && helped)
                .choice(
                    [
                        ("default", "as in settings"),
                        ("auto", "by itself"),
                        ("ask", "asks first"),
                        ("off", "none"),
                    ],
                    if t.workers.is_empty() {
                        "default".into()
                    } else {
                        t.workers.to_string()
                    },
                    move |mode, _, cx| {
                        let set = WorkersSet {
                            mode: Some(mode.into()),
                            ..Default::default()
                        };
                        to.say(cx, |chat| Command::Workers {
                            chat: Some(chat),
                            set,
                        })
                    },
                )
        };
        let bell = {
            let to = to.clone();
            entry("say when it is ready")
                .icon("bell")
                .detail("while you look elsewhere")
                .enabled(has)
                .switch(!t.muted, move |on, _, cx| {
                    to.say(cx, |chat| Command::Mute { chat, on: !on })
                })
        };
        let go = |title, about, sign, kind: &'static str| {
            let to = to.clone();
            entry(title).icon(sign).detail(about).end(
                btn("look")
                    .text("look")
                    .on_click(move |_, w, cx| to.later(w, cx, move |p, w, cx| p.show(kind, w, cx))),
            )
        };
        col()
            .w_full()
            .child(
                set("this chat")
                    .row(folder.icon("folder").end(choose))
                    .row(trust)
                    .row(helpers)
                    .row(bell),
            )
            .child(
                set("a run stops at")
                    .index(1)
                    .enabled(has)
                    .row(self.stops("steps", now.steps, STEPS))
                    .row(self.stops("minutes", now.minutes, MINUTES))
                    .row(self.stops("tokens", now.tokens, TOKENS))
                    .rows(own.then(|| {
                        entry("only for this chat")
                            .detail("the others go by settings")
                            .end(
                                btn("reset")
                                    .text("as in settings")
                                    .on_click(to.says(|chat| Command::Limits {
                                        chat: Some(chat),
                                        steps: None,
                                        minutes: None,
                                        tokens: None,
                                        reset: true,
                                    })),
                            )
                    })),
            )
            .child(self.profiles.clone())
            .when(has, |d| {
                d.child(
                    set("take it further")
                        .index(3)
                        .row(go(
                            "a new chat from this one",
                            "with a summary you can change",
                            "route",
                            "handoff",
                        ))
                        .row(go(
                            "save as a file",
                            "markdown, shown before it is saved",
                            "download",
                            "export",
                        ))
                        .row(go(
                            "is all of it well?",
                            "servers, tools and files",
                            "heartbeat",
                            "doctor",
                        )),
                )
            })
            .into_any_element()
    }
}
