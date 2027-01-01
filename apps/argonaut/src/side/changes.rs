//! What the agent wrote in this chat, and the way back. Files changed by someone since then stay as they are.
use std::{collections::HashSet, sync::Arc};

use argonaut_client::protocol::{self, Command, Edit, PlaceRow, Text};
use argonaut_ui::{
    code::highlights,
    motion::{self, Ease, key},
    sets::{empty, set},
    *,
};
use gpui::{prelude::*, *};

use crate::{hands::Hands, time};

pub struct Changes {
    to: Hands,
    picked: Vec<Text>,
    /// the edit that is looked at place by place
    split: Option<Text>,
    some: Vec<u64>,
    _sub: Subscription,
}
/// What will be with an edit, or what has been.
fn says(state: &str) -> &'static str {
    match state {
        "undone" => "taken back",
        "conflict" => "changed since then",
        "ready" => "will be taken back",
        "failed" => "could not be taken back",
        _ => "",
    }
}
/// Who it was, when it was no step of the agent.
fn whose(by: &str) -> &'static str {
    match by {
        "" => "",
        "undo" => "you took something back",
        "race" => "the best of several answers",
        "helper" => "a helper",
        by if by.starts_with("back:") => "you went back",
        _ => "a command",
    }
}
/// The step to be shown in the chat, when there is one.
fn step_of(r: &Edit) -> Option<&Text> {
    match whose(&r.by) {
        "" => Some(&r.step),
        "a command" => Some(&r.by),
        _ => None,
    }
}
fn detail(r: &Edit, outcome: &str) -> String {
    let folder = r.path.rsplit_once('/').map_or("", |p| p.0);
    [
        &format!("+{} −{}", r.added, r.removed),
        whose(&r.by),
        says(outcome),
        &time::when(r.at),
        folder,
    ]
    .into_iter()
    .filter(|t| !t.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}
/// A box to be ticked; the tick jumps out.
pub(crate) fn tick(k: u64, on: bool, can: bool, l: &Look) -> impl IntoElement + use<> {
    let size = motion::turn(key((k, "tick")), on, 280., Ease::Back(3.));
    let back = if on { l.accent } else { l.accent.alpha(0.) };
    let edge = if on { l.accent } else { l.muted };
    div()
        .size(u(20.))
        .flex_none()
        .rounded(u(7.))
        .border(u(1.5))
        .border_color(motion::dye(key((k, "edge")), edge, 140.))
        .bg(motion::dye(key((k, "box")), back, 140.))
        .opacity(if can || on { 1. } else { 0.35 })
        .flex()
        .items_center()
        .justify_center()
        .when(size > 0., |d| {
            d.child(icon_as("check", 13., l.accent_fg, size, 0.))
        })
}

impl Changes {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        to.say(cx, |chat| Command::Changes { chat, step: None });
        Self {
            _sub: cx.observe(&to.host, |_, _, cx| cx.notify()),
            to,
            picked: vec![],
            split: None,
            some: vec![],
        }
    }
    fn got(&self, cx: &App) -> Option<Arc<protocol::Changes>> {
        self.to.talk(cx).and_then(|t| t.changes.clone())
    }
    /// What was looked at before is no answer any more.
    fn forget(&self, places: bool, cx: &mut Context<Self>) {
        self.to.act(cx, |t, _, _| {
            let Some(c) = &t.changes else { return };
            let mut c = protocol::Changes::clone(c);
            if places {
                if let Some(p) = &mut c.places {
                    p.undo = None
                }
            } else {
                c.undo = None
            }
            t.changes = Some(Arc::new(c))
        });
        cx.notify()
    }
    fn flip(&mut self, step: &Text, cx: &mut Context<Self>) {
        match self.picked.iter().position(|s| s == step) {
            Some(i) => drop(self.picked.remove(i)),
            None => self.picked.push(step.clone()),
        }
        self.forget(false, cx)
    }
    fn part(&mut self, step: &Text, cx: &mut Context<Self>) {
        self.some.clear();
        self.split = (self.split.as_ref() != Some(step)).then(|| step.clone());
        if self.split.is_some() {
            let step = Some(step.clone());
            self.to.say(cx, |chat| Command::Changes { chat, step })
        }
        cx.notify()
    }
    fn undo(&self, preview: bool, cx: &mut Context<Self>) {
        let steps = self.picked.clone();
        self.to.say(cx, |chat| Command::Undo {
            chat,
            steps,
            step: None,
            places: vec![],
            preview,
        })
    }

    /// How much it is, in big numbers that run.
    fn sum(rows: &[Edit], me: EntityId, l: &Look) -> AnyElement {
        if rows.is_empty() {
            return empty("file", "no file was edited here yet", l).into_any_element();
        }
        let files = rows.iter().map(|r| &r.path).collect::<HashSet<_>>().len();
        let added: u64 = rows.iter().map(|r| r.added).sum();
        let removed: u64 = rows.iter().map(|r| r.removed).sum();
        let big = |n: u64, sign: &str, what: &'static str, ink: Hsla| {
            let now = motion::go_from(key((me, "big", what)), 0., n as f32, 700., Ease::Quint);
            col()
                .child(
                    said(format!("{sign}{}", now.round()))
                        .h(u(32.))
                        .text_size(u(24.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(ink),
                )
                .child(
                    label(what)
                        .h(u(18.))
                        .text_size(u(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                )
        };
        let part = added as f32 / (added + removed).max(1) as f32;
        let part = motion::go_from(key((me, "part")), 0., part, 700., Ease::Quint);
        col()
            .w_full()
            .px(u(18.))
            .pt(u(12.))
            .pb(u(14.))
            .gap(u(8.))
            .child(
                row()
                    .gap(u(26.))
                    .child(big(files as u64, "", "files", l.fg))
                    .child(big(added, "+", "lines added", l.accent))
                    .child(big(removed, "−", "removed", l.danger)),
            )
            .child(
                div()
                    .w_full()
                    .h(u(4.))
                    .rounded(u(2.))
                    .bg(l.danger)
                    .child(div().h_full().w(relative(part)).rounded(u(2.)).bg(l.accent)),
            )
            .into_any_element()
    }
    /// One place of an edit, to be taken back alone.
    fn place(
        &self,
        p: &PlaceRow,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let on = self.some.contains(&p.index);
        let id = ElementId::from(("place", p.index as usize));
        let k = own(&id, window);
        let back = if on {
            look::tint(l.control, l.accent.alpha(0.14))
        } else {
            l.control
        };
        let text = p.diff.trim_end().to_owned();
        let ink = highlights(&text, "diff", l);
        let index = p.index;
        reached(lively(div().id(id), k), 12., l)
            .role(Role::CheckBox)
            .aria_label(format!("place {}", index + 1))
            .w_full()
            .max_h(u(160.))
            .overflow_hidden()
            .px(u(10.))
            .py(u(9.))
            .border_1()
            .border_color(if on { l.accent } else { transparent_black() })
            .bg(motion::dye(key((k, "back")), back, 140.))
            .cursor_pointer()
            .font_family(l.mono.clone())
            .text_size(u(11.))
            .line_height(relative(1.45))
            .child(StyledText::new(text).with_highlights(ink))
            .on_click(cx.listener(move |c, _, _, cx| {
                match c.some.iter().position(|i| *i == index) {
                    Some(i) => drop(c.some.remove(i)),
                    None => c.some.push(index),
                }
                c.forget(true, cx)
            }))
    }
    fn places(
        &self,
        r: &Edit,
        got: &protocol::Changes,
        busy: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(p) = got.places.as_ref().filter(|p| p.step == r.step) else {
            return div().h(u(20.)).into_any_element();
        };
        let sure = p.undo.as_ref().is_some_and(|u| u.preview);
        let n = self.some.len();
        let word = match n {
            0 => "choose a place".into(),
            n if sure => format!("take back {n}"),
            _ => "check these places".into(),
        };
        let rows: Vec<_> = p
            .rows
            .iter()
            .map(|p| self.place(p, l, window, cx))
            .collect();
        let step = r.step.clone();
        col()
            .w_full()
            .px(u(14.))
            .pb(u(14.))
            .gap(u(6.))
            .children(rows)
            .when(!p.error.is_empty(), |d| {
                d.child(quiet(p.error.to_string(), l).text_color(l.danger))
            })
            .when(!p.rows.is_empty(), |d| {
                d.child(
                    row().child(
                        btn("back")
                            .enabled(n > 0 && !busy)
                            .selected(sure)
                            .text(word)
                            .when(sure, |b| b.icon("arrow-back-up", 14.))
                            .on_click(cx.listener(move |c, _, _, cx| {
                                let (step, places) = (step.clone(), c.some.clone());
                                c.to.say(cx, |chat| Command::Undo {
                                    chat,
                                    steps: vec![],
                                    step: Some(step),
                                    places,
                                    preview: !sure,
                                })
                            })),
                    ),
                )
            })
            .into_any_element()
    }
    fn edit(
        &self,
        r: &Edit,
        got: &protocol::Changes,
        busy: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let can = &*r.now == "applied";
        let on = self.picked.contains(&r.step);
        let wide = self.split.as_ref() == Some(&r.step);
        let outcome = got
            .undo
            .iter()
            .flat_map(|u| &u.rows)
            .find(|u| u.step == r.step)
            .map_or(&r.now, |u| &u.result);
        let bad = matches!(&**outcome, "conflict" | "failed");
        let id = ElementId::from("head");
        let k = own(&id, window);
        let reveal = motion::turn(key((k, "reveal")), wide, 300., Ease::Quint);
        let back = match () {
            _ if on => 0.13,
            _ if motion::is_hot(k) => 0.08,
            _ => 0.,
        };
        let back = motion::go(key((k, "back")), back, 160., Ease::Linear);
        let name = r.path.rsplit('/').next().unwrap_or_default().to_owned();
        let step = r.step.clone();
        let there = step_of(r).cloned();
        let show = there.clone().map(|step| {
            let to = self.to.clone();
            move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let step = step.clone();
                to.later(w, cx, move |p, w, cx| p.jump_step(&step, w, cx))
            }
        });
        let head = reached(lively(div().id(id), k), 16., l)
            .role(Role::CheckBox)
            .aria_label(r.path.to_string())
            .w_full()
            .h(u(54.))
            .pl(u(18.))
            .pr(u(12.))
            .flex()
            .items_center()
            .gap(u(12.))
            .cursor_pointer()
            .child(tick(k, on, can, l))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(said(name).text_size(u(14.)))
                    .child(
                        said(detail(r, outcome))
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if bad { l.danger } else { l.muted }),
                    ),
            )
            .child(
                row()
                    .flex_none()
                    .children(show.map(|show| {
                        btn("show")
                            .wide(32.)
                            .bare()
                            .icon("eye", 16.)
                            .about("show it in the chat")
                            .on_click(show)
                    }))
                    .when(can, |d| {
                        let step = step.clone();
                        d.child(
                            btn("split")
                                .wide(32.)
                                .bare()
                                .icon("chevron-right", 15.)
                                .turned(90. * reveal)
                                .about("place by place")
                                .on_click(cx.listener(move |c, _, _, cx| {
                                    cx.stop_propagation();
                                    c.part(&step, cx)
                                })),
                        )
                    }),
            )
            .on_click(cx.listener(move |c, _, window, cx| {
                if can || on {
                    c.flip(&step, cx)
                } else if let Some(step) = there.clone() {
                    c.to.later(window, cx, move |p, w, cx| p.jump_step(&step, w, cx))
                }
            }));
        let inside = (reveal > 0.).then(|| self.places(r, got, busy, l, window, cx));
        div()
            .w_full()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset(u(4.))
                    .rounded(u(l.round(16.)))
                    .bg(l.accent.alpha(back)),
            )
            .child(head)
            .when_some(inside, |d, inside| {
                d.child(unfold("places", reveal, inside))
            })
    }
}
impl Render for Changes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let got = self.got(cx).unwrap_or_default();
        let busy = {
            let desk = &self.to.host.read(cx).desk;
            desk.talk(self.to.id).is_some_and(|t| t.busy(desk))
        };
        let can: Vec<Text> = got
            .rows
            .iter()
            .filter(|r| &*r.now == "applied")
            .map(|r| r.step.clone())
            .collect();
        let result = |s: &Text| {
            got.undo
                .iter()
                .filter(|u| u.preview)
                .flat_map(|u| &u.rows)
                .find(|r| r.step == *s)
                .map(|r| &*r.result)
        };
        // every one was looked at, and there is something to do
        let ready = !self.picked.is_empty()
            && self.picked.iter().all(|s| result(s).is_some())
            && self.picked.iter().any(|s| result(s) == Some("ready"));
        let error = got
            .undo
            .iter()
            .flat_map(|u| &u.rows)
            .find(|r| !r.error.is_empty())
            .map(|r| r.error.to_string());
        let sum = Self::sum(&got.rows, cx.entity_id(), &l);
        let mut rows = vec![];
        for r in got.rows.iter().rev() {
            let k = key(&r.step);
            rows.push(
                window
                    .with_id(("edit", k), |window| {
                        let row = self.edit(r, &got, busy, &l, window, cx);
                        div().id(("edit", k)).w_full().child(row)
                    })
                    .into_any_element(),
            )
        }
        let some = !rows.is_empty();
        let (gits, films) = {
            let desk = &self.to.host.read(cx).desk;
            (desk.gits, desk.films)
        };
        let page = (some && (gits || films)).then(|| {
            let d = row().px(u(18.)).pb(u(16.)).gap(u(6.)).flex_wrap();
            d.when(films, |d| {
                d.child(
                    btn("film")
                        .icon("movie", 16.)
                        .text("step by step")
                        .about("how it was made, and back to any moment")
                        .on_click(self.to.page(|p, w, cx| p.command("film", "", w, cx))),
                )
            })
            .when(gits, |d| {
                d.child(
                    btn("page")
                        .icon("git-branch", 15.)
                        .text("line by line")
                        .about("all that has changed, and a commit")
                        .on_click(self.to.page(|p, w, cx| p.command("git", "", w, cx))),
                )
            })
        });
        let all = self.picked.len() == can.len();
        let n = self.picked.len();
        let acts = (!can.is_empty()).then(|| {
            row()
                .h(u(54.))
                .px(u(14.))
                .gap(u(6.))
                .child(
                    btn("all")
                        .text(if all { "none" } else { "all of them" })
                        .on_click(cx.listener(move |c, _, _, cx| {
                            c.picked = if all { vec![] } else { can.clone() };
                            c.forget(false, cx)
                        })),
                )
                .child(if ready {
                    btn("take")
                        .selected(true)
                        .icon("arrow-back-up", 15.)
                        .text(format!("take back {n}"))
                        .enabled(!busy)
                        .on_click(cx.listener(|c, _, _, cx| {
                            c.undo(false, cx);
                            c.picked.clear();
                            cx.notify()
                        }))
                } else {
                    btn("see")
                        .text("see what would come back")
                        .enabled(n > 0)
                        .on_click(cx.listener(|c, _, _, cx| c.undo(true, cx)))
                })
        });
        col()
            .w_full()
            .child(set("in this chat").row(sum).rows(page))
            .children(error.map(|e| quiet(e, &l).px(u(6.)).pb(u(10.)).text_color(l.danger)))
            .when(some, |d| {
                d.child(
                    set("edits, the newest first")
                        .index(1)
                        .rows(rows)
                        .rows(acts),
                )
                .when(busy, |d| {
                    let text = "wait for the current answer to take something back";
                    d.child(quiet(text, &l).px(u(6.)))
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn an_edit_says_where_it_was_and_what_became_of_it() {
        let r = Edit {
            path: "src/page/head.rs".into(),
            added: 12,
            removed: 3,
            at: time::now(),
            ..Default::default()
        };
        let d = detail(&r, "conflict");
        assert!(d.starts_with("+12 −3 · changed since then · today, "));
        assert!(d.ends_with(" · src/page"));
        assert!(!detail(&r, "applied").contains("changed"));
        // what a command has done is to be found at the command
        let of = |by: &str| {
            let r = Edit {
                step: "s".into(),
                by: by.into(),
                ..Default::default()
            };
            (step_of(&r).map(|s| s.to_string()), detail(&r, "applied"))
        };
        assert_eq!(of("").0.as_deref(), Some("s"));
        assert_eq!(of("a1b2").0.as_deref(), Some("a1b2"));
        assert!(of("a1b2").1.contains(" · a command · "));
        assert!(of("back:s").0.is_none() && of("back:s").1.contains("you went back"));
    }
}
