//! Local servers that bring tools of their own (mcp). Every call of one waits for a yes.
use std::collections::HashSet;

use argonaut_client::{
    protocol::{Command, ServerAct, ServerLook, Text, ToolServer},
    words::split,
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};
use serde_json::json;

use super::parts::line;
use crate::hands::Hands;

pub struct Servers {
    to: Hands,
    opened: Option<Text>,
    /// one is started to see what it has
    looks: bool,
    /// the last look that was seen
    seen: Text,
    /// tools that are left out
    out: HashSet<Text>,
    adds: bool,
    name: Entity<Area>,
    command: Entity<Area>,
    env: Entity<Area>,
    _subs: Vec<Subscription>,
}
impl Servers {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut area = |hint: &'static str| cx.new(|cx| Area::new(window, cx).line().hinted(hint));
        let name = area("short name, small letters");
        let command = area("the command that starts it");
        let env = area("variables it may see, by name");
        let mut subs = vec![cx.observe(&to.host, |s, _, cx| s.follow(cx))];
        for (a, next) in [
            (&name, Some(&command)),
            (&command, Some(&env)),
            (&env, None),
        ] {
            let next = next.cloned();
            subs.push(cx.subscribe_in(a, window, move |s, _, e, window, cx| {
                match (e, &next) {
                    (AreaEvent::Submit, Some(n)) => window.focus(&n.focus_handle(cx), cx),
                    (AreaEvent::Submit, None) => s.save(cx),
                    (AreaEvent::Escape, _) => {
                        s.adds = false;
                        window.blur(cx)
                    }
                    (AreaEvent::Turn(by), _) if *by > 0 => window.focus_next(cx),
                    (AreaEvent::Turn(_), _) => window.focus_prev(cx),
                    _ => {}
                }
                cx.notify()
            }))
        }
        let s = Self {
            to,
            opened: None,
            looks: false,
            seen: "".into(),
            out: HashSet::new(),
            adds: false,
            name,
            command,
            env,
            _subs: subs,
        };
        s.tell(ServerAct::Tell {}, cx);
        s
    }
    fn tell(&self, act: ServerAct, cx: &mut App) {
        self.to.say(cx, |chat| Command::Mcp { chat, act })
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        let look = self.to.talk(cx).and_then(|t| t.known.look.clone());
        // another look: nothing is left out of it yet
        let now = look.map_or("".into(), |l| {
            Text::from(format!("{} {} {}", l.id, l.seal, l.error))
        });
        if now != self.seen {
            self.seen = now;
            self.looks = false;
            self.out.clear()
        }
        cx.notify()
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let argv = split(self.command.read(cx).text());
        let name = self.name.read(cx).text().trim().to_owned();
        if argv.is_empty() || name.is_empty() {
            return;
        }
        let env = split(self.env.read(cx).text());
        let server = json!({"id": name, "argv": argv, "env": env});
        self.tell(ServerAct::Save { server }, cx);
        for a in [&self.name, &self.command, &self.env] {
            a.clone().update(cx, |a, cx| a.set("", cx))
        }
        self.adds = false;
        cx.notify()
    }
    fn flip(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.opened = (self.opened.as_ref() != Some(id)).then(|| id.clone());
        cx.notify()
    }
    fn one(&self, s: &ToolServer, look: Option<&ServerLook>, cx: &mut Context<Self>) -> Fold {
        let look = look.filter(|l| l.id == s.id);
        let error = look.map_or("", |l| &l.error);
        let found = look.map(ServerLook::read);
        let tools = found.as_deref().unwrap_or(&s.tools);
        let detail = match () {
            _ if !error.is_empty() => error.to_owned(),
            _ if s.active => match s.tools.len().saturating_sub(s.off.len()) {
                1 => "on · 1 tool".into(),
                n => format!("on · {n} tools"),
            },
            _ => "off, look at its tools first".into(),
        };
        let mut words = format!("$ {}", s.argv.join(" "));
        if !s.env.is_empty() {
            words += &format!("\ngets {}", s.env.join(", "))
        }
        for (i, t) in tools.iter().enumerate() {
            let gap = if i == 0 { "\n" } else { "" };
            words += &format!("{gap}\n{}\n  {}", t.name, t.description)
        }
        let id = s.id.clone();
        let mut acts = vec![];
        if !s.active {
            for (i, t) in found.iter().flatten().enumerate() {
                let gone = self.out.contains(&t.name);
                let name = t.name.clone();
                acts.push(
                    btn(("tool", i))
                        .icon(if gone { "minus" } else { "check" }, 13.)
                        .text(t.name.to_string())
                        .verbatim()
                        .base(if gone {
                            transparent_black()
                        } else {
                            argonaut_ui::look(cx).control
                        })
                        .about(format!(
                            "{}, {}",
                            t.name,
                            if gone { "left out" } else { "allowed" }
                        ))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.out.remove(&name) {
                                s.out.insert(name.clone());
                            }
                            cx.notify()
                        })),
                )
            }
            let id = id.clone();
            acts.push(
                btn("look")
                    .selected(found.is_none())
                    .icon("eye", 14.)
                    .text(if self.looks {
                        "starting it"
                    } else {
                        "look at its tools"
                    })
                    .about("start the program and list its tools")
                    .enabled(!self.looks)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.looks = true;
                        s.seen = "".into();
                        s.tell(ServerAct::Look { id: id.clone() }, cx);
                        cx.notify()
                    })),
            )
        }
        let many = found.as_ref().map_or(0, Vec::len);
        if let Some(l) = look.filter(|_| !s.active && many > 0) {
            let left = many.saturating_sub(self.out.len());
            let (id, seal) = (id.clone(), l.seal.clone());
            let tools = l.tools.clone().unwrap_or_default();
            acts.push(
                btn("allow")
                    .selected(true)
                    .enabled(left > 0)
                    .text(format!("allow {left}"))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let on = ServerAct::On {
                            id: id.clone(),
                            seal: seal.clone(),
                            tools: tools.clone(),
                            off: s.out.iter().cloned().collect(),
                        };
                        s.tell(on, cx)
                    })),
            )
        }
        if s.active {
            let id = id.clone();
            acts.push(btn("off").text("switch it off").on_click(
                cx.listener(move |s, _, _, cx| s.tell(ServerAct::Off { id: id.clone() }, cx)),
            ))
        }
        acts.push({
            let id = id.clone();
            btn("drop").icon("trash", 14.).text("delete").on_click(
                cx.listener(move |s, _, _, cx| s.tell(ServerAct::Drop { id: id.clone() }, cx)),
            )
        });
        fold(
            SharedString::from(format!("tools-{id}")),
            id.to_string(),
            self.opened.as_ref() == Some(&id),
        )
        .icon("plug-connected")
        .detail(detail)
        .danger(!error.is_empty())
        .words(words)
        .acts(acts)
        .on_flip(cx.listener(move |s, _, _, cx| s.flip(&id, cx)))
    }
}
impl Render for Servers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let known = self
            .to
            .talk(cx)
            .map(|t| t.known.clone())
            .unwrap_or_default();
        let got = known.servers.unwrap_or_default();
        let rows: Vec<_> = got
            .rows
            .iter()
            .map(|s| self.one(s, known.look.as_deref(), cx))
            .collect();
        let some = |a: &Entity<Area>| !a.read(cx).text().trim().is_empty();
        let ready = some(&self.name) && some(&self.command);
        let form = col()
            .w_full()
            .gap(u(8.))
            .child(line(&self.name, "", window, cx))
            .child(line(&self.command, "terminal-2", window, cx))
            .child(line(&self.env, "key", window, cx))
            .child(
                row().child(
                    btn("add-server")
                        .selected(true)
                        .text("add it")
                        .enabled(ready)
                        .on_click(cx.listener(|s, _, _, cx| s.save(cx))),
                ),
            );
        let more = entry("add a tool server")
            .icon("plus")
            .detail("a program that runs as you, add only what you trust")
            .opens(
                self.adds,
                cx.listener(|s, _, window, cx| {
                    s.adds = !s.adds;
                    if s.adds {
                        window.focus(&s.name.focus_handle(cx), cx)
                    }
                    cx.notify()
                }),
                form,
            );
        set("tool servers").rows(rows).row(more)
    }
}
