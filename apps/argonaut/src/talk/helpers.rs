//! Parts of a question that helpers look into side by side. Only approved, detached copies can be changed.
use std::sync::Arc;

use argonaut_client::{
    names,
    protocol::{Command, Config, Helped, Part, State, Text, Worker},
};
use argonaut_ui::{marks::Kind, motion::key, prose::paper, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands, talk::rows::Row};

/// How a helper is, in the words of its line.
struct Phase {
    word: &'static str,
    mark: Kind,
}
fn phase(w: &Worker, asking: bool, runs: bool) -> Phase {
    let state = match &*w.state {
        // a run that was cut off left its helpers in the middle
        "waits" | "works" if !asking && !runs => "stopped",
        s => s,
    };
    let (word, mark) = match state {
        "works" => ("working", Kind::Run),
        "done" => ("done", Kind::Done),
        "failed" => ("failed", Kind::Fail),
        "stopped" => ("stopped", Kind::Off),
        _ => ("waits for its turn", Kind::Open),
    };
    Phase { word, mark }
}
fn detail(w: &Worker, p: &Phase, runs: bool, mine: bool, cfg: &Config) -> String {
    let fate = match &w.settled {
        Some(s) if &*s.how == "taken" => "taken into the project",
        Some(_) => "thrown away",
        None if mine => "waits for you",
        None => "",
    };
    let steps = match w.steps {
        0 => String::new(),
        1 => "1 step".into(),
        n => format!("{n} steps"),
    };
    let tokens = w.tokens.filter(|t| *t > 0).map_or(String::new(), |t| {
        format!("{t}{} tokens", if w.partial { "+" } else { "" })
    });
    let doing = if runs && !w.doing.is_empty() {
        w.doing.to_string()
    } else {
        p.word.into()
    };
    [
        fate.to_owned(),
        w.role.to_string(),
        doing,
        steps,
        tokens,
        names::model(cfg, &w.model),
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// Which one is open, and which waits for a second yes before its work is thrown away.
#[derive(Clone, Default)]
pub struct Opened {
    pub at: Option<usize>,
    pub dropping: Option<usize>,
}

pub fn helpers(
    r: &Row,
    opened: Opened,
    clash: impl Fn(usize) -> Option<Helped>,
    to: &Hands,
    cx: &mut App,
) -> AnyElement {
    let l = look(cx);
    let p = r.part.clone().unwrap_or_default();
    let host = to.host.read(cx);
    let cfg = host.desk.config.clone();
    let busy = to.talk(cx).is_some_and(|t| t.busy(&host.desk));
    let (asking, runs) = (p.state == State::Ask, p.state == State::Running);
    let over = p.workers.iter().filter(|w| !w.report.is_empty()).count();
    let n = p.workers.len();
    let title = match () {
        _ if asking => format!("start {n} helpers?"),
        _ if runs => "helpers at work".into(),
        _ => "helpers".into(),
    };
    let word = match (asking, p.budget) {
        (true, Some(b)) => format!("{b} tokens left"),
        (true, None) => String::new(),
        _ => format!("{over} of {n} done"),
    };
    let head = row()
        .h(u(48.))
        .pl(u(17.))
        .pr(u(18.))
        .gap(u(13.))
        .child(if asking {
            icon("stack-2", 20., l.accent).into_any_element()
        } else {
            ring("crew-ring", over as f32 / n.max(1) as f32, 22.)
                .thick(2.8)
                .into_any_element()
        })
        .child(
            line()
                .flex_1()
                .text_size(u(14.))
                .child(shine(title, runs, l.fg, cx)),
        )
        .child(
            label(word)
                .flex_none()
                .text_size(u(12.))
                .text_color(l.muted),
        );
    let mut d = col()
        .w_full()
        .py(u(4.))
        .rounded(u(l.round(20.)))
        .bg(l.card)
        .child(head);
    if !p.base.is_empty() {
        d = d.child(
            quiet(
                format!(
                    "each in a copy of its own, you decide what comes in · {} @ {}",
                    p.project, p.base
                ),
                &l,
            )
            .px(u(18.))
            .pb(u(8.)),
        )
    }
    if p.state == State::Refused {
        let why = if p.output.is_empty() {
            "not started"
        } else {
            &p.output
        };
        d = d.child(quiet(why.to_string(), &l).px(u(18.)).pb(u(10.)))
    }
    for (i, w) in p.workers.iter().enumerate() {
        let ph = phase(w, asking, runs);
        // it has changed something, and it is over
        let mine = !runs && !w.tree.is_empty() && w.diff.lines().any(|l| l.starts_with("@@"));
        let both = clash(i).map(|h| h.conflicts).filter(|c| !c.is_empty());
        let open = opened.at == Some(i);
        let line = detail(w, &ph, runs, mine, &cfg);
        let words = [
            w.model.to_string(),
            w.task.to_string(),
            w.tree.to_string(),
            w.files.join("\n"),
            w.report.to_string(),
            if mine || w.settled.is_some() {
                String::new()
            } else {
                w.diff.to_string()
            },
        ]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        let row_key = r.key();
        let mut one = fold(("helper", i), w.title.to_string(), open)
            .mark(ph.mark)
            .danger(ph.mark == Kind::Fail)
            .detail(line)
            .words(words)
            .on_flip(to.column({
                let row_key = row_key.clone();
                move |c: &mut Column, _, cx| c.helper(&row_key, i, cx)
            }));
        if open && (mine || w.settled.is_some()) && !w.diff.is_empty() {
            one = one.body(paper(("diff", i), w.diff.to_string(), "diff").most(300.))
        }
        if w.settled.is_none() {
            if let Some(both) = &both {
                one = one.body(quiet(
                    format!(
                        "you have changed the same place since: {}. nothing was written",
                        both.join(", ")
                    ),
                    &l,
                ));
                one = one.act(join(i, w, both, busy, to))
            } else if mine {
                one = one.act(
                    btn(("take", i))
                        .high(34.)
                        .icon("check", 15.)
                        .text("take it")
                        .selected(true)
                        .enabled(!busy)
                        .about(format!("bring the changes of {} into the project", w.title))
                        .on_click(settle(r, &p, i, "take", to)),
                )
            }
            if mine {
                let sure = opened.dropping == Some(i);
                let drop = settle(r, &p, i, "drop", to);
                let ask = to.column(move |c, _, cx| c.drop_helper(&row_key, i, cx));
                one = one.act(
                    btn(("drop", i))
                        .high(34.)
                        .icon(if sure { "" } else { "trash" }, 15.)
                        .text(if sure {
                            "throw it away for good"
                        } else {
                            "throw it away"
                        })
                        .bare()
                        .enabled(!busy)
                        .on_click(move |e, w, cx| {
                            if sure {
                                drop(e, w, cx)
                            }
                            ask(e, w, cx)
                        }),
                )
            }
        }
        d = d.child(one)
    }
    if asking {
        let allow = |yes: bool| {
            let id = p.id.clone();
            to.does(move |t, d, _| t.allow(&id, yes, false, d))
        };
        d = d.child(
            row()
                .px(u(14.))
                .pt(u(8.))
                .pb(u(12.))
                .gap(u(8.))
                .child(
                    btn("start")
                        .high(36.)
                        .icon("check", 16.)
                        .text(if p.base.is_empty() {
                            "start them"
                        } else {
                            "let them edit their copies"
                        })
                        .selected(true)
                        .on_click(allow(true)),
                )
                .child(btn("not").high(36.).text("no").on_click(allow(false))),
        )
    }
    d.id(key(("helpers", &p.id)) as usize).into_any_element()
}

fn settle(
    r: &Row,
    p: &Arc<Part>,
    worker: usize,
    act: &'static str,
    to: &Hands,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let (message, step): (Text, Text) = (r.message.id.clone(), p.id.clone());
    to.does(move |t, d, _| {
        d.tell(Command::Helper {
            chat: t.current.clone(),
            message: message.clone(),
            step: step.clone(),
            worker,
            act: act.into(),
        })
    })
}
fn join(i: usize, w: &Worker, both: &[Text], busy: bool, to: &Hands) -> Btn {
    let text = format!(
        "The helper \"{}\" has changed {} in its copy at {}. The project has changed in the same places since. \
         Read both and bring the changes of the helper in, without losing what is there.",
        w.title,
        both.join(", "),
        w.tree
    );
    btn(("join", i))
        .high(34.)
        .icon("sparkles", 15.)
        .text("let the agent join them")
        .selected(true)
        .enabled(!busy)
        .on_click(to.does(move |t, d, now| {
            t.send(&text, Some(vec![]), d, now);
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn a_helper_that_was_cut_off_has_stopped() {
        let w: Worker = serde_json::from_str(
            r#"{"title":"a","role":"explore","state":"works","steps":1,"tokens":40,"partial":true}"#,
        )
        .unwrap();
        let p = phase(&w, false, true);
        assert_eq!(p.mark, Kind::Run);
        assert_eq!(
            detail(&w, &p, true, false, &Config::default()),
            "explore · working · 1 step · 40+ tokens"
        );
        assert_eq!(phase(&w, false, false).word, "stopped");
        // before it is allowed nobody has stopped anything
        assert_eq!(phase(&w, true, false).mark, Kind::Run);
    }
}
