//! Checks of the project: commands with a known end, run by you and never in plan mode.
use std::sync::Arc;

use argonaut_client::{
    protocol::{Check, CheckAct, Checked, Command, MemoryAct, Mode, Text, Verify},
    words::split,
};
use argonaut_ui::{
    sets::{entry, set, write},
    *,
};
use gpui::{prelude::*, *};
use serde_json::json;

use super::done;
use crate::hands::Hands;

pub struct Checks {
    to: Hands,
    opened: Option<Text>,
    _sub: Subscription,
}
fn told(last: Option<&Checked>) -> String {
    let Some(c) = last else {
        return "not run yet".into();
    };
    let mut out = match (&*c.state, c.code) {
        ("failed", Some(n)) => format!("failed, {n}"),
        ("broken", _) => "could not run".into(),
        (s, _) => s.to_owned(),
    };
    if let Some(s) = c.seconds {
        out += &format!(" · {} s", s.round())
    }
    if c.stale {
        out += " · the project has changed since"
    }
    if c.changed {
        out += " · it changed files"
    }
    out
}
fn kind(c: &Check) -> Kind {
    match &c.last {
        _ if c.running => Kind::Run,
        None => Kind::Open,
        Some(l) if l.stale => Kind::Off,
        Some(l) => match &*l.state {
            "passed" => Kind::Done,
            "failed" | "broken" => Kind::Fail,
            _ => Kind::Off,
        },
    }
}
/// The command and what it has printed.
fn printed(c: &Check) -> String {
    let mut out = format!("{}$ {}", c.dir, c.argv.join(" "));
    if let Some(l) = c.last.as_ref().filter(|l| !l.output.is_empty()) {
        out += "\n\n";
        out += &l.output
    }
    out
}
/// The end of what was printed, for a question about it.
fn asked(c: &Check) -> String {
    let all = c.last.as_ref().map_or("", |l| &l.output);
    let from = all.char_indices().rev().nth(2999).map_or(0, |c| c.0);
    format!("The check \"{}\" failed:\n\n{}", c.label, &all[from..])
}

impl Checks {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let checks = Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
            opened: None,
        };
        checks.tell(CheckAct::Look {}, cx);
        checks
    }
    fn tell(&self, act: CheckAct, cx: &mut App) {
        self.to.say(cx, |chat| Command::Verify { chat, act })
    }
    fn does(
        &self,
        act: impl Fn() -> CheckAct + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        self.to
            .says(move |chat| Command::Verify { chat, act: act() })
    }
    fn one(&self, c: &Check, can: bool, cx: &mut Context<Self>) -> Fold {
        let failed = c
            .last
            .as_ref()
            .is_some_and(|l| matches!(&*l.state, "failed" | "broken"));
        let stale = c.last.as_ref().is_some_and(|l| l.stale);
        let open = self.opened.as_ref() == Some(&c.id);
        let id = c.id.clone();
        let first = if c.running {
            btn("stop")
                .icon("player-stop", 13.)
                .text("stop")
                .on_click(self.does(|| CheckAct::Stop))
        } else {
            let id = id.clone();
            btn("run")
                .selected(true)
                .icon("player-play", 13.)
                .text("run")
                .enabled(can)
                .on_click(self.does(move || CheckAct::Run {
                    ids: vec![id.clone()],
                }))
        };
        let mut acts = vec![first];
        if failed && !c.running {
            let (to, text) = (self.to.clone(), asked(c));
            acts.push(
                btn("ask")
                    .icon("message", 14.)
                    .text("ask about it")
                    .about("put the end of the output into the message")
                    .on_click(move |_, w, cx| {
                        let text = text.clone();
                        to.act(cx, |t, _, now| t.write(text, now));
                        done(&to, w, cx)
                    }),
            )
        }
        acts.push({
            let id = id.clone();
            btn("drop")
                .icon("trash", 14.)
                .text("delete")
                .on_click(self.does(move || CheckAct::Drop { id: id.clone() }))
        });
        fold(
            SharedString::from(format!("check-{id}")),
            c.label.to_string(),
            open,
        )
        .mark(kind(c))
        .detail(if c.running {
            "running".into()
        } else {
            told(c.last.as_ref())
        })
        .danger(failed && !stale && !c.running)
        .words(printed(c))
        .acts(acts)
        .on_flip(cx.listener(move |s, _, _, cx| {
            s.opened = (s.opened.as_ref() != Some(&id)).then(|| id.clone());
            cx.notify()
        }))
    }
    /// The engine has seen the agent run it, and has kept it.
    fn learned(&self, fact: Text) -> impl IntoElement + use<> {
        let to = self.to.clone();
        set("learned").row(
            entry("a check that works")
                .icon("bulb")
                .detail("saved to the memory of the project")
                .end(btn("undo").text("undo").on_click(move |_, _, cx| {
                    let fact = fact.clone();
                    to.say(cx, |chat| Command::Memory {
                        chat,
                        act: MemoryAct::Change {
                            scope: "project".into(),
                            id: Some(fact),
                            pinned: None,
                            off: None,
                            drop: Some(true),
                            mode: None,
                        },
                    });
                    to.act(cx, |t, _, _| t.learned = None);
                }))
                .end(
                    btn("fine")
                        .wide(32.)
                        .bare()
                        .icon("x", 15.)
                        .about("dismiss")
                        .on_click(self.to.does(|t, _, _| t.learned = None)),
                ),
        )
    }
}
impl Render for Checks {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let Some(t) = self.to.talk(cx) else {
            return div().into_any_element();
        };
        let plan = t.mode == Mode::Plan;
        let learned = t.learned.as_ref().map(|l| l.fact.clone());
        let got: Option<Arc<Verify>> = t.known.verify.clone().filter(|v| !v.root.is_empty());
        let known = got.is_some();
        let got = got.unwrap_or_default();
        let runs = got.rows.iter().any(|r| r.running);
        let can = !runs && !plan;
        let rows: Vec<_> = got.rows.iter().map(|c| self.one(c, can, cx)).collect();
        let several = rows.len() > 1;
        let ids: Vec<Text> = got.rows.iter().map(|r| r.id.clone()).collect();
        let hint = if rows.is_empty() {
            "a command, like cargo test"
        } else {
            "one more command"
        };
        let more = write("new-check", hint).on_done(cx.listener(|s, text: &str, _, cx| {
            let argv = split(text);
            if !argv.is_empty() {
                let label: String = text.chars().take(60).collect();
                let check = json!({"label": label, "argv": argv});
                s.tell(CheckAct::Save { check }, cx)
            }
        }));
        let all = several.then(|| {
            row().h(u(54.)).px(u(14.)).child(if runs {
                btn("stop-all")
                    .icon("player-stop", 13.)
                    .text("stop")
                    .on_click(self.does(|| CheckAct::Stop))
            } else {
                btn("run-all")
                    .selected(true)
                    .icon("player-play", 13.)
                    .text("run all of them")
                    .enabled(can)
                    .on_click(self.does(move || CheckAct::Run { ids: ids.clone() }))
            })
        });
        let offers = got.offers.iter().enumerate().map(|(i, c)| {
            let check = json!({"label": c.label, "argv": c.argv, "dir": c.dir, "timeout": c.timeout, "edits": c.edits});
            btn(("offer", i))
                .icon("plus", 14.)
                .text(c.label.to_string())
                .verbatim()
                .about(format!("add {}", c.argv.join(" ")))
                .on_click(self.does(move || CheckAct::Save {
                    check: check.clone(),
                }))
        });
        let found = (!got.offers.is_empty()).then(|| {
            set("found in the project").index(1).row(
                div()
                    .flex()
                    .flex_wrap()
                    .p(u(12.))
                    .gap(u(6.))
                    .children(offers),
            )
        });
        let checks = set("checks of the project").rows(rows);
        let checks = if known {
            checks.row(more).rows(all)
        } else {
            checks.row(
                quiet("choose the project of this chat first", &l)
                    .px(u(18.))
                    .py(u(18.)),
            )
        };
        col()
            .w_full()
            .children(learned.map(|f| self.learned(f)))
            .child(checks)
            .children(found)
            .child(
                quiet(
                    if plan {
                        "plan mode runs nothing"
                    } else {
                        "they run as you, without a shell and without keys"
                    },
                    &l,
                )
                .px(u(6.)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn check(json: &str) -> Check {
        serde_json::from_str(json).unwrap()
    }
    #[test]
    fn a_check_says_how_it_went() {
        let c = check(r#"{"label":"tests","argv":["cargo","test"]}"#);
        assert_eq!((kind(&c), &*told(None)), (Kind::Open, "not run yet"));
        let c = check(
            r#"{"label":"tests","argv":["cargo","test"],"last":{"state":"failed","code":101,"seconds":12.4,"output":"no"}}"#,
        );
        assert_eq!(kind(&c), Kind::Fail);
        assert_eq!(told(c.last.as_ref()), "failed, 101 · 12 s");
        assert_eq!(printed(&c), "$ cargo test\n\nno");
        let c = check(r#"{"label":"tests","last":{"state":"passed","code":0,"stale":true}}"#);
        assert_eq!(kind(&c), Kind::Off);
        assert_eq!(
            told(c.last.as_ref()),
            "passed · the project has changed since"
        );
    }
    #[test]
    fn a_question_gets_the_end_of_a_long_output() {
        let mut c = check(r#"{"label":"tests","last":{"state":"failed"}}"#);
        c.last.as_mut().unwrap().output = "я".repeat(5000).into();
        assert_eq!(asked(&c).chars().filter(|c| *c == 'я').count(), 3000);
    }
}
