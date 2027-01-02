//! The chats by day, with a search in all of what was said.
use std::time::Duration;

use argonaut_client::{
    names,
    protocol::{Command, Row, Text},
    words::one_line,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    flow::{Flow, Line},
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{
    frame::LIGHTS,
    host::Host,
    page::{LIST, Page},
    renew::{News, VERSION, page},
    time,
};

enum What {
    Head(String),
    /// a chat, and the words that were found in it
    Chat(Row, Text),
}
pub struct Chats {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    find: Entity<Area>,
    list: Flow<What>,
    /// what the list was made of
    was: (Vec<Row>, String, bool),
    renaming: Option<(Text, Entity<Area>, Subscription)>,
    /// it waits for a second click
    dropping: Option<Text>,
    ask: Option<Task<()>>,
    calm: Option<Task<()>>,
    /// without its own buttons: the page has them in sight
    pub bare: bool,
    _subs: Vec<Subscription>,
}

/// Those that are held at the top first, then the rest under their days.
fn by_day(rows: &[Row]) -> Vec<What> {
    let mut out = vec![];
    let mut last = String::new();
    let pinned = rows.iter().filter(|c| c.pinned);
    for c in pinned.chain(rows.iter().filter(|c| !c.pinned)) {
        let head = if c.pinned {
            "pinned".into()
        } else {
            time::head(c.updated)
        };
        if head != last {
            out.push(What::Head(head.clone()));
            last = head
        }
        out.push(What::Chat(c.clone(), "".into()))
    }
    out
}

impl Chats {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let find = cx.new(|cx| Area::new(window, cx).line().hinted("find in chats"));
        let renew = host.read(cx).renew.clone();
        let subs = vec![
            cx.subscribe_in(&find, window, |c, _, e, window, cx| {
                c.searches(e, window, cx)
            }),
            cx.observe(&host, |c, _, cx| c.follow(cx)),
            cx.observe(&renew, |_, _, cx| cx.notify()),
        ];
        let mut c = Self {
            host,
            page,
            find,
            list: Flow::new(2., 24.),
            was: (vec![], String::new(), false),
            renaming: None,
            dropping: None,
            ask: None,
            calm: None,
            bare: false,
            _subs: subs,
        };
        c.follow(cx);
        c
    }
    pub fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.find.focus_handle(cx);
        window.focus(&focus, cx);
        self.find.update(cx, |a, cx| a.pick_all(cx))
    }
    fn searches(&mut self, e: &AreaEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            AreaEvent::Changed => {
                let words = self.words(cx);
                self.ask = (!words.is_empty()).then(|| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(140))
                            .await;
                        this.update(cx, |c: &mut Chats, cx| {
                            c.host
                                .update(cx, |h, cx| h.tell(Command::Find { q: words }, cx))
                        })
                        .ok();
                    })
                });
                self.follow(cx)
            }
            AreaEvent::Submit => {
                let first = self.list.lines.iter().find_map(|l| match &l.what {
                    What::Chat(c, _) => Some(c.id.clone()),
                    _ => None,
                });
                if let Some(id) = first {
                    self.open(&id, false, window, cx)
                }
            }
            AreaEvent::Escape if !self.words(cx).is_empty() => {
                self.find.update(cx, |a, cx| a.set("", cx));
                self.ask = None;
                self.follow(cx)
            }
            AreaEvent::Escape => self.home(window, cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => cx.notify(),
        }
    }
    fn words(&self, cx: &App) -> String {
        self.find.read(cx).text().trim().to_owned()
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let words = self.words(cx);
        let desk = &self.host.read(cx).desk;
        let found = desk.found.clone().filter(|f| *f.q == *words);
        let now = (desk.chats.clone(), words, found.is_some());
        if now == self.was {
            return;
        }
        let rows = match (&found, now.1.is_empty()) {
            (_, true) => by_day(&now.0),
            // what was found last stays until there is an answer
            (None, _) => return,
            (Some(f), _) => f
                .hits
                .iter()
                .filter_map(|h| {
                    let c = now.0.iter().find(|c| c.id == h.id)?;
                    Some(What::Chat(c.clone(), h.bit.clone()))
                })
                .collect(),
        };
        self.was = now;
        self.list.set(
            rows.into_iter()
                .map(|what| {
                    let (key, high) = match &what {
                        What::Head(h) => (key(("head", h)), 30.),
                        What::Chat(c, bit) => (key(&c.id), if bit.is_empty() { 40. } else { 52. }),
                    };
                    Line { key, high, what }
                })
                .collect(),
        )
    }

    // ── what can be done with one ──
    fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }
    fn home(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.page(window, cx, |p, w, cx| p.home(w, cx))
    }
    fn open(&self, id: &Text, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.clone();
        self.page(window, cx, move |p, w, cx| {
            if beside && p.another(cx) {
                p.more(&id, w, cx)
            } else {
                p.open(&id, cx);
                p.home(w, cx)
            }
        })
    }
    fn rename(&mut self, c: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let area = cx.new(|cx| Area::new(window, cx).line().with(&c.title));
        let hears = cx.subscribe_in(&area, window, |c, _, e, window, cx| match e {
            AreaEvent::Submit => {
                if let Some((id, area, _)) = c.renaming.take() {
                    let title = area.read(cx).text().trim().to_owned();
                    if !title.is_empty() {
                        c.host
                            .update(cx, |h, cx| h.tell(Command::Rename { chat: id, title }, cx))
                    }
                }
                c.home(window, cx)
            }
            AreaEvent::Escape => {
                c.renaming = None;
                c.home(window, cx)
            }
            AreaEvent::Blur => {
                c.renaming = None;
                cx.notify()
            }
            _ => cx.notify(),
        });
        let focus = area.focus_handle(cx);
        window.focus(&focus, cx);
        area.update(cx, |a, cx| a.pick_all(cx));
        self.renaming = Some((c.id.clone(), area, hears));
        cx.notify()
    }
    /// The first click asks, the second one is meant.
    fn drop_it(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.dropping = Some(id.clone());
        self.calm = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |c, cx| {
                c.dropping = None;
                cx.notify()
            })
            .ok();
        }));
        cx.notify()
    }

    // ── how it looks ──
    fn chat(
        &self,
        c: &Row,
        bit: &str,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        if let Some((_, area, _)) = self.renaming.as_ref().filter(|r| r.0 == c.id) {
            return field(area, "", window, cx)
                .h_full()
                .rounded(u(l.round(14.)))
                .into_any_element();
        }
        let desk = &self.host.read(cx).desk;
        let sure = self.dropping.as_ref() == Some(&c.id);
        let front = desk.front().current == c.id && !sure;
        let done = desk.done.contains(&c.id);
        // the others that stand beside it
        let near = !front && desk.talks.len() > 1 && desk.at(&c.id).is_some();
        let base = match () {
            _ if sure => l.danger.alpha(0.16),
            _ if near => l.accent.alpha(0.14),
            _ => transparent_black(),
        };
        let (ink, quiet_ink) = if front {
            (l.accent_fg, l.accent_fg)
        } else {
            (l.fg, l.muted)
        };
        let id = c.id.clone();
        let me = cx.weak_entity();
        let small = |name: &'static str, sign: &'static str, about: &'static str| {
            btn(name)
                .square(28.)
                .bare()
                .icon(sign, 15.)
                .face(ink)
                .about(about)
        };
        let title = match one_line(&c.title) {
            t if t.is_empty() => "new chat".into(),
            t => t,
        };
        let carried = SharedString::from(title.clone());
        // several have the same name while they answer the same
        let rival = (!c.race.is_empty() && !sure).then(|| {
            let cfg = &desk.config;
            (
                names::brand(cfg.target(&c.model)),
                names::label(cfg, &c.model),
            )
        });
        let who = rival.as_ref().map(|r| r.1.clone());
        let tools = |d: Div| {
            let pick = |f: fn(&mut Chats, &Row, &mut Window, &mut Context<Chats>)| {
                let (me, c) = (me.clone(), c.clone());
                move |_: &ClickEvent, w: &mut Window, cx: &mut App| {
                    me.update(cx, |l, cx| f(l, &c, w, cx)).ok();
                }
            };
            d.when(beside && !front && !near, |d| {
                d.child(
                    small("beside", "layout-columns", "open it beside")
                        .on_click(pick(|l, c, w, cx| l.open(&c.id, true, w, cx))),
                )
            })
            .child(
                small("rename", "pencil", "rename it")
                    .on_click(pick(|l, c, w, cx| l.rename(c, w, cx))),
            )
            .child(
                small(
                    "pin",
                    "pin",
                    if c.pinned {
                        "let it go"
                    } else {
                        "keep it at the top"
                    },
                )
                .turned(if c.pinned { -45. } else { 0. })
                .on_click(pick(|l, c, _, cx| {
                    let pin = Command::Pin {
                        chat: c.id.clone(),
                        on: !c.pinned,
                    };
                    l.host.update(cx, |h, cx| h.tell(pin, cx))
                })),
            )
            .child(
                small("drop", "trash", "delete it")
                    .on_click(pick(|l, c, _, cx| l.drop_it(&c.id, cx))),
            )
        };
        let end = |d: Div, hot: bool| match () {
            _ if sure => {
                let (yes, no) = (me.clone(), me.clone());
                let id = id.clone();
                d.gap(u(4.))
                    .child(
                        btn("yes")
                            .high(28.)
                            .pad(20.)
                            .font(12.)
                            .text("delete")
                            .on_click(move |_, _, cx| {
                                yes.update(cx, |l, cx| {
                                    l.dropping = None;
                                    l.host
                                        .update(cx, |h, cx| h.with_desk(cx, |d| d.delete(&id)))
                                })
                                .ok();
                            }),
                    )
                    .child(btn("no").high(28.).pad(20.).font(12.).text("no").on_click(
                        move |_, _, cx| {
                            no.update(cx, |l, cx| {
                                l.dropping = None;
                                cx.notify()
                            })
                            .ok();
                        },
                    ))
            }
            _ if hot => tools(d),
            _ => d
                .gap(u(8.))
                .pr(u(7.))
                .when_some(who.clone().filter(|_| bit.is_empty()), |d, who| {
                    d.child(
                        said(who)
                            .max_w(u(104.))
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(quiet_ink),
                    )
                })
                // it was last written in on another computer
                .when(!c.from.is_empty() && bit.is_empty(), |d| {
                    d.child(
                        said(c.from.to_string())
                            .max_w(u(84.))
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(quiet_ink),
                    )
                })
                // an answer is on its way there, or it asks for something
                .when(c.asks || c.busy, |d| {
                    let kind = if c.asks { Kind::Wait } else { Kind::Run };
                    let ink = match () {
                        _ if front => l.accent_fg,
                        _ if c.asks => l.danger,
                        _ => l.accent,
                    };
                    d.child(mark("dot", kind).size(15.).ink(ink))
                })
                // it was done while one looked elsewhere
                .when(done && !front && !c.asks && !c.busy, |d| {
                    d.child(div().mr(u(4.)).size(u(8.)).rounded_full().bg(l.accent))
                }),
        };
        let chat = c.clone();
        tile(
            "chat",
            Tile::new(base, l.round(14.)).selected(front),
            window,
            cx,
            |d, hot| {
                d.flex()
                    .items_center()
                    .pl(u(12.))
                    .pr(u(5.))
                    .gap(u(8.))
                    .children(rival.map(|(brand, _)| icon(brand, 16., ink)))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                if sure {
                                    label("delete it?")
                                } else {
                                    said(title)
                                }
                                .text_color(ink),
                            )
                            .when(!bit.is_empty() && !sure, |d| {
                                d.child(
                                    said(bit.to_owned())
                                        .text_size(u(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(quiet_ink),
                                )
                            }),
                    )
                    .child(end(row().flex_none(), hot))
            },
        )
        .size_full()
        .on_click(cx.listener({
            let id = id.clone();
            move |l, e: &ClickEvent, w, cx| {
                if !sure {
                    let aside = e.modifiers().secondary(cx);
                    l.open(&id, aside, w, cx)
                }
            }
        }))
        // it can be carried to its place among the open ones
        .on_mouse_down(MouseButton::Left, {
            let (page, id, title) = (self.page.clone(), c.id.clone(), carried);
            move |e, _, cx| {
                let (title, at) = (title.clone(), e.position);
                page.update(cx, |p, cx| {
                    p.hold_chat(&id, title, at, cx);
                    cx.notify()
                })
                .ok();
            }
        })
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |l, _, w, cx| l.open(&id, true, w, cx)),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |l, _, w, cx| {
                w.prevent_default();
                l.rename(&chat, w, cx)
            }),
        )
        .into_any_element()
    }
}

impl Chats {
    /// Under the chats: a new version has come.
    fn news(&self, l: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let renew = self.host.read(cx).renew.clone();
        let (news, hidden) = {
            let r = renew.read(cx);
            (r.news(), r.hidden)
        };
        let shown = news.is_some() && !hidden && !self.bare;
        let part = motion::rise(key("news"), shown, (420., Ease::Quint), (220., Ease::InOut));
        if part <= 0. {
            return None;
        }
        let (title, text, act) = match news? {
            News::Waits(v) => {
                let act = btn("restart").on_click({
                    let renew = renew.clone();
                    move |_, _, cx| renew.update(cx, |r, cx| r.restart(cx))
                });
                let text = "it starts the next time";
                (
                    format!("{v} is here"),
                    text,
                    act.icon("rotate", 15.).text("restart"),
                )
            }
            News::Here => {
                let act = btn("new").on_click(|_, _, cx| cx.open_url(&page(VERSION)));
                let act = act.icon("sparkles", 15.).text("what is new");
                (format!("this is {VERSION} now"), "it came by itself", act)
            }
        };
        let card = col()
            .w_full()
            .p(u(12.))
            .gap(u(10.))
            .rounded(u(l.round(16.)))
            .bg(l.card)
            .child(
                row()
                    .w_full()
                    .gap(u(10.))
                    .child(icon("rocket", 20., l.accent))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(label(title))
                            .child(quiet(text, l)),
                    )
                    .child(
                        btn("later")
                            .square(28.)
                            .bare()
                            .icon("x", 14.)
                            .about("not now")
                            .on_click(move |_, _, cx| renew.update(cx, |r, cx| r.hide(cx))),
                    ),
            )
            .child(act.high(34.).wide(LIST - 24.));
        let card = div().w_full().pt(u(8.)).child(card);
        Some(unfold("news", part, card).into_any_element())
    }
}
impl Render for Chats {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let beside = !self.host.read(cx).desk.full();
        let searching = !self.was.1.is_empty();
        let brings = self.host.read(cx).desk.brings;
        let nothing = self.list.lines.is_empty() && (searching || self.host.read(cx).met);
        // the list is drawn with what all of this knows
        let mut list = std::mem::replace(&mut self.list, Flow::new(0., 0.));
        let color = l.under(if self.bare { l.float } else { l.panel });
        let me = &*self;
        let drawn = list.draw("chats", color, window, cx, |what, window, cx| match what {
            What::Head(text) => row()
                .size_full()
                .items_end()
                .pl(u(12.))
                .pb(u(4.))
                .child(label(text.clone()).text_size(u(12.)).text_color(l.accent))
                .into_any_element(),
            What::Chat(c, bit) => me.chat(c, bit, beside, window, cx),
        });
        self.list = list;
        let news = self.news(&l, cx);
        // what belongs to all of them: nobody has to know a key for it
        let foot = {
            let small = |name: &'static str, sign: &'static str, about: &'static str| {
                btn(name)
                    .square(40.)
                    .base(l.card)
                    .icon(sign, 18.)
                    .about(about)
            };
            let usage = btn("usage")
                .high(40.)
                .wide(if self.bare { 130. } else { LIST - 3. * 46. })
                .base(l.card)
                .icon("gauge", 18.)
                .text("usage")
                .about("what was used: tokens, money, days")
                .on_click(cx.listener(|c, _, w, cx| {
                    c.page(w, cx, |p, w, cx| p.command("spent", "", w, cx))
                }));
            row()
                .w_full()
                .flex_none()
                .pt(u(10.))
                .gap(u(6.))
                .child(usage)
                .child(
                    small(
                        "bring",
                        "download",
                        "go on with a chat of Claude Code or Codex",
                    )
                    .enabled(brings)
                    .on_click(cx.listener(|c, _, w, cx| {
                        c.page(w, cx, |p, w, cx| p.command("import", "", w, cx))
                    })),
                )
                .child(
                    small("anything", "wand", "find anything and do it").on_click(cx.listener(
                        |c, _, w, cx| {
                            c.page(w, cx, |p, w, cx| {
                                p.does("palette", "", w, cx);
                            })
                        },
                    )),
                )
                .child(
                    small("keys", "keyboard", "every command and key").on_click(cx.listener(
                        |c, _, w, cx| c.page(w, cx, |p, w, cx| p.command("help", "", w, cx)),
                    )),
                )
        };
        let head = (!self.bare).then(|| {
            row()
                .w_full()
                .pl(u(LIGHTS))
                .gap(u(8.))
                .pb(u(10.))
                .child(
                    btn("fresh")
                        .high(40.)
                        // what the two others and the gaps leave of the row
                        .wide(LIST - LIGHTS - 96.)
                        .base(l.card)
                        .icon("plus", 18.)
                        .text("new chat")
                        .on_click(cx.listener(|c, _, w, cx| {
                            c.page(w, cx, |p, w, cx| p.command("new", "", w, cx))
                        })),
                )
                .child(
                    btn("all")
                        .square(40.)
                        .base(l.card)
                        .icon("apps", 18.)
                        .about("all chats at once")
                        .on_click(cx.listener(|c, _, w, cx| {
                            c.page(w, cx, |p, w, cx| p.command("overview", "", w, cx))
                        })),
                )
                .child(
                    btn("shut")
                        .square(40.)
                        .base(l.card)
                        .icon("layout-sidebar", 18.)
                        .about("hide the chats")
                        .on_click(cx.listener(|c, _, w, cx| {
                            c.page(w, cx, |p, w, cx| p.toggle_list(w, cx))
                        })),
                )
        });
        col()
            .size_full()
            .children(head)
            .child(
                field(&self.find, "search", window, cx)
                    .h(u(40.))
                    .flex_none(),
            )
            .child(
                div()
                    .relative()
                    .mt(u(8.))
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(drawn)
                    .when(nothing, |d| {
                        let words = match searching {
                            true => "nothing like that",
                            false => "no chats yet",
                        };
                        d.child(
                            col()
                                .absolute()
                                .top(u(32.))
                                .w_full()
                                .items_center()
                                .gap(u(14.))
                                .child(label(words).text_color(l.muted))
                                .when(!searching && brings, |d| {
                                    d.child(
                                        btn("others")
                                            .icon("download", 15.)
                                            .text("from another agent")
                                            .about("go on with a chat of Claude Code or Codex")
                                            .on_click(cx.listener(|c, _, w, cx| {
                                                c.page(w, cx, |p, w, cx| {
                                                    p.command("import", "", w, cx)
                                                })
                                            })),
                                    )
                                }),
                        )
                    }),
            )
            .children(news)
            .child(foot)
    }
}
