//! An answered question, a decided plan or a list of steps, in short.
use argonaut_client::{
    protocol::{Part, Plan, Questions, State, TodoList},
    told,
};
use argonaut_ui::{marks::Kind, *};
use gpui::{prelude::*, *};

use crate::talk::rows::Row;

struct Short {
    text: String,
    detail: String,
    /// a head in small letters and what stands under it
    lines: Vec<(String, String)>,
    mark: Result<Kind, f32>,
}

fn questions(p: &Part) -> Short {
    let asked: Questions = p.read();
    let answer = p.answer.as_ref();
    let lines: Vec<_> = asked
        .questions
        .iter()
        .map(|q| {
            let given = answer.and_then(|a| a.answers.iter().find(|a| a.id == q.id));
            let text = match given.map(told) {
                Some(t) if t.is_empty() => "skipped".into(),
                Some(t) => t,
                None => String::new(),
            };
            (q.title.to_string(), text)
        })
        .collect();
    let cancelled = answer.is_some_and(|a| a.cancelled);
    // the answer itself is worth more than the word that there was one
    let text = match (&p.state, cancelled, lines.len()) {
        (State::Question, ..) => "waits for your answer".into(),
        (s, ..) if *s != State::Done => "the question was not answered".into(),
        (_, true, _) => "you did not answer".into(),
        (_, _, 1) => lines[0].1.clone(),
        (_, _, n) => format!("you answered {n} questions"),
    };
    let detail = if lines.len() == 1 {
        lines[0].0.clone()
    } else {
        let all: Vec<_> = lines
            .iter()
            .map(|l| &*l.1)
            .filter(|t| !t.is_empty())
            .collect();
        all.join(", ")
    };
    Short {
        text,
        detail,
        lines,
        mark: Ok(match p.state {
            State::Question => Kind::Wait,
            State::Done if !cancelled => Kind::Done,
            _ => Kind::Off,
        }),
    }
}
fn plan(p: &Part) -> Short {
    let plan: Plan = p.read();
    let answer = p.answer.as_ref();
    let choice = answer.map_or("", |a| &*a.choice);
    let revision = if plan.revision > 1 {
        format!(", revision {}", plan.revision)
    } else {
        String::new()
    };
    let went = match (&p.state, choice) {
        (State::Question, _) => " waits for your decision",
        (_, "approve") => " approved",
        (_, "exit") => " left without running",
        (_, "stay") => " sent back for changes",
        _ => " was not decided",
    };
    let mut lines = vec![("goal".to_owned(), plan.goal.to_string())];
    lines.extend(
        plan.steps
            .iter()
            .enumerate()
            .map(|(i, s)| (String::new(), format!("{}. {}", i + 1, s.text))),
    );
    if let Some(a) = answer.filter(|a| !a.text.is_empty()) {
        lines.push(("your wish".into(), a.text.to_string()))
    }
    Short {
        text: format!("plan{revision}{went}"),
        detail: plan.goal.to_string(),
        lines,
        mark: Ok(match p.state {
            State::Question => Kind::Wait,
            State::Done if choice != "exit" && !answer.is_some_and(|a| a.cancelled) => Kind::Done,
            _ => Kind::Off,
        }),
    }
}

pub fn receipt<F: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
    r: &Row,
    open: bool,
    flip: F,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let l = look(cx);
    let p: Part = r.part.as_deref().cloned().unwrap_or_default();
    let name = SharedString::from(format!("receipt-{}", r.index));
    if &*p.name == "todo" {
        let items = p.read::<TodoList>().items;
        let done = items.iter().filter(|i| &*i.state == "done").count();
        let text = if done == items.len() {
            "all steps are done".into()
        } else {
            format!("{done} of {} steps done", items.len())
        };
        let active = items.iter().find(|i| &*i.state == "active");
        let part = done as f32 / items.len().max(1) as f32;
        return work(name, ring(("ring", r.index), part, 18.), text)
            .detail(active.map_or(String::new(), |i| i.text.to_string()), false)
            .open(open)
            .on_flip(flip)
            .body(move |_, cx| {
                let l = look(cx);
                let n = items.len();
                col().w_full().children(
                    items
                        .iter()
                        .enumerate()
                        .map(|(i, t)| todo(("todo", i), &t.text, &t.state, i + 1 == n, &l)),
                )
            });
    }
    let is_plan = &*p.name == "propose_plan";
    let short = if is_plan { plan(&p) } else { questions(&p) };
    let ink = if is_plan { l.amber } else { l.accent };
    let sign = match short.mark {
        Ok(kind) => mark(("sign", r.index), kind).ink(ink).into_any_element(),
        Err(part) => ring(("ring", r.index), part, 18.).into_any_element(),
    };
    let lines = short.lines;
    work(name, sign, short.text)
        .detail(short.detail, false)
        .open(open)
        .on_flip(flip)
        .body(move |_, cx| {
            let l = look(cx);
            col()
                .w_full()
                .gap(u(8.))
                .children(lines.into_iter().map(|(head, text)| {
                    col()
                        .w_full()
                        .when(!head.is_empty(), |d| d.child(quiet(head, &l)))
                        .when(!text.is_empty(), |d| {
                            d.child(said(text).whitespace_normal().w_full())
                        })
                }))
        })
}
