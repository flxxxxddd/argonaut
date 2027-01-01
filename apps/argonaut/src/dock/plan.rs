//! A proposed plan as a road with its stops. It runs only when this shown revision is approved here.
use std::{sync::Arc, time::Instant};

use argonaut_client::protocol::{Part, Plan, PlanMore, PlanStep, Text};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    motion::Ease,
    *,
};
use gpui::{prelude::*, *};

use super::card::Card;
use crate::hands::Hands;

#[derive(Clone, Copy, PartialEq)]
enum Doing {
    Nothing,
    /// asks for changes
    Ask,
    Edit,
}
struct Stop {
    id: Text,
    after: Vec<Text>,
    files: Vec<Text>,
    text: Entity<Area>,
}
/// The plan as the user writes it.
struct Draft {
    goal: Entity<Area>,
    steps: Vec<Stop>,
}
pub struct Review {
    to: Hands,
    part: Arc<Part>,
    plan: Plan,
    /// the revision before this one
    older: Option<Plan>,
    keys: FocusHandle,
    approve: FocusHandle,
    wish: Entity<Area>,
    open: bool,
    sent: bool,
    /// risks, checks and the way back are shown
    more: bool,
    doing: Doing,
    draft: Option<Draft>,
    born: Instant,
    roll: Roll,
    pub most: f32,
    _hears: Subscription,
}

/// What this step is against the last revision.
fn news(step: &PlanStep, older: Option<&Plan>) -> &'static str {
    match older.map(|o| o.steps.iter().find(|s| s.id == step.id)) {
        Some(None) => "new",
        Some(Some(was)) if was.text != step.text => "changed",
        _ => "",
    }
}
/// The plan with other steps, and the rest of it as it was.
fn written(
    args: &serde_json::Value,
    goal: &str,
    steps: &[(Text, String, Vec<Text>, Vec<Text>)],
) -> serde_json::Value {
    let mut plan = args.clone();
    plan["goal"] = goal.trim().into();
    plan["steps"] = steps
        .iter()
        .map(|(id, text, files, after)| {
            let mut s = serde_json::json!({"id": id, "text": text.trim()});
            if !files.is_empty() {
                s["files"] = serde_json::json!(files)
            }
            // nothing waits for a step that is gone
            let after: Vec<_> = after
                .iter()
                .filter(|a| steps.iter().any(|s| s.0 == **a))
                .collect();
            if !after.is_empty() {
                s["after"] = serde_json::json!(after)
            }
            s
        })
        .collect();
    plan
}
fn notes(p: &Plan) -> Vec<(&'static str, String)> {
    let all = |v: &[Text]| {
        let some: Vec<&str> = v.iter().map(|t| &**t).filter(|t| !t.is_empty()).collect();
        some.join("\n")
    };
    [
        ("assumptions", all(&p.assumptions)),
        ("alternatives", all(&p.alternatives)),
        ("risks", all(&p.risks)),
        ("verification", all(&p.verification)),
        ("rollback", p.rollback.to_string()),
        ("unresolved", all(&p.unresolved)),
    ]
    .into_iter()
    .filter(|n| !n.1.is_empty())
    .collect()
}

impl Review {
    pub fn new(part: Arc<Part>, to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let wish = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("what should be different")
        });
        let hears = cx.subscribe_in(&wish, window, |c, _, e, window, cx| match e {
            AreaEvent::Submit => c.ask(cx),
            AreaEvent::Escape => c.calm(window, cx),
            _ => cx.notify(),
        });
        let mut c = Self {
            to,
            plan: Plan::default(),
            older: None,
            part: part.clone(),
            keys: cx.focus_handle(),
            approve: cx.focus_handle(),
            wish,
            open: true,
            sent: false,
            more: false,
            doing: Doing::Nothing,
            draft: None,
            born: motion::now(),
            roll: Roll::default(),
            most: 420.,
            _hears: hears,
        };
        c.read(part);
        c
    }
    fn read(&mut self, part: Arc<Part>) {
        self.plan = part.read();
        self.older = part.revisions.last().cloned();
        self.part = part
    }
    pub fn follow(&mut self, part: Arc<Part>, _: &mut Window, cx: &mut Context<Self>) {
        if part.args != self.part.args {
            let another = self.plan.revision;
            self.read(part);
            if self.plan.revision != another {
                self.sent = false;
                self.doing = Doing::Nothing;
                self.draft = None;
                self.born = motion::now();
                self.roll.to_top()
            }
        }
        if self.to.talk(cx).is_some_and(|t| !t.refused.is_empty()) {
            self.sent = false
        }
        cx.notify()
    }

    // ── what can be done with it ──
    fn decide(&mut self, choice: &str, more: PlanMore, cx: &mut Context<Self>) {
        if self.sent {
            return;
        }
        self.sent = true;
        let part = self.part.clone();
        self.to.act(cx, |t, d, _| t.decide(&part, choice, more, d));
        cx.notify()
    }
    fn stay(&mut self, text: String, cx: &mut Context<Self>) {
        let more = PlanMore {
            text: Some(text),
            ..Default::default()
        };
        self.decide("stay", more, cx)
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        let text = self.wish.read(cx).text().to_owned();
        if !text.trim().is_empty() {
            self.stay(text, cx)
        }
    }
    fn calm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doing = Doing::Nothing;
        self.draft = None;
        window.focus(&self.approve, cx);
        cx.notify()
    }
    fn wishes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.doing = Doing::Ask;
        let focus = self.wish.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify()
    }
    fn area(
        &self,
        text: &str,
        hint: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Area> {
        let area = cx.new(|cx| Area::new(window, cx).line().hinted(hint).with(text));
        cx.subscribe_in(&area, window, |c, _, e, window, cx| match e {
            AreaEvent::Escape => c.calm(window, cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => cx.notify(),
        })
        .detach();
        area
    }
    fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let goal = self.area(&self.plan.goal, "the goal", window, cx);
        let steps = self
            .plan
            .steps
            .iter()
            .map(|s| Stop {
                id: s.id.clone(),
                after: s.after.clone(),
                files: s.files.clone(),
                text: self.area(&s.text, "what is done in this step", window, cx),
            })
            .collect();
        let focus = goal.focus_handle(cx);
        window.focus(&focus, cx);
        self.draft = Some(Draft { goal, steps });
        self.doing = Doing::Edit;
        self.born = motion::now();
        cx.notify()
    }
    fn change(&mut self, f: impl FnOnce(&mut Vec<Stop>), cx: &mut Context<Self>) {
        if let Some(d) = &mut self.draft {
            f(&mut d.steps)
        }
        cx.notify()
    }
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.area("", "what is done in this step", window, cx);
        let focus = text.focus_handle(cx);
        self.change(
            |steps| {
                let free = |n: &usize| !steps.iter().any(|s| *s.id == *format!("u{n}"));
                let n = (steps.len() + 1..).find(free).unwrap_or_default();
                steps.push(Stop {
                    id: format!("u{n}").into(),
                    after: vec![],
                    files: vec![],
                    text,
                })
            },
            cx,
        );
        window.focus(&focus, cx)
    }
    /// All that is written can be saved.
    fn sound(&self, cx: &App) -> bool {
        let some = |a: &Entity<Area>| !a.read(cx).text().trim().is_empty();
        self.draft.as_ref().is_some_and(|d| {
            some(&d.goal) && !d.steps.is_empty() && d.steps.iter().all(|s| some(&s.text))
        })
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.draft.as_ref().filter(|_| self.sound(cx)) else {
            return;
        };
        let steps: Vec<_> = d
            .steps
            .iter()
            .map(|s| {
                let text = s.text.read(cx).text().to_owned();
                (s.id.clone(), text, s.files.clone(), s.after.clone())
            })
            .collect();
        let plan = written(&self.part.args, d.goal.read(cx).text(), &steps);
        let more = PlanMore {
            plan: Some(plan),
            ..Default::default()
        };
        self.decide("edit", more, cx)
    }
    pub fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        window.focus(&self.approve, cx);
        cx.notify()
    }
    fn shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
        let page = self.to.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.home(w, cx)).ok();
        })
    }

    // ── how it looks ──
    fn stop(&self, i: usize, n: usize, s: &PlanStep, l: &Look) -> Div {
        let what = news(s, self.older.as_ref());
        let fresh = !what.is_empty();
        self.road(i, n, fresh, l)
            .min_h(u(38.))
            .pb(u(10.))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .pt(u(4.))
                    .gap(u(2.))
                    .child(
                        said(s.text.to_string())
                            .whitespace_normal()
                            .text_size(u(14.)),
                    )
                    .when(!s.files.is_empty(), |d| {
                        d.child(
                            quiet(s.files.join("  "), l)
                                .text_size(u(11.))
                                .font_family(l.mono.clone()),
                        )
                    }),
            )
            .when(fresh, |d| {
                d.child(pill(what, l.amber).flex_none().mt(u(3.)))
            })
    }
    /// From this stop to the next one.
    fn road(&self, i: usize, n: usize, fresh: bool, l: &Look) -> Div {
        row()
            .w_full()
            .relative()
            .items_start()
            .gap(u(14.))
            .when(i + 1 < n, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(u(13.))
                        .top(u(30.))
                        .bottom(u(-2.))
                        .w(u(2.))
                        .rounded(u(1.))
                        .bg(l.amber.alpha(0.32)),
                )
            })
            .child(
                div()
                    .size(u(28.))
                    .mt(u(2.))
                    .flex_none()
                    .rounded(u(14.))
                    .bg(l.amber.alpha(if fresh { 1. } else { 0.16 }))
                    .border(px(1.5))
                    .border_color(l.amber.alpha(if fresh { 1. } else { 0.55 }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        label((i + 1).to_string())
                            .text_size(u(12.))
                            .text_color(if fresh { l.amber_ink } else { l.amber }),
                    ),
            )
    }
    fn stop_edited(
        &self,
        i: usize,
        n: usize,
        s: &Stop,
        l: &Look,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let small = |id: &'static str, sign: &'static str, about: &'static str, on: bool| {
            btn((id, i))
                .wide(34.)
                .bare()
                .icon(sign, 16.)
                .about(about)
                .enabled(on)
        };
        self.road(i, n, false, l)
            .h(u(50.))
            .gap(u(10.))
            .child(field(&s.text, "", window, cx).flex_1().w_auto().h(u(42.)))
            .child(
                row()
                    .mt(u(5.))
                    .flex_none()
                    .child(small("up", "arrow-up", "move up", i > 0).on_click(
                        cx.listener(move |c, _, _, cx| c.change(|s| s.swap(i, i - 1), cx)),
                    ))
                    .child(
                        small("down", "arrow-down", "move down", i + 1 < n).on_click(
                            cx.listener(move |c, _, _, cx| c.change(|s| s.swap(i, i + 1), cx)),
                        ),
                    )
                    .child(
                        small("out", "x", "remove the step", n > 1).on_click(cx.listener(
                            move |c, _, _, cx| {
                                c.change(
                                    |s| {
                                        s.remove(i);
                                    },
                                    cx,
                                )
                            },
                        )),
                    ),
            )
    }
    fn rows(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let come = arrive(self.born);
        let mut d = col().w_full().gap(u(10.));
        if let Some(draft) = &self.draft {
            let n = draft.steps.len();
            let goal = field(&draft.goal, "", window, cx);
            let steps: Vec<_> = draft
                .steps
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let row = self.stop_edited(i, n, s, l, window, cx);
                    div()
                        .id(SharedString::from(format!("edited-{}", s.id)))
                        .w_full()
                        .child(row)
                })
                .collect();
            return d.child(goal).child(col().w_full().children(steps)).child(
                div().pl(u(34.)).child(
                    btn("add-step")
                        .bare()
                        .icon("plus", 15.)
                        .text("add a step")
                        .on_click(cx.listener(|c, _, w, cx| c.add(w, cx))),
                ),
            );
        }
        let p = &self.plan;
        let about = [
            p.rationale.to_string(),
            if p.scope.is_empty() {
                String::new()
            } else {
                format!("In {}", p.scope)
            },
            if p.next.is_empty() {
                String::new()
            } else {
                format!("Next: {}", p.next)
            },
        ]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
        d = d.child(
            come.clone().from(14.).wrap(
                col()
                    .px(u(2.))
                    .gap(u(4.))
                    .child(
                        said(p.goal.to_string())
                            .whitespace_normal()
                            .text_size(u(18.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .when(!about.is_empty(), |d| {
                        d.child(quiet(about, l).text_size(u(13.)))
                    }),
            ),
        );
        let n = p.steps.len();
        let gone = self.older.iter().flat_map(|o| &o.steps);
        let gone = gone.filter(|s| !p.steps.iter().any(|n| n.id == s.id));
        d = d.child(
            col()
                .w_full()
                .children(p.steps.iter().enumerate().map(|(i, s)| {
                    come.clone()
                        .index(i + 2)
                        .step(50.)
                        .wrap(self.stop(i, n, s, l))
                }))
                .children(gone.map(|s| {
                    row()
                        .items_start()
                        .py(u(7.))
                        .pl(u(6.))
                        .gap(u(21.))
                        .child(icon("x", 15., l.muted))
                        .child(
                            quiet(s.text.to_string(), l)
                                .text_size(u(13.))
                                .line_through(),
                        )
                })),
        );
        let notes = notes(p);
        if !notes.is_empty() {
            let reveal = motion::turn(own(&"notes".into(), window), self.more, 300., Ease::Quint);
            d = d.child(
                col()
                    .w_full()
                    .child(
                        div().ml(u(-8.)).child(
                            btn("more")
                                .bare()
                                .font(12.)
                                .icon("chevron-right", 14.)
                                .turned(90. * reveal)
                                .text("risks, checks and the way back")
                                .on_click(cx.listener(|c, _, _, cx| {
                                    c.more = !c.more;
                                    cx.notify()
                                })),
                        ),
                    )
                    .when(reveal > 0., |d| {
                        d.child(unfold(
                            "notes",
                            reveal,
                            col()
                                .w_full()
                                .pt(u(6.))
                                .gap(u(6.))
                                .children(notes.into_iter().map(|(name, text)| {
                                    col()
                                        .w_full()
                                        .px(u(14.))
                                        .py(u(9.))
                                        .gap(u(2.))
                                        .rounded(u(l.round(14.)))
                                        .bg(l.card)
                                        .child(label(name).text_size(u(11.)).text_color(l.amber))
                                        .child(quiet(text, l).text_size(u(13.)).text_color(l.fg))
                                })),
                        ))
                    }),
            )
        }
        d.when(self.doing == Doing::Ask, |d| {
            d.child(field(&self.wish, "pencil", window, cx))
        })
    }
    fn ends(&self, l: &Look, cx: &mut Context<Self>) -> Div {
        let refused = self
            .to
            .talk(cx)
            .map_or(String::new(), |t| t.refused.to_string());
        let sent = self.sent;
        if self.to.talk(cx).is_some_and(|t| t.race.is_some()) {
            return col().w_full().child(
                label("take this one, and then it can be approved")
                    .text_size(u(12.))
                    .text_color(l.muted),
            );
        }
        let calm = cx.listener(|c, _, w, cx| c.calm(w, cx));
        let line = || row().w_full().flex_wrap().gap(u(6.));
        let acts = match self.doing {
            Doing::Edit => line()
                .child(
                    btn("save")
                        .high(40.)
                        .selected(true)
                        .text("save as a new revision")
                        .enabled(self.sound(cx) && !sent)
                        .on_click(cx.listener(|c, _, _, cx| c.save(cx))),
                )
                .child(btn("cancel").high(40.).bare().text("cancel").on_click(calm)),
            Doing::Ask => line()
                .child(
                    btn("send")
                        .high(40.)
                        .selected(true)
                        .text("send")
                        .enabled(!sent && !self.wish.read(cx).text().trim().is_empty())
                        .on_click(cx.listener(|c, _, _, cx| c.ask(cx))),
                )
                .child(btn("cancel").high(40.).text("cancel").on_click(calm)),
            Doing::Nothing => line()
                .child(
                    btn("approve")
                        .high(40.)
                        .pad(30.)
                        .base(l.amber)
                        .face(l.amber_ink)
                        .icon("player-play", 14.)
                        .text("approve and start")
                        .enabled(!sent)
                        .focus(&self.approve)
                        .on_click(
                            cx.listener(|c, _, _, cx| c.decide("approve", PlanMore::default(), cx)),
                        ),
                )
                .child(
                    btn("wishes")
                        .high(40.)
                        .text("ask for changes")
                        .enabled(!sent)
                        .on_click(cx.listener(|c, _, w, cx| c.wishes(w, cx))),
                )
                .child(
                    btn("edit")
                        .high(40.)
                        .icon("pencil", 15.)
                        .text("edit")
                        .enabled(!sent)
                        .on_click(cx.listener(|c, _, w, cx| c.edit(w, cx))),
                )
                .child(
                    btn("stay")
                        .high(40.)
                        .bare()
                        .text("keep planning")
                        .enabled(!sent)
                        .on_click(cx.listener(|c, _, _, cx| c.stay(String::new(), cx))),
                )
                .child(
                    btn("exit")
                        .high(40.)
                        .bare()
                        .text("leave it")
                        .about("leave plan mode without running anything")
                        .enabled(!sent)
                        .on_click(
                            cx.listener(|c, _, _, cx| c.decide("exit", PlanMore::default(), cx)),
                        ),
                ),
        };
        col()
            .w_full()
            .gap(u(8.))
            .when(!refused.is_empty(), |d| {
                d.child(said(refused).whitespace_normal().text_color(l.danger))
            })
            .child(acts)
            .when(self.doing == Doing::Nothing, |d| {
                d.child(
                    label("every edit and command still asks as usual")
                        .text_size(u(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted.alpha(0.8)),
                )
            })
    }
}
impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let n = self
            .draft
            .as_ref()
            .map_or(self.plan.steps.len(), |d| d.steps.len());
        let mut title = if self.doing == Doing::Edit {
            "edit the plan".to_owned()
        } else {
            "a plan to look at".into()
        };
        if self.plan.revision > 1 {
            title += &format!(" · revision {}", self.plan.revision)
        }
        let count = label(if n == 1 {
            "1 step".into()
        } else {
            format!("{n} steps")
        })
        .text_size(u(12.))
        .text_color(l.muted);
        let fold = cx.listener(|c, _, w, cx| {
            if c.open {
                c.shut(w, cx)
            } else {
                c.focus_in(w, cx)
            }
        });
        let card = Card {
            icon: "list-check",
            title: title.into(),
            verbatim: false,
            dye: l.amber,
            open: self.open,
            most: self.most,
            lit: self.keys.contains_focused(window, cx),
            roll: self.roll.clone(),
            extras: count.into_any_element(),
            rows: self.rows(&l, window, cx).into_any_element(),
            ends: self.ends(&l, cx).into_any_element(),
            on_fold: Box::new(fold),
        };
        div()
            .id("review")
            .w_full()
            .track_focus(&self.keys)
            .on_key_down(cx.listener(|c, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if c.doing == Doing::Nothing {
                        c.shut(w, cx)
                    } else {
                        c.calm(w, cx)
                    }
                }
            }))
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    #[test]
    fn a_plan_that_was_edited_keeps_the_rest() {
        let args = json!({"goal": "g", "risks": ["r"], "steps": [{"id": "a", "text": "one"}]});
        let step = |id: &str, after: &[&str]| {
            let after = after.iter().map(|a| (*a).into()).collect();
            (id.into(), format!(" {id} "), vec![], after)
        };
        let p = written(&args, " other ", &[step("b", &["a"]), step("c", &["b"])]);
        assert_eq!(
            p,
            json!({"goal": "other", "risks": ["r"], "steps": [{"id": "b", "text": "b"}, {"id": "c", "text": "c", "after": ["b"]}]})
        );
    }
    #[test]
    fn a_revision_says_what_is_new() {
        let step = |id: &str, text: &str| PlanStep {
            id: id.into(),
            text: text.into(),
            ..Default::default()
        };
        let old = Plan {
            steps: vec![step("a", "one"), step("b", "two")],
            ..Default::default()
        };
        assert_eq!(news(&step("a", "one"), Some(&old)), "");
        assert_eq!(news(&step("b", "2"), Some(&old)), "changed");
        assert_eq!(news(&step("c", "3"), Some(&old)), "new");
        assert_eq!(news(&step("c", "3"), None), "");
    }
}
