//! Chats that were held with Claude Code or Codex on this computer. One that is pressed goes on here at once, and many
//! can be chosen to come together. Theirs stay as they are.
use std::time::Instant;

use argonaut_client::{
    bring::{Bringing, Group},
    protocol::{Foreign, Text},
    words::{bytes, tilde},
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    flow::{self, Flow},
    marks::Kind,
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, palette::folder, side::changes::tick, time};

const ROW: f32 = 58.;
const HEAD: f32 = 52.;
const WIDE: f32 = 980.;
/// How long it is said that all of them are here.
const SAID: f32 = 3200.;
const AGENTS: [(&str, &str); 2] = [("claude", "Claude Code"), ("codex", "Codex")];

enum Item {
    Folder {
        project: Text,
        n: usize,
        ids: Vec<Text>,
    },
    Chat(Foreign),
}
pub struct Bring {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    focus: FocusHandle,
    find: Entity<Area>,
    came: Instant,
    /// `claude`, `codex`, or everybody
    from: &'static str,
    list: Flow<Item>,
    /// what the list was made of
    was: Option<(u64, String, &'static str)>,
    /// the one the keys are for
    at: Text,
    keyed: bool,
    /// when the last of those that were asked for had come
    done: Option<Instant>,
    /// what the bar says: the words, how far it is, and its sign
    told: Option<(String, f32, Kind)>,
    _subs: Vec<Subscription>,
}
impl Focusable for Bring {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
/// `12 of Claude Code, 3 of Codex`
fn sum(b: &Bringing, slim: bool) -> String {
    if b.rows.is_none() {
        return "looking for them…".into();
    }
    let all: Vec<_> = AGENTS
        .iter()
        .map(|(id, name)| (b.of(id), name))
        .filter(|(n, _)| *n > 0)
        .map(|(n, name)| format!("{n} of {name}"))
        .collect();
    match all.is_empty() {
        true => "none of them are on this computer".into(),
        false if slim => all.join(" and "),
        false => format!(
            "{} on this computer. They stay there, and a copy goes on here",
            all.join(" and ")
        ),
    }
}
fn chats(n: usize) -> String {
    match n {
        1 => "1 chat".into(),
        n => format!("{n} chats"),
    }
}

impl Bring {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let hint = "a title, a folder or a branch";
        let find = cx.new(|cx| Area::new(window, cx).line().hinted(hint));
        let focus = find.focus_handle(cx);
        window.focus(&focus, cx);
        host.update(cx, |h, cx| h.tell(Bringing::look(), cx));
        let mut b = Self {
            _subs: vec![
                cx.observe_in(&host, window, |b, _, w, cx| b.follow(w, cx)),
                cx.subscribe(&find, |b, _, e: &AreaEvent, cx| {
                    if matches!(e, AreaEvent::Changed) {
                        b.list.roll.to_top();
                        b.lay(cx)
                    }
                }),
            ],
            host,
            page,
            focus,
            find,
            came: motion::now(),
            from: "",
            list: Flow::new(4., 0.),
            was: None,
            at: Text::default(),
            keyed: false,
            done: None,
            told: None,
        };
        b.lay(cx);
        b
    }
    fn all<'a>(&self, cx: &'a App) -> &'a Bringing {
        &self.host.read(cx).desk.bringing
    }
    fn with(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut Bringing) -> Option<argonaut_client::protocol::Command>,
    ) {
        self.host.update(cx, |h, cx| {
            h.with_desk(cx, |d| {
                if let Some(c) = f(&mut d.bringing) {
                    d.tell(c)
                }
            })
        })
    }
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.all(cx);
        let (opened, over) = (b.opened.is_some(), b.asked > 0 && b.coming.is_empty());
        if opened {
            // it is in front already, and the page goes out of its way
            self.with(cx, |b| {
                b.opened = None;
                None
            });
            let page = self.page.clone();
            window.defer(cx, move |w, cx| {
                page.update(cx, |p, cx| p.uncover(w, cx)).ok();
            });
            return;
        }
        match over {
            true => self.done = self.done.or(Some(motion::now())),
            false => self.done = None,
        }
        self.lay(cx)
    }
    /// What fits the words, by folders.
    fn lay(&mut self, cx: &mut Context<Self>) {
        let typed = self.find.read(cx).text().to_owned();
        let b = self.all(cx);
        let now = Some((b.turn, typed, self.from));
        if now != self.was {
            let groups = b.groups(now.as_ref().map_or("", |n| &n.1), self.from);
            let lines = groups.iter().flat_map(|g| self.lines(g, b)).collect();
            self.list.set(lines);
            self.was = now;
            if self.place().is_none() {
                self.at = self.first()
            }
        }
        cx.notify()
    }
    fn lines(&self, g: &Group, b: &Bringing) -> Vec<flow::Line<Item>> {
        let may = g.rows.iter().filter(|r| r.here.is_empty() && b.may(r));
        let head = flow::Line {
            key: key(("head", &g.project)),
            high: HEAD,
            what: Item::Folder {
                project: g.project.clone(),
                n: g.rows.len(),
                ids: may.map(|r| r.id.clone()).collect(),
            },
        };
        let rows = g.rows.iter().map(|r| flow::Line {
            key: key(("chat", &r.id)),
            high: ROW,
            what: Item::Chat(r.clone()),
        });
        [head].into_iter().chain(rows).collect()
    }
    fn first(&self) -> Text {
        let id = |l: &flow::Line<Item>| match &l.what {
            Item::Chat(c) => Some(c.id.clone()),
            Item::Folder { .. } => None,
        };
        self.list.lines.iter().find_map(id).unwrap_or_default()
    }
    /// Where in the list the one for the keys is.
    fn place(&self) -> Option<usize> {
        let here = |l: &flow::Line<Item>| matches!(&l.what, Item::Chat(c) if c.id == self.at);
        self.list.lines.iter().position(here)
    }
    /// It goes on here. One that is here already is only opened.
    fn take(&self, id: &Text, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.all(cx).rows.iter().flatten().find(|r| r.id == *id);
        let here = row
            .filter(|r| !r.grown)
            .map(|r| r.here.clone())
            .unwrap_or_default();
        if here.is_empty() {
            let id = id.clone();
            return self.with(cx, |b| b.take(vec![id], true));
        }
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| {
                p.uncover(w, cx);
                p.open(&here, cx)
            })
            .ok();
        })
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        match &*e.keystroke.key {
            k @ ("up" | "down") if !m.modified() => {
                let all = &self.list.lines;
                let from = self.place().unwrap_or_default();
                let chat = |i: &usize| matches!(all[*i].what, Item::Chat(_));
                let to = match k {
                    "up" => (0..from).rev().find(chat),
                    _ => (from + 1..all.len()).find(chat),
                };
                if let Some(i) = to
                    && let Item::Chat(c) = &all[i].what
                {
                    self.at = c.id.clone();
                    // the folder over the first one comes along
                    self.list.bring(i.saturating_sub(1), window);
                    self.list.bring(i, window)
                }
                self.keyed = true;
            }
            "enter" if m.secondary(cx) => {
                let id = self.at.clone();
                self.with(cx, |b| {
                    b.flip(&[id]);
                    None
                })
            }
            "enter" => self.take(&self.at.clone(), window, cx),
            "escape" if !self.find.read(cx).text().is_empty() => {
                self.find.update(cx, |f, cx| f.set("", cx));
                self.lay(cx)
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
        cx.notify()
    }

    // ── how it looks ──
    fn head(
        &self,
        project: &Text,
        n: usize,
        ids: &[Text],
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chosen = &self.all(cx).chosen;
        let all = !ids.is_empty() && ids.iter().all(|id| chosen.contains(id));
        let id = ElementId::from("folder");
        let k = own(&id, window);
        let (name, path) = match project.is_empty() {
            true => ("without a folder".to_owned(), String::new()),
            false => (folder(project).to_owned(), tilde(project)),
        };
        let ids = ids.to_vec();
        let can = !ids.is_empty();
        row()
            .size_full()
            .items_end()
            .pb(u(8.))
            .pl(u(14.))
            .pr(u(14.))
            .child(
                lively(div().id(id), k)
                    .role(Role::CheckBox)
                    .aria_label(format!("all of {name}"))
                    .flex()
                    .items_center()
                    .gap(u(12.))
                    .when(can, |d| d.cursor_pointer())
                    .child(tick(k, all, can, l))
                    .child(label(name).text_size(u(15.)).font_weight(FontWeight::BOLD))
                    .when(can, |d| {
                        d.on_click(cx.listener(move |b, _, _, cx| {
                            b.with(cx, |b| {
                                b.flip(&ids);
                                None
                            })
                        }))
                    }),
            )
            .child(
                said(path)
                    .flex_1()
                    .min_w_0()
                    .pl(u(10.))
                    .pb(u(1.5))
                    .text_size(u(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(l.muted),
            )
            .child(
                label(chats(n))
                    .text_size(u(12.))
                    .text_color(l.muted)
                    .pb(u(1.5)),
            )
            .into_any_element()
    }
    fn chat(
        &self,
        c: &Foreign,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let b = self.all(cx);
        let (chosen, comes) = (b.chosen.contains(&c.id), b.coming.contains(&c.id));
        let works = b.coming.first() == Some(&c.id);
        let failed = b.failed.get(&c.id).cloned();
        let (may, here) = (b.may(c), !c.here.is_empty() && !c.grown);
        let keyed = self.keyed && self.at == c.id;
        let mut about = vec![];
        if !c.branch.is_empty() && &*c.branch != "HEAD" {
            about.push(c.branch.to_string())
        }
        about.push(time::ago(c.at));
        about.push(bytes(c.size));
        let about = match &failed {
            Some(why) => why.to_string(),
            None => about.join(" · "),
        };
        let base = match chosen {
            true => look::tint(l.card, l.accent.alpha(0.12)),
            false => l.card,
        };
        let model = if &*c.from == "claude" {
            "model-claude"
        } else {
            "model-openai"
        };
        let (id, flip) = (c.id.clone(), c.id.clone());
        let k = own(&ElementId::from("tick"), window);
        let end = match () {
            _ if works => mark("sign", Kind::Run)
                .size(17.)
                .ink(l.accent)
                .into_any_element(),
            _ if comes => mark("sign", Kind::Wait)
                .size(17.)
                .ink(l.muted)
                .into_any_element(),
            _ if here => pill("is here", l.accent).into_any_element(),
            _ if c.grown => pill("has more by now", l.amber).into_any_element(),
            _ => div().into_any_element(),
        };
        tile(
            "chat",
            Tile::new(base, l.round(16.)),
            window,
            cx,
            |d, hot| {
                d.border(u(if keyed { 2. } else { 1. }))
                    .border_color(match keyed || chosen {
                        true => l.accent.alpha(if keyed { 1. } else { 0.4 }),
                        false => l.line,
                    })
                    .flex()
                    .items_center()
                    .pl(u(13.))
                    .pr(u(14.))
                    .gap(u(12.))
                    .child(
                        div()
                            .id("tick")
                            .p(u(3.))
                            .m(u(-3.))
                            .child(tick(k, chosen, may, l))
                            .when(may, |d| {
                                d.on_click(cx.listener(move |b, _, _, cx| {
                                    cx.stop_propagation();
                                    b.with(cx, |b| {
                                        b.flip(std::slice::from_ref(&flip));
                                        None
                                    })
                                }))
                            }),
                    )
                    .child(badge(model, 30., l.accent, l.control).rounded(u(l.round(10.))))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(said(c.title.to_string()).text_size(u(14.)))
                            .child(
                                said(about)
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if failed.is_some() { l.danger } else { l.muted }),
                            ),
                    )
                    .child(end)
                    .child(icon(
                        "chevron-right",
                        17.,
                        if hot || keyed {
                            l.accent
                        } else {
                            l.muted.alpha(0.5)
                        },
                    ))
            },
        )
        .size_full()
        .on_click(cx.listener(move |b, e: &ClickEvent, w, cx| {
            b.at = id.clone();
            if e.modifiers().secondary(cx) {
                let id = id.clone();
                return b.with(cx, |b| {
                    if may {
                        b.flip(&[id])
                    }
                    None
                });
            }
            b.take(&id, w, cx)
        }))
        .into_any_element()
    }
    /// What was chosen and how far it is, over the end of the list. The second one tells how far it is out.
    fn bar(&mut self, l: &Look, window: &Window, cx: &mut Context<Self>) -> (Option<Div>, f32) {
        let b = self.all(cx);
        let (n, comes, asked, came) = (b.chosen.len(), b.coming.len(), b.asked, b.came);
        let fresh = |at| motion::after(at, 0., SAID, Ease::Linear) < 1.;
        let several = asked > 1 && (comes > 0 || self.done.is_some_and(fresh));
        let told = match () {
            _ if comes > 0 && several => {
                let text = format!("{} of {asked} are here", asked - comes);
                Some((text, 1. - comes as f32 / asked as f32, Kind::Run))
            }
            _ if n > 0 => Some((format!("{} chosen", chats(n)), 0., Kind::Open)),
            _ if !several => None,
            _ if came < asked => Some((format!("{came} of {asked} are here now"), 1., Kind::Fail)),
            _ => Some((format!("{} are here now", chats(came)), 1., Kind::Done)),
        };
        let out = motion::go(
            key((cx.entity_id(), "bar")),
            told.is_some() as u8 as f32,
            320.,
            Ease::Quint,
        );
        // it says the same while it goes
        if let Some(t) = told {
            self.told = Some(t)
        }
        let Some((text, part, sign)) = self.told.clone().filter(|_| out > 0.) else {
            return (None, 0.);
        };
        let part = motion::go(key((cx.entity_id(), "part")), part, 300., Ease::Out);
        let text = swap("text", text, l.fg)
            .size(14.)
            .weight(FontWeight::SEMIBOLD);
        let wide = motion::go(
            key((cx.entity_id(), "wide")),
            text.width(window),
            240.,
            Ease::Out,
        );
        let bar = frost(l)
            .rounded(u(l.round(20.)))
            .overflow_hidden()
            .child(
                row()
                    .h(u(58.))
                    .pl(u(18.))
                    .pr(u(10.))
                    .gap(u(12.))
                    .child(mark("how", sign).size(18.).ink(match sign {
                        Kind::Fail => l.danger,
                        _ => l.accent,
                    }))
                    .child(div().w(u(wide + 2.)).flex_none().child(text))
                    .child(div().w(u(8.)))
                    .when(n > 0 && comes == 0, |d| {
                        d.child(
                            btn("none")
                                .bare()
                                .text("none of them")
                                .on_click(cx.listener(|b, _, _, cx| {
                                    b.with(cx, |b| {
                                        b.chosen.clear();
                                        None
                                    })
                                })),
                        )
                        .child(
                            btn("bring")
                                .selected(true)
                                .icon("download", 16.)
                                .text("bring them here")
                                .on_click(
                                    cx.listener(|b, _, _, cx| b.with(cx, Bringing::take_chosen)),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(u(18.))
                    .right(u(18.))
                    .bottom(u(7.))
                    .h(u(3.))
                    .child(div().h_full().w(relative(part)).rounded_full().bg(l.accent)),
            );
        let bar = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(u(22. - 90. * (1. - out)))
            .opacity(out)
            .flex()
            .justify_center()
            .child(bar.id("how far").occlude());
        (Some(bar), out)
    }
    fn nothing(&self, l: &Look, cx: &App) -> Option<AnyElement> {
        let b = self.all(cx);
        if !self.list.lines.is_empty() {
            return None;
        }
        let (title, more) = match &b.rows {
            None => return Some(div().into_any_element()),
            Some(r) if r.is_empty() => (
                "no chats of other agents here",
                "Claude Code keeps them in ~/.claude, and Codex in ~/.codex",
            ),
            Some(_) => (
                "nothing fits these words",
                "only titles, folders and branches are looked through here",
            ),
        };
        let words = col()
            .w_full()
            .items_center()
            .text_center()
            .gap(u(8.))
            .child(badge("history", 56., l.accent, l.control).rounded(u(l.round(18.))))
            .child(
                label(title)
                    .text_size(u(17.))
                    .font_weight(FontWeight::BOLD)
                    .mt(u(8.)),
            )
            .child(label(more).text_size(u(13.)).text_color(l.muted));
        Some(
            col()
                .size_full()
                .pb(u(80.))
                .justify_center()
                .child(arrive(self.came).from(14.).wrap(words))
                .into_any_element(),
        )
    }
}

impl Render for Bring {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let wide = (crate::frame::room(window).0 - 40.).min(WIDE);
        let slim = wide < 700.;
        let (about, both) = {
            let b = self.all(cx);
            (sum(b, slim), b.of("claude") > 0 && b.of("codex") > 0)
        };
        let me = cx.weak_entity();
        let kinds = both.then(|| {
            seg("from", [("", "all"), AGENTS[0], AGENTS[1]], self.from).on_pick(move |v, _, cx| {
                me.update(cx, |b, cx| {
                    b.from = v;
                    b.list.roll.to_top();
                    b.lay(cx)
                })
                .ok();
            })
        });
        // the list is drawn with what all of this knows
        let mut list = std::mem::replace(&mut self.list, Flow::new(0., 0.));
        let (me, came) = (&*self, self.came);
        let mut i = 0;
        let drawn = list.draw("chats", l.under(l.panel), window, cx, |item, window, cx| {
            let (high, one) = match item {
                Item::Folder { project, n, ids } => {
                    (HEAD, me.head(project, *n, ids, &l, window, cx))
                }
                Item::Chat(c) => (ROW, me.chat(c, &l, window, cx)),
            };
            i += 1;
            arrive(came)
                .index((i + 1).min(16))
                .step(26.)
                .from(18.)
                .wrap(div().w_full().h(u(high)).pr(u(14.)).child(one))
        });
        self.list = list;
        let nothing = self.nothing(&l, cx);
        let (bar, out) = self.bar(&l, window, cx);
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        div()
            .size_full()
            .relative()
            .occlude()
            .key_context("Bring")
            .capture_key_down(cx.listener(Self::key))
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .items_center()
                    .px(u(20.))
                    .pt(u(20. + top))
                    .child(
                        row()
                            .w(u(wide))
                            .flex_none()
                            .mb(u(16.))
                            .gap(u(12.))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(4.))
                                    .child(
                                        label("go on with another agent's chat")
                                            .text_size(u(if slim { 21. } else { 27. }))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        swap("sum", about, l.muted)
                                            .size(13.)
                                            .weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .child(
                                btn("shut")
                                    .square(42.)
                                    .base(l.card)
                                    .icon("x", 20.)
                                    .turns(90.)
                                    .about("back to the chat")
                                    .on_click(cx.listener(|b, _, w, cx| {
                                        let page = b.page.clone();
                                        w.defer(cx, move |w, cx| {
                                            page.update(cx, |p, cx| p.uncover(w, cx)).ok();
                                        })
                                    })),
                            ),
                    )
                    .child(
                        row()
                            .w(u(wide))
                            .flex_none()
                            .mb(u(4.))
                            .gap(u(12.))
                            .pr(u(14.))
                            .child(field(&self.find, "search", window, cx).flex_1())
                            .children(kinds),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w(u(wide))
                            .pb(u(92. * out))
                            .relative()
                            .child(match nothing {
                                Some(n) => n,
                                None => drawn.into_any_element(),
                            }),
                    ),
            )
            .children(bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_client::protocol::Foreign;
    use core::prelude::v1::test;

    #[test]
    fn it_is_said_how_many_there_are() {
        let of = |from: &str| Foreign {
            from: from.into(),
            ..Foreign::default()
        };
        let mut b = Bringing::default();
        assert_eq!(sum(&b, false), "looking for them…");
        b.rows = Some(vec![]);
        assert_eq!(sum(&b, false), "none of them are on this computer");
        b.rows = Some(vec![of("codex"), of("claude"), of("claude")]);
        assert_eq!(sum(&b, true), "2 of Claude Code and 1 of Codex");
        assert!(sum(&b, false).starts_with("2 of Claude Code and 1 of Codex on this computer"));
        assert_eq!((chats(1), chats(2)), ("1 chat".into(), "2 chats".into()));
    }
}
