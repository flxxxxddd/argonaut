//! Named ways to work. What a profile changes is shown before it does.
use argonaut_client::protocol::{self, Command, Limits, Mode, Profile, ProfileChange, Text};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    sets::{set, write},
    *,
};
use gpui::{prelude::*, *};
use serde_json::Value;

use crate::hands::Hands;

pub struct Profiles {
    to: Hands,
    opened: Option<Text>,
    form: Option<Form>,
    whose: Text,
    _sub: Subscription,
}
/// One of them while it is changed.
struct Form {
    row: Profile,
    mode: &'static str,
    compact: &'static str,
    name: Entity<Area>,
    /// steps, minutes and tokens
    limits: [Entity<Area>; 3],
    effort: Entity<Area>,
    tools: Entity<Area>,
    skills: Entity<Area>,
    _hears: Vec<Subscription>,
}
const MODES: [(&str, &str); 4] = [
    ("chat", "chat"),
    ("ask", "ask"),
    ("plan", "plan"),
    ("agent", "agent"),
];
const SHORTER: [(&str, &str); 4] = [
    ("", "as in settings"),
    ("auto", "retell"),
    ("local", "cut"),
    ("manual", "when asked"),
];
/// The word that is in the list, or the first of them.
fn known(all: &[(&'static str, &'static str)], word: &str) -> &'static str {
    all.iter().find(|a| a.0 == word).map_or(all[0].0, |a| a.0)
}
fn sign(mode: Option<Mode>) -> &'static str {
    match mode {
        Some(Mode::Chat) => "message",
        Some(Mode::Ask) => "eye",
        Some(Mode::Plan) => "list-check",
        Some(_) => "wand",
        None => "adjustments",
    }
}
/// A value as one says it.
fn shown(v: &Value) -> String {
    let some = |s: String| if s.is_empty() { "nothing".into() } else { s };
    let plain = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => "no limit".into(),
        v => v.to_string(),
    };
    match v {
        Value::Null => "nothing".into(),
        Value::Array(all) => some(all.iter().map(plain).collect::<Vec<_>>().join(", ")),
        Value::Object(all) => some(
            all.iter()
                .map(|(k, v)| format!("{k} {}", plain(v)))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        v => some(plain(v)),
    }
}
/// What it would do with this chat.
fn preview(will: &ProfileChange, begun: bool) -> String {
    if !begun {
        return "send a message first, then this chat can use it".into();
    }
    if will.done {
        return "in use now".into();
    }
    let mut all: Vec<String> = will
        .rows
        .iter()
        .map(|r| format!("{}: {} → {}", r.what, shown(&r.from), shown(&r.to)))
        .collect();
    all.extend(will.missing.iter().map(|m| format!("cannot be had: {m}")));
    if all.is_empty() {
        return "this chat works like that already".into();
    }
    all.join("\n")
}
fn list(text: &str) -> Vec<Text> {
    text.split([',', ' ', '\n'])
        .filter(|t| !t.is_empty())
        .map(Text::from)
        .collect()
}

impl Form {
    fn new(row: &Profile, window: &mut Window, cx: &mut Context<Profiles>) -> Self {
        let mut hears = vec![];
        let mut area = |hint: &'static str, text: &str| {
            let a = cx.new(|cx| Area::new(window, cx).line().hinted(hint).with(text));
            hears.push(
                cx.subscribe_in(&a, window, |p: &mut Profiles, _, e, window, cx| {
                    match e {
                        AreaEvent::Submit => p.save(cx),
                        AreaEvent::Escape => p.form = None,
                        AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                        AreaEvent::Turn(_) => window.focus_prev(cx),
                        _ => {}
                    }
                    cx.notify()
                }),
            );
            a
        };
        let l = row.limits.clone().unwrap_or_default();
        let number = |n: Option<u64>| n.map_or(String::new(), |n| n.to_string());
        let tools = match row.tools.as_deref() {
            None => String::new(),
            Some([]) => "none".into(),
            Some(all) => all.join(", "),
        };
        Self {
            mode: known(&MODES, row.mode.map_or("agent", Mode::word)),
            compact: known(&SHORTER, &row.compact),
            name: area("name", &row.name),
            limits: [
                area("steps", &number(l.steps)),
                area("minutes", &number(l.minutes)),
                area("tokens", &number(l.tokens)),
            ],
            effort: area("effort, empty keeps it", &row.effort),
            tools: area("tools: read_file, grep, or none", &tools),
            skills: area("skills: qml, rust", &row.skills.join(", ")),
            row: row.clone(),
            _hears: hears,
        }
    }
    /// What is written in it, or why it can not be kept.
    fn read(&self, cx: &App) -> Result<Profile, &'static str> {
        let text = |a: &Entity<Area>| a.read(cx).text().trim().to_owned();
        let name = text(&self.name);
        if name.is_empty() {
            return Err("it needs a name");
        }
        let mut limits = [None; 3];
        for (to, a) in limits.iter_mut().zip(&self.limits) {
            let t = text(a);
            if !t.is_empty() {
                let n = t
                    .parse::<u64>()
                    .ok()
                    .filter(|n| (1..1_000_000_000).contains(n));
                *to = Some(n.ok_or("limits are whole numbers")?)
            }
        }
        let [steps, minutes, tokens] = limits;
        let tools = text(&self.tools);
        Ok(Profile {
            id: self.row.id.clone(),
            name: name.into(),
            mode: Mode::read(self.mode),
            model: self.row.model.clone(),
            effort: text(&self.effort).into(),
            compact: self.compact.into(),
            workers: self.row.workers.clone(),
            limits: Some(Limits {
                steps,
                minutes,
                tokens,
            }),
            tools: match &*tools {
                "" => None,
                "none" => Some(vec![]),
                t => Some(list(t)),
            },
            skills: list(&text(&self.skills)),
            ..Default::default()
        })
    }
    fn draw(
        &self,
        l: &Look,
        window: &Window,
        cx: &mut Context<Profiles>,
    ) -> impl IntoElement + use<> {
        let named = |name: &'static str, it: AnyElement| {
            col()
                .w_full()
                .gap(u(5.))
                .child(label(name).pl(u(4.)).text_size(u(11.)).text_color(l.accent))
                .child(it)
        };
        let line =
            |a: &Entity<Area>, sign: &str| field(a, sign, window, cx).h(u(38.)).rounded(u(12.));
        let limits = row()
            .w_full()
            .gap(u(6.))
            .children(self.limits.iter().map(|a| line(a, "").flex_1()));
        let lines = [
            (&self.effort, "bulb"),
            (&self.tools, "tools"),
            (&self.skills, "book"),
        ]
        .map(|(a, sign)| line(a, sign));
        let name = line(&self.name, "");
        let some = !self.name.read(cx).text().trim().is_empty();
        let set = |f: fn(&mut Form, &'static str)| {
            let me = cx.weak_entity();
            move |v: &'static str, _: &mut Window, cx: &mut App| {
                me.update(cx, |p, cx| {
                    if let Some(form) = &mut p.form {
                        f(form, v)
                    }
                    cx.notify()
                })
                .ok();
            }
        };
        col()
            .w_full()
            .gap(u(10.))
            .child(name)
            .child(named(
                "how it works",
                row()
                    .child(seg("mode", MODES, self.mode).on_pick(set(|f, v| f.mode = v)))
                    .into_any_element(),
            ))
            .child(named(
                "shorten long chats",
                row()
                    .child(seg("compact", SHORTER, self.compact).on_pick(set(|f, v| f.compact = v)))
                    .into_any_element(),
            ))
            .child(named("stops at", limits.into_any_element()))
            .children(lines)
            .child(
                row()
                    .gap(u(6.))
                    .child(
                        btn("save")
                            .text("save")
                            .selected(true)
                            .enabled(some)
                            .on_click(cx.listener(|p, _, _, cx| p.save(cx))),
                    )
                    .child(btn("cancel").bare().text("cancel").on_click(cx.listener(
                        |p, _, _, cx| {
                            p.form = None;
                            cx.notify()
                        },
                    ))),
            )
    }
}

impl Profiles {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            _sub: cx.observe(&to.host, |p, _, cx| {
                let now = p.to.talk(cx).map(|t| t.current.clone()).unwrap_or_default();
                if now != p.whose {
                    p.ask(cx)
                }
                cx.notify()
            }),
            to,
            opened: None,
            form: None,
            whose: "".into(),
        };
        p.ask(cx);
        p
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        self.whose = self
            .to
            .talk(cx)
            .map(|t| t.current.clone())
            .unwrap_or_default();
        (self.opened, self.form) = (None, None);
        let to = self.to.clone();
        cx.defer(move |cx| Self::tell(&to, None, None, false, cx))
    }
    fn tell(to: &Hands, id: Option<Text>, seal: Option<Text>, preview: bool, cx: &mut App) {
        let Some(t) = to.talk(cx) else { return };
        let c = Command::Profiles {
            chat: t.current.clone(),
            model: t.model.clone(),
            id,
            seal,
            preview,
        };
        to.tell(c, cx)
    }
    fn keep(&self, p: &Profile, cx: &mut App) {
        let profile = protocol::profile(p);
        self.to
            .say(cx, |chat| Command::ProfileSave { chat, profile })
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(read) = self.form.as_ref().map(|f| f.read(cx)) else {
            return;
        };
        match read {
            Ok(p) => {
                self.keep(&p, cx);
                self.form = None
            }
            Err(why) => {
                self.to.act(cx, |t, _, now| t.hint(why, now));
            }
        }
        cx.notify()
    }
    fn flip(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.form = None;
        self.opened = (self.opened.as_ref() != Some(id)).then(|| id.clone());
        if self.opened.is_some() {
            Self::tell(&self.to, Some(id.clone()), None, true, cx)
        }
        cx.notify()
    }
    fn one(
        &self,
        p: &Profile,
        will: Option<&ProfileChange>,
        begun: bool,
        busy: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Fold {
        let l = look(cx);
        let steps = p.limits.as_ref().and_then(|l| l.steps);
        let steps = steps.map_or(String::new(), |n| format!("{n} steps"));
        let detail = [
            p.mode.map_or("", Mode::word),
            &p.effort,
            &steps,
            if p.tools.is_some() {
                "only some tools"
            } else {
                ""
            },
            if p.edited { "changed by you" } else { "" },
        ];
        let detail: Vec<&str> = detail.into_iter().filter(|t| !t.is_empty()).collect();
        let will = will.filter(|w| w.id == p.id);
        let id = p.id.clone();
        let one = fold(
            SharedString::from(format!("profile-{id}")),
            p.name.to_string(),
            self.opened.as_ref() == Some(&id),
        )
        .icon(sign(p.mode))
        .detail(detail.join(" · "))
        .on_flip(cx.listener({
            let id = id.clone();
            move |s, _, _, cx| s.flip(&id, cx)
        }));
        if let Some(f) = self.form.as_ref().filter(|f| f.row.id == id) {
            return one.body(f.draw(&l, window, cx));
        }
        let can = begun && !busy && will.is_some_and(|w| !w.done && !w.rows.is_empty());
        let take = {
            let (to, id) = (self.to.clone(), id.clone());
            let seal = will.map(|w| w.seal.clone());
            btn("use")
                .selected(true)
                .text("use it")
                .enabled(can)
                .on_click(move |_, _, cx| {
                    Self::tell(&to, Some(id.clone()), seal.clone(), false, cx)
                })
        };
        let change = {
            let row = p.clone();
            btn("change")
                .icon("pencil", 14.)
                .text("change")
                .on_click(cx.listener(move |s, _, window, cx| {
                    let form = Form::new(&row, window, cx);
                    let focus = form.name.focus_handle(cx);
                    s.form = Some(form);
                    window.focus(&focus, cx);
                    cx.notify()
                }))
        };
        let copy = {
            let mut row = p.clone();
            row.id = "".into();
            let name: String = format!("{} copy", p.name).chars().take(40).collect();
            row.name = name.into();
            btn("copy")
                .icon("copy", 14.)
                .text("a copy")
                .on_click(cx.listener(move |s, _, _, cx| s.keep(&row, cx)))
        };
        let gone = (!p.template).then(|| {
            btn("drop")
                .icon("trash", 14.)
                .text(if p.edited { "as it was" } else { "delete" })
                .on_click(self.to.says(move |chat| Command::ProfileDrop {
                    chat,
                    id: id.clone(),
                }))
        });
        one.words(will.map_or(String::new(), |w| preview(w, begun)))
            .act(take)
            .act(change)
            .act(copy)
            .acts(gone)
    }
    /// How this chat works now, under a name.
    fn own(&self, name: &str, cx: &mut App) {
        let Some(t) = self.to.talk(cx) else { return };
        let mode = match t.mode {
            Mode::Autonomous | Mode::Free => Mode::Agent,
            m => m,
        };
        let sent = t.effort.as_ref().map(|e| e.next.sent.clone());
        let p = Profile {
            name: name.into(),
            mode: Some(mode),
            model: t.model.clone(),
            effort: sent.unwrap_or_default(),
            limits: t.limits.as_ref().and_then(|l| l.own.clone()),
            ..Default::default()
        };
        self.keep(&p, cx)
    }
}
impl Render for Profiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = &self.to.host.read(cx).desk;
        let Some(t) = desk.talk(self.to.id) else {
            return div().into_any_element();
        };
        let (begun, busy) = (!t.current.is_empty(), t.busy(desk));
        let got = t.known.profiles.clone().unwrap_or_default();
        let rows: Vec<_> = got
            .rows
            .iter()
            .map(|p| self.one(p, got.change.as_ref(), begun, busy, window, cx))
            .collect();
        let new = write("new-profile", "keep how this chat works")
            .act("keep")
            .on_done(cx.listener(|s, name: &str, _, cx| s.own(name, cx)));
        div()
            .w_full()
            .child(set("ways to work").index(2).rows(rows).row(new))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use serde_json::json;

    #[test]
    fn a_change_is_told_before_it_is_made() {
        let will: ProfileChange = serde_json::from_value(json!({
            "id": "review", "seal": "1", "missing": ["qml"],
            "rows": [
                {"what": "mode", "from": "agent", "to": "ask"},
                {"what": "limits", "from": null, "to": {"steps": 40, "tokens": null}},
                {"what": "tools", "from": ["bash", "grep"], "to": []},
            ],
        }))
        .unwrap();
        assert_eq!(
            preview(&will, true),
            "mode: agent → ask\nlimits: nothing → steps 40, tokens no limit\ntools: bash, grep → nothing\ncannot be had: qml"
        );
        assert!(preview(&will, false).starts_with("send a message first"));
    }
    #[test]
    fn names_are_taken_apart() {
        assert_eq!(
            list("read_file, grep  edit"),
            ["read_file", "grep", "edit"].map(Text::from)
        );
        assert_eq!(known(&SHORTER, "something new"), "");
    }
}
