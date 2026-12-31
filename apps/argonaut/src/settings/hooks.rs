//! Own commands around the work of the agent. They can stop a step, never allow one.
use argonaut_client::{
    protocol::{Command, Hook, HookAct, Text},
    words::split,
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use super::parts::line;
use crate::hands::Hands;

const EVENTS: [(&str, &str); 6] = [
    ("before_tool", "before a tool"),
    ("after_tool", "after a tool"),
    ("run_completed", "at the end"),
    ("run_failed", "at a failure"),
    ("before_compact", "before shortening"),
    ("after_compact", "after shortening"),
];
fn says(event: &str) -> &str {
    EVENTS.iter().find(|e| e.0 == event).map_or(event, |e| e.1)
}

pub struct Hooks {
    to: Hands,
    opened: Option<Text>,
    adds: bool,
    event: Text,
    command: Entity<Area>,
    _subs: [Subscription; 2],
}
/// The same one, but it may stop a step, or not any more.
fn turned(h: &Hook) -> Value {
    let mut v = json!({"id": h.id, "event": h.event, "argv": h.argv, "timeout": h.timeout, "blocking": !h.blocking});
    if !h.tools.is_empty() {
        v["tools"] = json!(h.tools)
    }
    v
}
/// The command as one would type it.
fn shown(argv: &[Text]) -> String {
    let word = |a: &Text| {
        if a.contains(char::is_whitespace) {
            format!("'{a}'")
        } else {
            a.to_string()
        }
    };
    argv.iter().map(word).collect::<Vec<_>>().join(" ")
}
impl Hooks {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let command = cx.new(|cx| Area::new(window, cx).line().hinted("a command to run then"));
        let h = Self {
            _subs: [
                cx.observe(&to.host, |_, _, cx| cx.notify()),
                cx.subscribe_in(&command, window, |h, _, e, window, cx| {
                    match e {
                        AreaEvent::Submit => h.save(cx),
                        AreaEvent::Escape => {
                            h.adds = false;
                            window.blur(cx)
                        }
                        AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                        AreaEvent::Turn(_) => window.focus_prev(cx),
                        _ => {}
                    }
                    cx.notify()
                }),
            ],
            to,
            opened: None,
            adds: false,
            event: "after_tool".into(),
            command,
        };
        h.tell(HookAct::Look {}, cx);
        h
    }
    fn tell(&self, act: HookAct, cx: &mut App) {
        self.to.say(cx, |chat| Command::Hooks { chat, act })
    }
    fn does(
        &self,
        act: impl Fn() -> HookAct + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        self.to
            .says(move |chat| Command::Hooks { chat, act: act() })
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let argv = split(self.command.read(cx).text());
        if argv.is_empty() {
            return;
        }
        let hook = json!({"event": self.event, "argv": argv});
        self.tell(HookAct::Save { hook }, cx);
        self.command.update(cx, |a, cx| a.set("", cx));
        self.adds = false;
        cx.notify()
    }
    fn flip(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.opened = (self.opened.as_ref() != Some(id)).then(|| id.clone());
        cx.notify()
    }
    fn one(&self, h: &Hook, last: Option<Option<i64>>, cx: &mut Context<Self>) -> Fold {
        let on = &*h.state == "on";
        let open = self.opened.as_ref() == Some(&h.id);
        let last = match last {
            None => String::new(),
            Some(Some(0)) => "last time fine".into(),
            Some(Some(n)) => format!("last time code {n}"),
            Some(None) => "last time it did not finish".into(),
        };
        let detail = [
            says(&h.event),
            if &*h.state == "review" {
                "look at it, then switch it on"
            } else {
                &h.state
            },
            if h.blocking { "can stop the step" } else { "" },
            &last,
        ];
        let detail: Vec<&str> = detail.into_iter().filter(|t| !t.is_empty()).collect();
        let mut words = format!("$ {}\nstops after {} s", shown(&h.argv), h.timeout);
        if !h.tools.is_empty() {
            words += &format!("\nonly for {}", h.tools.join(", "))
        }
        let act = |f: fn(Text, Text) -> HookAct| {
            let (id, seal) = (h.id.clone(), h.seal.clone());
            self.does(move || f(id.clone(), seal.clone()))
        };
        let turn = {
            let (id, seal) = (h.id.clone(), h.seal.clone());
            let me = cx.weak_entity();
            move |on: bool, _: &mut Window, cx: &mut App| {
                let (id, seal) = (id.clone(), seal.clone());
                me.update(cx, |h, cx| {
                    // what is switched on was looked at before
                    if on && !open {
                        h.flip(&id, cx)
                    } else if on {
                        h.tell(HookAct::On { id, seal }, cx)
                    } else {
                        h.tell(HookAct::Off { id, seal }, cx)
                    }
                })
                .ok();
            }
        };
        let mut acts = vec![];
        if !on {
            acts.push(
                btn("on")
                    .selected(true)
                    .text("switch it on")
                    .on_click(act(|id, seal| HookAct::On { id, seal })),
            )
        }
        acts.push(
            btn("try")
                .icon("player-play", 13.)
                .text("try it")
                .on_click(act(|id, seal| HookAct::Test { id, seal })),
        );
        if h.event.starts_with("before") {
            let hook = turned(h);
            acts.push(
                btn("stops")
                    .text(if h.blocking {
                        "only watch"
                    } else {
                        "let it stop a step"
                    })
                    .on_click(self.does(move || HookAct::Save { hook: hook.clone() })),
            )
        }
        acts.push(
            btn("drop")
                .icon("trash", 14.)
                .text("delete")
                .on_click(act(|id, seal| HookAct::Drop { id, seal })),
        );
        let id = h.id.clone();
        fold(
            SharedString::from(format!("hook-{id}")),
            shown(&h.argv),
            open,
        )
        .detail(detail.join(" · "))
        .words(words)
        .switch(on, turn)
        .acts(acts)
        .on_flip(cx.listener(move |h, _, _, cx| h.flip(&id, cx)))
    }
}
impl Render for Hooks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let got = self
            .to
            .talk(cx)
            .and_then(|t| t.known.hooks.clone())
            .unwrap_or_default();
        let rows: Vec<_> = got
            .rows
            .iter()
            .map(|h| {
                let mut log = got.log.iter().rev();
                let last = log.find(|l| l.id == h.id || l.hook == h.id);
                self.one(h, last.map(|l| l.code), cx)
            })
            .collect();
        let events: Vec<Text> = if got.events.is_empty() {
            EVENTS.iter().map(|e| e.0.into()).collect()
        } else {
            got.events.clone()
        };
        let events = events.into_iter().enumerate().map(|(i, e)| {
            btn(("event", i))
                .high(30.)
                .font(12.)
                .text(says(&e).to_owned())
                .selected(self.event == e)
                .on_click(cx.listener(move |h, _, _, cx| {
                    h.event = e.clone();
                    cx.notify()
                }))
        });
        let some = !self.command.read(cx).text().trim().is_empty();
        let form = col()
            .w_full()
            .gap(u(8.))
            .child(div().flex().flex_wrap().gap(u(6.)).children(events))
            .child(line(&self.command, "terminal-2", window, cx))
            .child(
                row().child(
                    btn("add-hook")
                        .selected(true)
                        .text("add it, still off")
                        .enabled(some)
                        .on_click(cx.listener(|h, _, _, cx| h.save(cx))),
                ),
            );
        let more = entry("add a command")
            .icon("plus")
            .detail("it gets the name and code of a step, no text and no keys")
            .opens(
                self.adds,
                cx.listener(|h, _, window, cx| {
                    h.adds = !h.adds;
                    if h.adds {
                        window.focus(&h.command.focus_handle(cx), cx)
                    }
                    cx.notify()
                }),
                form,
            );
        set("own commands around a step")
            .index(1)
            .rows(rows)
            .row(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_command_is_shown_as_it_is_typed() {
        assert_eq!(
            shown(&["say".into(), "it is done".into()]),
            "say 'it is done'"
        );
        assert_eq!(says("run_completed"), "at the end");
        assert_eq!(says("something_new"), "something_new");
    }
    #[test]
    fn what_a_hook_may_is_turned() {
        let h = Hook {
            id: "1".into(),
            event: "before_tool".into(),
            argv: vec!["true".into()],
            timeout: 10,
            ..Default::default()
        };
        assert_eq!(
            turned(&h),
            json!({"id": "1", "event": "before_tool", "argv": ["true"], "timeout": 10, "blocking": true})
        );
    }
}
