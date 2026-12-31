//! What goes along besides the talk: rules of the project, skills and saved facts.
use std::sync::Arc;

use argonaut_client::protocol::{
    Command, Fact, Instruction, Instructions, Memory, MemoryAct, Skill, Skills, Store, Text,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    sets::{empty, entry, set, write},
    *,
};
use gpui::{prelude::*, *};

use crate::{hands::Hands, time};

pub struct Lore {
    to: Hands,
    /// `instructions`, `skills` or `memory`
    part: &'static str,
    /// a page of the settings: nothing to turn to, and only what belongs to every chat
    alone: bool,
    opened: Option<Text>,
    /// it stays here, the model never sees it
    words: String,
    /// the text of the fact that is open
    edit: Option<(Entity<Area>, Subscription)>,
    whose: Text,
    _sub: Subscription,
}
fn says(state: &str) -> &str {
    match state {
        "new" => "new, not used yet",
        "changed" => "changed since your yes, not used",
        "trusted" => "used",
        "once" => "used in this chat",
        "refused" => "cannot be used",
        s => s,
    }
}
fn kind(state: &str) -> Kind {
    match state {
        "new" | "changed" => Kind::Wait,
        "trusted" | "once" => Kind::Done,
        "ignored" => Kind::Off,
        "refused" => Kind::Fail,
        _ => Kind::Open,
    }
}
fn joined<'a>(all: impl IntoIterator<Item = &'a str>, by: &str) -> String {
    let all: Vec<&str> = all.into_iter().filter(|t| !t.is_empty()).collect();
    all.join(by)
}
/// All the words are somewhere in what it says about itself.
fn fits(s: &Skill, words: &str) -> bool {
    let all = [
        &s.id,
        &s.name,
        &s.description,
        &s.version,
        &s.source,
        &s.path,
    ];
    let all = all.map(|t| t.to_lowercase()).join(" ");
    words.split_whitespace().all(|w| all.contains(w))
}

impl Lore {
    pub fn new(part: &'static str, to: Hands, alone: bool, cx: &mut Context<Self>) -> Self {
        let mut lore = Self {
            _sub: cx.observe(&to.host, |l, _, cx| {
                // a new chat got its name, or another one was opened
                let now = l.to.talk(cx).map(|t| t.current.clone()).unwrap_or_default();
                if now != l.whose {
                    l.ask(cx)
                }
                cx.notify()
            }),
            to,
            part,
            alone,
            opened: None,
            words: String::new(),
            edit: None,
            whose: "".into(),
        };
        lore.ask(cx);
        lore
    }
    /// To another one of the three.
    pub fn turn(&mut self, part: &'static str, cx: &mut Context<Self>) {
        self.part = part;
        self.words.clear();
        (self.opened, self.edit) = (None, None);
        self.ask(cx);
        cx.notify()
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.to.talk(cx).map(|t| t.current.clone()) else {
            return;
        };
        self.whose = chat.clone();
        let c = match self.part {
            "memory" => Command::Memory {
                chat,
                act: MemoryAct::Look {},
            },
            "skills" => Command::Skills {
                chat,
                id: None,
                path: None,
                hash: None,
                choice: None,
            },
            _ => Command::Instructions {
                chat,
                path: None,
                hash: None,
                choice: None,
            },
        };
        // it is asked while something else is told about a change
        let to = self.to.clone();
        cx.defer(move |cx| to.tell(c, cx))
    }
    fn flip(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.edit = None;
        self.opened = (self.opened.as_ref() != Some(id)).then(|| id.clone());
        cx.notify()
    }
    fn is_open(&self, id: &Text) -> bool {
        self.opened.as_ref() == Some(id)
    }
    /// A yes or a no to a text as it is now.
    fn rule(&self, name: &'static str, what: &'static str, path: &Text, hash: &Text) -> Btn {
        let (path, hash) = (path.clone(), hash.clone());
        let skills = self.part == "skills";
        btn(what).text(name).on_click(self.to.says(move |chat| {
            let (path, hash) = (Some(path.clone()), Some(hash.clone()));
            let choice = Some(what.into());
            if skills {
                Command::Skills {
                    chat,
                    id: None,
                    path,
                    hash,
                    choice,
                }
            } else {
                Command::Instructions {
                    chat,
                    path,
                    hash,
                    choice,
                }
            }
        }))
    }

    // ── rules of the project ──
    fn file(&self, f: &Instruction, cx: &mut Context<Self>) -> Fold {
        let is = |all: &[&str]| all.contains(&&*f.state);
        let tokens = match f.tokens {
            0 => String::new(),
            n => format!("about {n} tokens"),
        };
        let mut acts = vec![];
        if !is(&["refused", "trusted"]) {
            acts.push(
                self.rule("always use", "trust", &f.path, &f.hash)
                    .selected(true)
                    .about("use this text until it changes"),
            )
        }
        if is(&["new", "changed", "ignored"]) {
            acts.push(self.rule("in this chat", "once", &f.path, &f.hash))
        }
        if !is(&["ignored", "refused"]) {
            acts.push(self.rule("ignore", "ignore", &f.path, &f.hash))
        }
        if is(&["trusted", "ignored", "once"]) {
            acts.push(self.rule("forget the choice", "forget", &f.path, &f.hash))
        }
        let path = f.path.clone();
        fold(
            SharedString::from(format!("rule-{path}")),
            path.to_string(),
            self.is_open(&path),
        )
        .mark(kind(&f.state))
        .detail(joined([says(&f.state), &f.reason, &tokens], " · "))
        .danger(is(&["refused", "changed"]))
        .words(f.text.to_string())
        .acts(acts)
        .on_flip(cx.listener(move |l, _, _, cx| l.flip(&path, cx)))
    }
    fn rules(&self, got: Option<Arc<Instructions>>, l: &Look, cx: &mut Context<Self>) -> Div {
        let some = got.as_ref().is_some_and(|g| !g.rows.is_empty());
        let project = self.to.talk(cx).is_some_and(|t| !t.project.is_empty());
        let none = (got.is_some() && !some).then(|| {
            empty(
                "note",
                if project {
                    "there is no AGENTS.md in this project"
                } else {
                    "choose the project of this chat first"
                },
                l,
            )
        });
        let rows: Vec<_> = got
            .iter()
            .flat_map(|g| &g.rows)
            .map(|f| self.file(f, cx))
            .collect();
        div()
            .w_full()
            .child(set("rules of the project").rows(rows).rows(none))
    }

    // ── skills ──
    fn skill(&self, s: &Skill, begun: bool, cx: &mut Context<Self>) -> Fold {
        let foreign = &*s.source == "project";
        let open = self.is_open(&s.id);
        let state = if foreign && &*s.state != "trusted" {
            format!("from the project, {}", says(&s.state))
        } else {
            String::new()
        };
        let version = match &*s.version {
            "" => String::new(),
            v => format!("v{v}"),
        };
        let source = if foreign { "" } else { &s.source };
        let choose = |what: &'static str| {
            let id = s.id.clone();
            self.to.says(move |chat| Command::Skills {
                chat,
                id: Some(id.clone()),
                path: None,
                hash: None,
                choice: Some(what.into()),
            })
        };
        let mut acts = vec![];
        if foreign && ["new", "changed", "ignored"].contains(&&*s.state) {
            acts.push(
                self.rule("allow it", "trust", &s.path, &s.hash)
                    .selected(true)
                    .about("allow this text until it changes"),
            )
        }
        if foreign && &*s.state == "trusted" {
            acts.push(self.rule("take the yes back", "forget", &s.path, &s.hash))
        }
        if begun && !self.alone {
            let (word, what) = if s.pinned {
                ("unpin", "unpin")
            } else {
                ("always in this chat", "pin")
            };
            acts.push(
                btn("pin")
                    .icon("pin", 14.)
                    .text(word)
                    .on_click(choose(what)),
            )
        }
        let (to, id) = (self.to.clone(), s.id.clone());
        let turn = move |on: bool, _: &mut Window, cx: &mut App| {
            let id = id.clone();
            to.say(cx, |chat| Command::Skills {
                chat,
                id: Some(id),
                path: None,
                hash: None,
                choice: Some(if on { "on" } else { "off" }.into()),
            })
        };
        let id = s.id.clone();
        let name = if s.pinned {
            format!("{} · pinned", s.name)
        } else {
            s.name.to_string()
        };
        fold(SharedString::from(format!("skill-{id}")), name, open)
            .detail(joined(
                [
                    &*state,
                    &s.conflict,
                    &s.reason,
                    &s.description,
                    &version,
                    source,
                ],
                " · ",
            ))
            .danger(foreign && &*s.state == "changed")
            .words(joined([&*s.path, &*s.text], "\n\n"))
            .switch(s.on, turn)
            .acts(acts)
            .on_flip(cx.listener(move |l, _, _, cx| l.flip(&id, cx)))
    }
    fn skills(&self, got: Option<Arc<Skills>>, l: &Look, cx: &mut Context<Self>) -> Div {
        let begun = !self.whose.is_empty();
        let words = self.words.trim().to_lowercase();
        let rows: Vec<_> = got
            .iter()
            .flat_map(|g| &g.rows)
            .filter(|s| fits(s, &words))
            .map(|s| self.skill(s, begun, cx))
            .collect();
        let none = (got.is_some() && rows.is_empty()).then(|| {
            empty(
                "search",
                if words.is_empty() {
                    "no skills yet"
                } else {
                    "no matching skills"
                },
                l,
            )
        });
        div().w_full().child(
            set("skills, the model reads one when it needs it")
                .row(write("find-skill", "find a skill").on_seek(cx.listener(Self::seek)))
                .rows(rows)
                .rows(none),
        )
    }
    fn seek(&mut self, words: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.words = words.into();
        cx.notify()
    }

    // ── memory ──
    fn change(&self, act: MemoryAct, cx: &mut App) {
        self.to.say(cx, |chat| Command::Memory { chat, act })
    }
    /// The words of the fact can be changed while it is open.
    fn open_fact(
        &mut self,
        scope: &'static str,
        f: &Fact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flip(&f.id, cx);
        if self.opened.is_none() {
            return;
        }
        let area = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("enter saves the change")
                .with(&f.text)
        });
        let (id, was) = (f.id.clone(), f.text.clone());
        let hears = cx.subscribe_in(&area, window, move |l, area, e, _, cx| match e {
            AreaEvent::Submit => {
                let text = area.read(cx).text().trim().to_owned();
                if !text.is_empty() && *text != *was {
                    let act = MemoryAct::Save {
                        scope: scope.into(),
                        text,
                        id: Some(id.clone()),
                    };
                    l.change(act, cx)
                }
            }
            AreaEvent::Escape => l.flip(&id, cx),
            _ => cx.notify(),
        });
        self.edit = Some((area, hears))
    }
    fn fact(&self, scope: &'static str, f: &Fact, window: &Window, cx: &mut Context<Self>) -> Fold {
        let open = self.is_open(&f.id);
        let with = |pinned: Option<bool>, off: Option<bool>, drop: Option<bool>| {
            let id = f.id.clone();
            self.to.says(move |chat| Command::Memory {
                chat,
                act: MemoryAct::Change {
                    scope: scope.into(),
                    id: Some(id.clone()),
                    pinned,
                    off,
                    drop,
                    mode: None,
                },
            })
        };
        let checked = match f.checked {
            0 => String::new(),
            at => time::when(at),
        };
        let goes = match () {
            _ if f.off => "left out",
            _ if f.used => "goes along",
            _ => "did not fit",
        };
        let edit = self
            .edit
            .as_ref()
            .filter(|_| open)
            .map(|(a, _)| field(a, "", window, cx).h(u(38.)).rounded(u(12.)));
        let it = f.clone();
        fold(
            SharedString::from(format!("fact-{scope}-{}", f.id)),
            f.text.to_string(),
            open,
        )
        .detail(joined([if f.pinned { "pinned" } else { "" }, goes], " · "))
        .words(joined([&*f.evidence, &checked], "\n"))
        .when_some(edit, |d, e| d.body(e))
        .act(
            btn("pin")
                .icon("pin", 14.)
                .text(if f.pinned { "unpin" } else { "pin" })
                .on_click(with(Some(!f.pinned), None, None)),
        )
        .act(
            btn("off")
                .text(if f.off { "use it" } else { "leave out" })
                .on_click(with(None, Some(!f.off), None)),
        )
        .act(
            btn("drop")
                .icon("trash", 14.)
                .text("forget")
                .on_click(with(None, None, Some(true))),
        )
        .on_flip(cx.listener(move |l, _, window, cx| l.open_fact(scope, &it, window, cx)))
    }
    fn store(
        &self,
        scope: &'static str,
        s: &Store,
        i: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = self.words.trim().to_lowercase();
        let facts: Vec<_> = s
            .facts
            .iter()
            .filter(|f| f.text.to_lowercase().contains(&words))
            .map(|f| self.fact(scope, f, window, cx))
            .collect();
        let to = self.to.clone();
        let mode = entry("a new fact").id(scope).seg(
            [("auto", "by itself"), ("ask", "asks"), ("off", "off")],
            s.mode.to_string(),
            move |mode, _, cx| {
                to.say(cx, |chat| Command::Memory {
                    chat,
                    act: MemoryAct::Change {
                        scope: scope.into(),
                        id: None,
                        pinned: None,
                        off: None,
                        drop: None,
                        mode: Some(mode.into()),
                    },
                })
            },
        );
        let find = (s.facts.len() > 6)
            .then(|| write(("find", i), "find a fact").on_seek(cx.listener(Self::seek)));
        let hint = if s.facts.is_empty() {
            "nothing yet, write a fact"
        } else {
            "one more fact"
        };
        let more = write(("fact", i), hint).on_done(cx.listener(move |l, text: &str, _, cx| {
            let act = MemoryAct::Save {
                scope: scope.into(),
                text: text.into(),
                id: None,
            };
            l.change(act, cx)
        }));
        set(if scope == "project" {
            "facts of this project"
        } else {
            "facts for every chat"
        })
        .index(i)
        .row(mode)
        .rows(find)
        .rows(facts)
        .row(more)
    }
    fn memory(&self, got: Option<Arc<Memory>>, window: &Window, cx: &mut Context<Self>) -> Div {
        let got = got.unwrap_or_default();
        let own = (!self.alone && !self.whose.is_empty()).then(|| {
            let to = self.to.clone();
            set("this chat").row(
                entry("leave memory out")
                    .detail("nothing goes along, nothing is saved")
                    .switch(got.private, move |on, _, cx| {
                        to.say(cx, |chat| Command::Memory {
                            chat,
                            act: MemoryAct::Private { on },
                        })
                    }),
            )
        });
        let project = got.project.as_ref().filter(|_| !self.alone);
        let global = got.global.clone().unwrap_or_default();
        let facts: Vec<String> = project
            .into_iter()
            .chain(&got.global)
            .flat_map(|s| &s.facts)
            .map(|f| format!("- {}", f.text))
            .collect();
        let first = project.map(|s| self.store("project", s, 1, window, cx).into_any_element());
        let second = self.store("global", &global, 1 + first.is_some() as usize, window, cx);
        let to = self.to.clone();
        div()
            .w_full()
            .children(own)
            .children(first)
            .child(second)
            .when(!facts.is_empty(), |d| {
                d.child(
                    row().child(
                        btn("copy-facts")
                            .bare()
                            .icon("copy", 14.)
                            .text("copy all facts")
                            .on_click(move |_, _, cx| {
                                let all = ClipboardItem::new_string(facts.join("\n"));
                                cx.write_to_clipboard(all);
                                to.act(cx, |t, _, now| t.hint("copied", now));
                            }),
                    ),
                )
            })
    }
}
impl Render for Lore {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let Some(known) = self.to.talk(cx).map(|t| t.known.clone()) else {
            return div().into_any_element();
        };
        let body = match self.part {
            "memory" => self.memory(known.memory, window, cx),
            "skills" => self.skills(known.skills, &l, cx),
            _ => self.rules(known.instructions, &l, cx),
        };
        let parts = (!self.alone).then(|| {
            let to = self.to.clone();
            row().pb(u(10.)).child(
                seg(
                    "parts",
                    [
                        ("instructions", "rules"),
                        ("skills", "skills"),
                        ("memory", "memory"),
                    ],
                    self.part,
                )
                .on_pick(move |v, w, cx| to.later(w, cx, move |p, w, cx| p.show(v, w, cx))),
            )
        });
        // each of the three comes in anew
        col()
            .w_full()
            .children(parts)
            .child(div().id(self.part).w_full().child(body))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_skill_is_found_by_all_the_words() {
        let s = Skill {
            name: "Rust".into(),
            description: "Errors and traits".into(),
            source: "yours".into(),
            ..Default::default()
        };
        assert!(fits(&s, "") && fits(&s, "rust yours") && fits(&s, "traits"));
        assert!(!fits(&s, "rust qml"));
    }
}
