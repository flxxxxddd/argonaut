//! The moments of a chat on one line: an index over what is loaded, the texts stay where they are.
use argonaut_client::{
    Talk,
    protocol::{Kind as Of, Part, Role as Who},
    words::one_line,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    flow::{Flow, Line},
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::{hands::Hands, talk::rows::RowKey, time};

/// What a moment can be: its icon, and what many of them are called.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Was {
    Question,
    Answer,
    Command,
    Edit,
    Decision,
    Error,
    Plan,
    Milestone,
    Compact,
    Branch,
}
impl Was {
    const ALL: [Self; 10] = [
        Self::Question,
        Self::Answer,
        Self::Command,
        Self::Edit,
        Self::Decision,
        Self::Error,
        Self::Plan,
        Self::Milestone,
        Self::Compact,
        Self::Branch,
    ];
    fn face(self) -> (&'static str, &'static str) {
        match self {
            Self::Question => ("user", "questions"),
            Self::Answer => ("sparkles", "answers"),
            Self::Command => ("terminal-2", "steps"),
            Self::Edit => ("pencil", "edits"),
            Self::Decision => ("message", "decisions"),
            Self::Error => ("alert-triangle", "errors"),
            Self::Plan => ("list-check", "plans"),
            Self::Milestone => ("check", "milestones"),
            Self::Compact => ("archive", "summaries"),
            Self::Branch => ("route", "branches"),
        }
    }
    fn of(p: &Part) -> Self {
        match &*p.name {
            _ if p.change.is_some() => Self::Edit,
            "propose_plan" => Self::Plan,
            "ask_user" => Self::Decision,
            "todo" => Self::Milestone,
            _ if p.code.is_some_and(|c| c != 0) => Self::Error,
            _ => Self::Command,
        }
    }
}
#[derive(Clone, Debug)]
struct Moment {
    key: RowKey,
    was: Was,
    at: u64,
    text: String,
}
/// The first words, without the marks around them.
fn short(t: &str) -> String {
    let t: String = t
        .chars()
        .take(300)
        .filter(|c| !matches!(c, '*' | '_' | '`' | '#'))
        .collect();
    one_line(&t).chars().take(160).collect()
}
fn step(p: &Part) -> String {
    if let Some(c) = &p.change {
        return c.shown.to_string();
    }
    let args = &p.args;
    let said = args["goal"]
        .as_str()
        .or_else(|| args["items"][0]["text"].as_str())
        .unwrap_or_default();
    let text = [said, &p.why, &p.command, &p.name];
    short(text.into_iter().find(|t| !t.is_empty()).unwrap_or_default())
}
fn moments(t: &Talk) -> Vec<Moment> {
    let mut out = vec![];
    let covered = t.folded.as_ref().map_or(0, |f| f.covered as usize);
    for (n, m) in t.messages.iter().enumerate() {
        let mut add = |i: usize, was: Was, at: u64, text: String| {
            out.push(Moment {
                key: (m.id.clone(), i),
                was,
                at,
                text,
            })
        };
        if t.branch.as_ref().is_some_and(|b| b.message == m.id) {
            add(0, Was::Branch, m.at, "branched here".into())
        }
        if n + 1 == covered {
            let at = t.folded.as_ref().map_or(0, |f| f.at);
            let at = if at > 0 { at } else { m.at };
            add(0, Was::Compact, at, "shortened up to here".into())
        }
        if m.role == Who::User {
            let text = short(&m.text);
            let text = if text.is_empty() {
                "attachment".into()
            } else {
                text
            };
            add(0, Was::Question, m.at, text);
            continue;
        }
        let last = m.parts.len().saturating_sub(1);
        for (i, p) in m.parts.iter().enumerate() {
            let at = if p.at > 0 { p.at } else { m.at };
            match p.kind {
                Of::Tool => add(i, Was::of(p), at, step(p)),
                Of::Text if i == last => add(i, Was::Answer, m.at, short(&p.text)),
                _ => {}
            }
        }
        if !m.error.is_empty() {
            add(last, Was::Error, m.at, short(&m.error))
        }
    }
    out
}

pub struct Timeline {
    to: Hands,
    find: Entity<Area>,
    only: Option<Was>,
    all: Vec<Moment>,
    /// the version of the messages it was made of
    seen: u64,
    list: Flow<Moment>,
    /// the one under the pointer, or that the keys have come to
    at: Option<usize>,
    _subs: [Subscription; 2],
}
impl Focusable for Timeline {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}
impl Timeline {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| Area::new(window, cx).line().hinted("find a moment"));
        let mut t = Self {
            _subs: [
                cx.observe(&to.host, |t, _, cx| t.follow(cx)),
                cx.subscribe_in(&find, window, Self::heard),
            ],
            to,
            find,
            only: None,
            all: vec![],
            seen: u64::MAX,
            list: Flow::new(0., 0.),
            at: None,
        };
        t.follow(cx);
        t
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.to.talk(cx) else { return };
        if t.version != self.seen {
            self.seen = t.version;
            self.all = moments(t);
            self.sift(cx)
        }
    }
    fn sift(&mut self, cx: &mut Context<Self>) {
        let words = self.find.read(cx).text().trim().to_lowercase();
        let fits = |m: &&Moment| {
            self.only.is_none_or(|o| o == m.was)
                && (words.is_empty() || m.text.to_lowercase().contains(&words))
        };
        let lines = self
            .all
            .iter()
            .filter(fits)
            .rev()
            .map(|m| Line {
                key: key((&m.key, m.was)),
                high: if m.was == Was::Question { 50. } else { 34. },
                what: m.clone(),
            })
            .collect();
        self.list.set(lines);
        self.at = self.at.filter(|i| *i < self.list.lines.len());
        cx.notify()
    }
    fn heard(
        &mut self,
        find: &Entity<Area>,
        e: &AreaEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            AreaEvent::Changed => self.sift(cx),
            AreaEvent::Escape if !find.read(cx).text().is_empty() => {
                find.update(cx, |a, cx| a.set("", cx));
                self.sift(cx)
            }
            AreaEvent::Escape => done(&self.to, window, cx),
            AreaEvent::Submit => {
                if let Some(i) = self.at {
                    self.jump(i, window, cx)
                }
            }
            _ => cx.notify(),
        }
    }
    fn jump(&self, i: usize, window: &mut Window, cx: &mut App) {
        if let Some(l) = self.list.lines.get(i) {
            let k = l.what.key.clone();
            self.to.later(window, cx, move |p, w, cx| p.jump(&k, w, cx))
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.list.lines.len().saturating_sub(1);
        let to = match (&*e.keystroke.key, self.at) {
            ("down", None) => 0,
            ("down", Some(i)) => (i + 1).min(last),
            ("up", Some(i)) => i.saturating_sub(1),
            _ => return,
        };
        cx.stop_propagation();
        if !self.list.lines.is_empty() {
            self.at = Some(to);
            self.list.bring(to, window);
            cx.notify()
        }
    }
    fn line(
        &self,
        m: &Moment,
        (i, last): (usize, bool),
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (turn, bad) = (m.was == Was::Question, m.was == Was::Error);
        let here = self.at == Some(i);
        let id = ElementId::from("moment");
        let k = own(&id, window);
        let size = motion::go(
            key((k, "dot")),
            if here { 1.12 } else { 1. },
            260.,
            Ease::Back(3.),
        );
        let dot = if turn { 26. } else { 20. };
        let back = match () {
            _ if turn => l.accent,
            _ if bad => look::tint(l.bg, l.danger.alpha(0.3)),
            _ => look::tint(l.bg, l.fg.alpha(if here { 0.24 } else { 0.12 })),
        };
        let ink = match () {
            _ if turn => l.accent_fg,
            _ if bad => l.danger,
            _ => l.fg,
        };
        let text = match () {
            _ if turn => l.fg,
            _ if bad => l.danger,
            _ => l.muted,
        };
        let high = if turn { 50. } else { 34. };
        lively(div().id(id), k)
            .role(Role::Button)
            .aria_label(m.text.clone())
            .size_full()
            .relative()
            .flex()
            .items_center()
            .pl(u(5.))
            .pr(u(12.))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .left(u(18.))
                    .top(u(if i == 0 { high / 2. } else { 0. }))
                    .bottom(u(if last { high / 2. } else { 0. }))
                    .w(u(1.5))
                    .bg(l.fg.alpha(0.14)),
            )
            .child(
                div().w(u(28.)).flex_none().flex().justify_center().child(
                    div()
                        .size(u(dot * size))
                        .rounded_full()
                        .bg(back)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            m.was.face().0,
                            if turn { 14. } else { 12. } * size,
                            ink,
                        )),
                ),
            )
            .child(
                said(m.text.clone())
                    .flex_1()
                    .ml(u(11.))
                    .mr(u(12.))
                    .text_size(u(if turn { 14. } else { 13. }))
                    .font_weight(if turn {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .text_color(text),
            )
            .child(
                said(time::when(m.at))
                    .flex_none()
                    .text_size(u(11.))
                    .text_color(l.muted.alpha(0.75)),
            )
            .on_mouse_move(cx.listener(move |t, _, _, cx| {
                if t.at != Some(i) {
                    t.at = Some(i);
                    cx.notify()
                }
            }))
            .on_click(cx.listener(move |t, _, window, cx| t.jump(i, window, cx)))
            .into_any_element()
    }
}
impl Render for Timeline {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let me = cx.entity_id();
        let kinds: Vec<Was> = Was::ALL
            .into_iter()
            .filter(|w| self.all.iter().any(|m| m.was == *w))
            .collect();
        let pills: Vec<_> = kinds
            .into_iter()
            .map(|w| {
                let (sign, name) = w.face();
                let on = self.only == Some(w);
                let k = key((me, "kind", w));
                let wide = if on {
                    measure(name, 12., FontWeight::SEMIBOLD, window).ceil() + 42.
                } else {
                    35.
                };
                let wide = motion::go(k, wide, 240., Ease::Out);
                btn(name)
                    .high(32.)
                    .wide(wide)
                    .font(12.)
                    .base(if on { l.card } else { transparent_black() })
                    .icon(sign, 15.)
                    .when(on, |b| b.text(name))
                    .about(name)
                    .selected(on)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        t.only = (!on).then_some(w);
                        t.at = None;
                        t.sift(cx)
                    }))
            })
            .collect();
        let none = self.list.lines.is_empty().then(|| {
            col()
                .absolute()
                .top(u(58.))
                .w_full()
                .items_center()
                .gap(u(10.))
                .child(icon("clock", 26., l.muted))
                .child(
                    label(if self.all.is_empty() {
                        "nothing has happened yet"
                    } else {
                        "nothing like that"
                    })
                    .text_color(l.muted),
                )
        });
        // the list is taken out while its lines ask who they are
        let mut list = std::mem::replace(&mut self.list, Flow::new(0., 0.));
        list.lit = self.at.map(|i| (i, l.card));
        let places: std::collections::HashMap<u64, usize> = list
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| (key((&l.what.key, l.what.was)), i))
            .collect();
        let n = list.lines.len();
        let drawn = list.draw("moments", l.under(l.panel), window, cx, |m, w, cx| {
            let i = places.get(&key((&m.key, m.was))).copied().unwrap_or(n);
            self.line(m, (i, i + 1 >= n), &l, w, cx)
        });
        self.list = list;
        col()
            .size_full()
            .on_key_down(cx.listener(Self::key))
            .child(
                field(&self.find, "search", window, cx)
                    .h(u(40.))
                    .flex_none(),
            )
            .child(
                row()
                    .flex_none()
                    .w_full()
                    .flex_wrap()
                    .my(u(10.))
                    .gap(u(4.))
                    .children(pills),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(drawn)
                    .children(none),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_moment_is_told_in_its_first_words() {
        assert_eq!(
            short("## **Done**\n\nThe `page` works"),
            "Done The page works"
        );
        assert_eq!(short(&"a".repeat(500)).len(), 160);
    }
    #[test]
    fn a_step_is_what_it_did() {
        let part = |json: &str| serde_json::from_str::<Part>(json).unwrap();
        let run = part(r#"{"type":"tool","command":"cargo test","code":0}"#);
        assert_eq!((Was::of(&run), &*step(&run)), (Was::Command, "cargo test"));
        let bad =
            part(r#"{"type":"tool","command":"cargo test","why":"run the tests","code":101}"#);
        assert_eq!((Was::of(&bad), &*step(&bad)), (Was::Error, "run the tests"));
        let plan = part(r#"{"type":"tool","name":"propose_plan","args":{"goal":"a list"}}"#);
        assert_eq!((Was::of(&plan), &*step(&plan)), (Was::Plan, "a list"));
    }
}
