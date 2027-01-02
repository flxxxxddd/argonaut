//! How the agent works, how hard it thinks and who helps it.
use argonaut_client::{
    names,
    protocol::{Command, Fence, FenceSet, Text, WebSet, Workers, WorkersSet},
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    sets::{Entry, entry, set, shown},
    *,
};
use gpui::{prelude::*, *};

use super::parts::{short, takes, two};
use crate::{
    hands::Hands,
    side::{MINUTES, STEPS, TOKENS},
};

/// For whom an effort counts.
const SCOPES: [(&str, &str); 4] = [
    ("global", "every chat"),
    ("model", "this model"),
    ("worker", "helpers"),
    ("service", "titles and quick actions"),
];

pub struct Agent {
    to: Hands,
    folder: Entity<Area>,
    searx: Entity<Area>,
    /// the models of the helpers are looked at
    crew: bool,
    /// the switch that ends all questions was touched, and wants a second click
    sure: bool,
    _subs: [Subscription; 3],
}
impl Agent {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let at = to.host.read(cx).desk.config.agent.web.searx.clone();
        let folder = cx.new(|cx| Area::new(window, cx).line().hinted("~/folder"));
        let searx = cx.new(|cx| Area::new(window, cx).line().hinted("address").with(&at));
        to.act(cx, |t, d, _| {
            d.web = None;
            d.tell(Command::Capabilities {
                chat: t.current.clone(),
                model: t.model.clone(),
            });
            d.tell(Command::Fence(FenceSet::default()))
        });
        Self {
            _subs: [
                cx.observe(&to.host, |_, _, cx| cx.notify()),
                cx.subscribe_in(&folder, window, |a, _, e, w, cx| {
                    a.heard(e, Self::open, w, cx)
                }),
                cx.subscribe_in(&searx, window, |a, _, e, w, cx| {
                    a.heard(e, Self::search, w, cx)
                }),
            ],
            to,
            folder,
            searx,
            crew: false,
            sure: false,
        }
    }
    fn heard(
        &mut self,
        e: &AreaEvent,
        done: fn(&mut Self, &mut Context<Self>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            AreaEvent::Submit => done(self, cx),
            AreaEvent::Escape => window.blur(cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => {}
        }
        cx.notify()
    }
    /// One more folder that commands may look into.
    fn open(&mut self, cx: &mut Context<Self>) {
        let path = self.folder.read(cx).text().trim().to_owned();
        if !path.is_empty() {
            self.folder.update(cx, |a, cx| a.set("", cx));
            let open = Some(path);
            self.to.tell(
                Command::Fence(FenceSet {
                    open,
                    ..Default::default()
                }),
                cx,
            )
        }
    }
    fn search(&mut self, cx: &mut Context<Self>) {
        let at = self.searx.read(cx).text().trim().to_owned();
        self.to.act(cx, |_, d, _| {
            d.web = None;
            d.tell(Command::Web(WebSet {
                check: !at.is_empty(),
                searx: Some(at),
                ..Default::default()
            }))
        });
    }
    /// What a row does with what was picked.
    fn does<T: 'static>(
        &self,
        f: impl Fn(T) -> Command + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        let to = self.to.clone();
        move |v, _, cx| to.tell(f(v), cx)
    }
    fn crews<T: 'static>(
        &self,
        f: impl Fn(T) -> WorkersSet + 'static,
    ) -> impl Fn(T, &mut Window, &mut App) + 'static {
        self.does(move |v| Command::Workers {
            chat: None,
            set: f(v),
        })
    }
    fn fences(
        &self,
        f: impl Fn(bool) -> FenceSet + 'static,
    ) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        self.does(move |on| Command::Fence(f(on)))
    }

    fn chat(&self, cx: &App) -> impl IntoElement + use<> {
        let host = self.to.host.read(cx);
        let desk = &host.desk;
        let teller = desk
            .talk(self.to.id)
            .map_or(String::new(), |t| t.teller(desk));
        let ahead = desk.talk(self.to.id).is_some_and(|t| t.tells_ahead(desk));
        let mode = desk.compact_mode.clone();
        let long = to_mode(&self.to);
        let own = self.to.host.clone();
        set("in a chat")
            .row(
                entry("tab turns plan mode on")
                    .icon("list-check")
                    .detail("while you write")
                    .switch(host.prefs().tab_plan, move |on, _, cx| {
                        own.update(cx, |h, cx| h.set(cx, |p| p.tab_plan = on))
                    }),
            )
            .row(
                entry("a long chat")
                    .icon("archive")
                    .detail(match &*mode {
                        "local" => "at 80%, here and free",
                        "manual" => "until nothing fits any more",
                        _ if ahead => "ahead of time and in pieces, paid like a question",
                        _ => "at 80%, paid like a question",
                    })
                    .choice(
                        [
                            ("auto", format!("is retold by {teller}")),
                            ("local", "is cut to notes".into()),
                            ("manual", "stays as it is".into()),
                        ],
                        mode.to_string(),
                        long,
                    ),
            )
            .row(
                entry("say when an answer is ready")
                    .icon("bell")
                    .detail("for a chat you do not look at, without its text")
                    .switch(
                        desk.config.agent.notify != Some(false),
                        self.does(|on| Command::Notify { on }),
                    ),
            )
    }
    /// What is new and sharp.
    fn sharp(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = look(cx);
        let agent = self.to.host.read(cx).desk.config.agent.clone();
        let (skip, sure) = (agent.skip, self.sure && !agent.skip);
        let set_skip = |on: bool| Command::Access {
            skip: Some(on),
            follow: None,
        };
        let flips = cx.listener(move |a, on: &bool, _, cx| {
            a.sure = *on;
            if !*on {
                a.to.tell(set_skip(false), cx)
            }
            cx.notify()
        });
        let ask = row()
            .w_full()
            .px(u(18.))
            .pb(u(14.))
            .gap(u(8.))
            .child(
                quiet("commands reach all of your files and services then", &l)
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                btn("leave")
                    .text("leave it")
                    .bare()
                    .on_click(cx.listener(|a, _, _, cx| {
                        a.sure = false;
                        cx.notify()
                    })),
            )
            .child(
                btn("sure")
                    .icon("shield-off", 15.)
                    .text("turn it on")
                    .base(l.danger.alpha(0.18))
                    .face(l.danger)
                    .on_click(cx.listener(move |a, _, _, cx| {
                        a.sure = false;
                        a.to.tell(set_skip(true), cx);
                        cx.notify()
                    })),
            );
        let ask = shown("sure", sure, ask, window);
        let follow = match &*agent.follow {
            v @ ("auto" | "off") => v,
            _ if skip => "auto",
            _ => "ask",
        };
        let to = self.to.clone();
        set("experimental")
            .index(3)
            .row(
                col()
                    .w_full()
                    .child(
                        entry("dangerously skip permissions")
                            .icon(if skip { "shield-off" } else { "shield" })
                            .danger(skip)
                            .detail(if skip {
                                "nothing is asked in any chat, also outside the fence"
                            } else {
                                "no chat asks anything, also outside the fence"
                            })
                            .switch(skip || sure, move |on, w, cx| flips(&on, w, cx)),
                    )
                    .children(ask),
            )
            .row(
                entry("the project goes along with the work")
                    .icon("folder")
                    .detail("when it goes on in another folder")
                    .choice(
                        [
                            ("ask", "after a click"),
                            ("auto", "by itself"),
                            ("off", "never"),
                        ],
                        follow.to_owned(),
                        move |v, _, cx| {
                            let follow = Some(v.into());
                            to.tell(Command::Access { skip: None, follow }, cx)
                        },
                    ),
            )
    }
    fn fence(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let desk = &self.to.host.read(cx).desk;
        let (now, f) = (desk.fence.clone(), desk.config.agent.fence.clone());
        let on = f.on != Some(false);
        let more = self.folders(&f, &now.error, window, cx);
        let more = shown("behind-it", on, more, window);
        set("commands of a project")
            .index(1)
            .row(
                entry("stay behind a fence")
                    .icon(if now.missing.is_empty() {
                        "shield"
                    } else {
                        "shield-off"
                    })
                    .detail(if now.missing.is_empty() {
                        "only the project is theirs. each step outside asks you".into()
                    } else {
                        format!("not here: {}", now.missing)
                    })
                    .switch(
                        on,
                        self.fences(|on| FenceSet {
                            on: Some(on),
                            ..Default::default()
                        }),
                    ),
            )
            .rows(more)
    }
    fn folders(
        &self,
        f: &Fence,
        error: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = look(cx);
        let also = f.also.iter().enumerate().map(|(i, o)| {
            let name = o.path.rsplit('/').next().unwrap_or_default().to_owned();
            let (path, write) = (o.path.clone(), o.write);
            let turn = self.to.says(move |_| {
                Command::Fence(FenceSet {
                    open: Some(path.to_string()),
                    write: Some(!write),
                    ..Default::default()
                })
            });
            let path = o.path.clone();
            let shut = self.to.says(move |_| {
                Command::Fence(FenceSet {
                    close: Some(path.clone()),
                    ..Default::default()
                })
            });
            entry(name)
                .id(("folder", i))
                .verbatim()
                .detail(o.path.to_string())
                .detail_verbatim()
                .end(
                    btn("write")
                        .icon(if write { "pencil" } else { "eye" }, 15.)
                        .text(if write { "to change" } else { "to read" })
                        .about(if write {
                            "let commands only read it"
                        } else {
                            "let commands change it too"
                        })
                        .on_click(turn),
                )
                .end(btn("shut").icon("x", 15.).about("close it").on_click(shut))
        });
        let some = !self.folder.read(cx).text().trim().is_empty();
        let rows: Vec<AnyElement> = std::iter::once(
            entry("may use the network")
                .detail("to fetch packages, for example")
                .switch(
                    f.net != Some(false),
                    self.fences(|on| FenceSet {
                        net: Some(on),
                        ..Default::default()
                    }),
                )
                .into_any_element(),
        )
        .chain(also.map(|r| r.into_any_element()))
        .chain([entry("one more folder")
            .detail(if error.is_empty() {
                "that they may look into".to_owned()
            } else {
                error.to_owned()
            })
            .danger(!error.is_empty())
            .end(short(&self.folder, 170., window, cx))
            .end(
                btn("open")
                    .icon("plus", 15.)
                    .about("open it")
                    .enabled(some)
                    .on_click(cx.listener(|a, _, _, cx| a.open(cx))),
            )
            .into_any_element()])
        .collect();
        lines(rows, &l)
    }
    fn limits(&self, cx: &App) -> impl IntoElement + use<> {
        let now = self.to.host.read(cx).desk.config.agent.limits.clone();
        let tell = |what: &'static str| {
            self.does(move |v: Option<u64>| {
                let only = |name| (what == name).then_some(v);
                Command::Limits {
                    chat: None,
                    steps: only("steps"),
                    minutes: only("minutes"),
                    tokens: only("tokens"),
                    reset: false,
                }
            })
        };
        set("a run stops at")
            .index(2)
            .row(
                entry("steps")
                    .detail("commands and edits")
                    .count(now.steps, STEPS, tell("steps")),
            )
            .row(
                entry("minutes")
                    .detail("of work, not of waiting for you")
                    .count(now.minutes, MINUTES, tell("minutes")),
            )
            .row(entry("tokens").detail("read and written").count(
                now.tokens,
                TOKENS,
                tell("tokens"),
            ))
    }
    fn effort(&self, cx: &App) -> impl IntoElement + use<> {
        let desk = &self.to.host.read(cx).desk;
        let t = desk.talk(self.to.id);
        let known = t.and_then(|t| t.effort.clone());
        let model = t.map_or("".into(), |t| t.model.clone());
        let e = known.as_deref().cloned().unwrap_or_default();
        let values = &e.record.values;
        let about = if values.is_empty() {
            "the server does not name its levels".into()
        } else {
            let old = if e.record.stale { ", an old list" } else { "" };
            format!("{}{old}", values.join(", "))
        };
        let name = if e.route.is_empty() {
            "no model".into()
        } else {
            names::model(&desk.config, &e.route)
        };
        let server = desk.config.route(&model).map(|r| Text::from(r.0));
        let ask = server.map(|id| {
            btn("ask")
                .icon("refresh", 15.)
                .text("ask it")
                .on_click(self.to.says(move |_| Command::Fetch { id: id.clone() }))
        });
        let rows = SCOPES.map(|(scope, title)| {
            let saved = match scope {
                "global" => e.saved.global.clone(),
                "model" => e.saved.model.clone(),
                role => e.saved.roles.get(role).cloned().unwrap_or_default(),
            };
            let global = scope == "global";
            let mut choices: Vec<(String, String)> = vec![];
            if !global {
                choices.push(("inherit".into(), "as above".into()))
            }
            choices.push(("default".into(), "server default".into()));
            choices.push(("auto".into(), "auto".into()));
            choices.extend(values.iter().map(|v| (v.to_string(), v.to_string())));
            let value = match &*saved {
                "" | "inherit" if global => "default",
                "" => "inherit",
                v => v,
            }
            .to_owned();
            let fits = choices.iter().any(|c| c.0 == value);
            let to = self.to.clone();
            entry(title)
                .detail(if fits {
                    ""
                } else {
                    "this model does not know it"
                })
                .choice(choices, value, move |v, _, cx| {
                    // nothing of its own is what the word means there
                    let none = v == "inherit" || global && v == "default";
                    let value = (!none).then(|| Text::from(v));
                    let Some(model) = to.talk(cx).map(|t| t.model.clone()) else {
                        return;
                    };
                    to.say(cx, |chat| Command::Effort {
                        chat,
                        model,
                        scope: scope.into(),
                        value,
                    })
                })
        });
        set("how hard it thinks")
            .row(
                entry(name)
                    .id("this-model")
                    .icon("bulb")
                    .verbatim()
                    .detail(about)
                    .detail_verbatim()
                    .when_some(ask, Entry::end),
            )
            .rows(rows)
    }
    fn web(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = look(cx);
        let desk = &self.to.host.read(cx).desk;
        let (web, told) = (desk.config.agent.web.clone(), desk.web.clone());
        let on = web.on != Some(false);
        let own = !web.searx.is_empty();
        let typed = self.searx.read(cx).text().trim().to_owned();
        let who = own.then(|| {
            entry("who searches first")
                .seg(
                    [("auto", "the model"), ("searx", "searxng")],
                    if &*web.search == "searx" {
                        "searx"
                    } else {
                        "auto"
                    },
                    self.does(|v: &'static str| {
                        Command::Web(WebSet {
                            search: Some(v.into()),
                            ..Default::default()
                        })
                    }),
                )
                .into_any_element()
        });
        let at = entry("own searxng")
            .detail(match &told {
                Some(t) => t.text.to_string(),
                None => "when the server of a model does not search".into(),
            })
            .danger(told.as_ref().is_some_and(|t| !t.ok))
            .end(short(&self.searx, 170., window, cx))
            .end(
                btn("keep")
                    .icon("check", 15.)
                    .about("keep and try it")
                    .enabled(own || !typed.is_empty())
                    .on_click(cx.listener(|a, _, _, cx| a.search(cx))),
            )
            .into_any_element();
        let more = lines(who.into_iter().chain([at]).collect(), &l);
        let more = shown("searches", on, more, window);
        set("the web")
            .index(1)
            .row(
                entry("look things up")
                    .icon("world")
                    .detail("search and read pages. it asks before an address of its own")
                    .switch(
                        on,
                        self.does(|on| {
                            Command::Web(WebSet {
                                on: Some(on),
                                ..Default::default()
                            })
                        }),
                    ),
            )
            .rows(more)
    }
    fn helpers(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let l = look(cx);
        let cfg = self.to.host.read(cx).desk.config.clone();
        let w = &cfg.agent.workers;
        let on = w.on != Some(false);
        let many = w.parallel.unwrap_or(2).to_string();
        let starts = {
            let pick = self.crews(|v: Text| WorkersSet {
                mode: Some(v),
                ..Default::default()
            });
            entry("they start").choice(
                [
                    ("auto", "by themselves"),
                    ("ask", "after a yes"),
                    ("off", "when a chat allows it"),
                ],
                if w.mode.is_empty() {
                    "auto".to_owned()
                } else {
                    w.mode.to_string()
                },
                move |v, w, cx| pick(v.into(), w, cx),
            )
        };
        let once = entry("at once").seg(
            [("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")],
            many,
            self.crews(|v: &'static str| WorkersSet {
                parallel: v.parse().ok(),
                ..Default::default()
            }),
        );
        let copy = entry("may edit a copy of the project")
            .detail("asks first, and you take or throw away what they did")
            .switch(
                w.isolate,
                self.crews(|on| WorkersSet {
                    isolate: Some(on),
                    ..Default::default()
                }),
            );
        let model = if w.model.is_empty() {
            "the one of the chat".into()
        } else {
            names::label(&cfg, &w.model)
        };
        let crew = entry("their models and tokens")
            .icon("adjustments")
            .detail(model)
            .opens(
                self.crew,
                cx.listener(|a, _, _, cx| {
                    a.crew = !a.crew;
                    cx.notify()
                }),
                self.crew(w, &l, cx),
            );
        let rows = vec![
            starts.into_any_element(),
            once.into_any_element(),
            copy.into_any_element(),
            crew.into_any_element(),
        ];
        let more = shown("helped", on, lines(rows, &l), window);
        set("helpers")
            .index(2)
            .row(
                entry("look into parts side by side")
                    .icon("stack-2")
                    .detail("they read and report, the answer stays one")
                    .switch(
                        on,
                        self.crews(|on| WorkersSet {
                            on: Some(on),
                            ..Default::default()
                        }),
                    ),
            )
            .rows(more)
    }
    /// Who of them gets which model.
    fn crew(&self, w: &Workers, l: &Look, cx: &App) -> impl IntoElement + use<> {
        let share = {
            let pick = self.crews(|v: Text| WorkersSet {
                share: v.parse().ok(),
                ..Default::default()
            });
            entry("share of the tokens")
                .detail("when a run has a limit")
                .choice(
                    [10, 25, 50, 75, 100].map(|n| (n.to_string(), format!("{n}%"))),
                    w.share.unwrap_or(100).to_string(),
                    move |v, w, cx| pick(v.into(), w, cx),
                )
                .into_any_element()
        };
        let mut rows = vec![share];
        let roles = [
            ("", "all of them", "the one of the chat"),
            ("explore", "who looks around", "the same model"),
            ("review", "who checks", "the same model"),
            ("implement", "who edits", "the same model"),
        ];
        for (role, title, none) in roles {
            if role == "implement" && !w.isolate {
                continue;
            }
            let value = match role {
                "" => w.model.clone(),
                r => w.roles.get(r).cloned().unwrap_or_default(),
            };
            let it = takes(("crew", rows.len()), title, none, &value, &self.to.host, cx).on_pick(
                self.crews(move |m: Text| WorkersSet {
                    model: Some(m),
                    role: Some(role.into()),
                    ..Default::default()
                }),
            );
            rows.push(it.into_any_element())
        }
        div()
            .w_full()
            .rounded(u(l.round(15.)))
            .bg(l.fg.alpha(0.04))
            .overflow_hidden()
            .child(lines(rows, l))
    }
}
fn to_mode(to: &Hands) -> impl Fn(&str, &mut Window, &mut App) + 'static {
    let to = to.clone();
    move |mode, _, cx| {
        let mode = mode.into();
        to.tell(Command::CompactMode { mode }, cx)
    }
}
/// Rows one under another, with a hair between them.
fn lines(rows: Vec<AnyElement>, l: &Look) -> Div {
    let hair = l.line;
    col()
        .w_full()
        .children(rows.into_iter().enumerate().map(move |(i, r)| {
            div().w_full().relative().child(r).when(i > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left(u(18.))
                        .right(u(18.))
                        .h(px(1.))
                        .bg(hair),
                )
            })
        }))
}
impl Render for Agent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = self.to.host.read(cx).desk.typed;
        let left = col().child(self.chat(cx)).when(typed, |d| {
            let fence = self.fence(window, cx);
            let sharp = self.sharp(window, cx);
            d.child(fence).child(self.limits(cx)).child(sharp)
        });
        let right = col().when(typed, |d| {
            let (web, helpers) = (self.web(window, cx), self.helpers(window, cx));
            d.child(self.effort(cx)).child(web).child(helpers)
        });
        two(window, left, right)
    }
}
