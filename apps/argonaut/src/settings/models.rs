//! The servers, their models, and short names for them.
use std::time::{Duration, Instant};

use argonaut_client::{
    Said, names,
    protocol::{Command, Provider, Text},
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    motion,
    sets::{entry, set, write},
    *,
};
use gpui::{prelude::*, *};

use super::{
    parts::{Sure, short, takes, two},
    server::{Done, Server},
};
use crate::{
    hands::Hands,
    models::{Asks, Models, Picked},
    time,
};

pub struct Servers {
    to: Hands,
    /// the server whose form is open, `+` for a new one
    edited: Option<Text>,
    form: Option<(Entity<Server>, Subscription)>,
    /// the server whose models are listed
    shown: Option<Text>,
    list: Entity<Models>,
    /// one is asked for its models
    fetches: Option<(Text, Instant, Task<()>)>,
    /// a short name gets another one
    names: Option<(Text, Entity<Area>, Subscription)>,
    sure: Sure,
    _subs: [Subscription; 3],
}
impl Servers {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = cx.new(|cx| {
            let mut m = Models::new(to.host.clone(), Asks::default(), window, cx);
            m.room = 520.;
            m
        });
        to.tell(Command::Xvii { add: false }, cx);
        to.act(cx, |_, d, _| d.checked = None);
        let mut s = Self {
            _subs: [
                cx.observe(&to.host, |s, _, cx| s.follow(cx)),
                cx.subscribe(&to.host, |s, _, said, cx| {
                    // the models of a new server come at once
                    if let Said::Saved(id) = said {
                        s.edited = None;
                        s.shown = Some(id.clone());
                        s.fetch(id.clone(), cx)
                    }
                }),
                cx.subscribe(&list, |s, _, e, cx| {
                    if let Picked::Model(m) = e {
                        let m = m.clone();
                        s.to.act(cx, |t, d, now| t.pick(&m, d, now));
                    }
                }),
            ],
            to,
            edited: None,
            form: None,
            shown: None,
            list,
            fetches: None,
            names: None,
            sure: Sure::default(),
        };
        s.follow(cx);
        s
    }
    /// The one whose models are looked at.
    fn server(&self, cx: &App) -> Option<Provider> {
        let cfg = &self.to.host.read(cx).desk.config;
        let first = || cfg.route(&cfg.model).and_then(|r| cfg.server(r.0));
        self.shown
            .as_ref()
            .and_then(|id| cfg.server(id))
            .or_else(first)
            .or(cfg.providers.first())
            .cloned()
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        let desk = &self.to.host.read(cx).desk;
        let told = desk.checked.as_ref().map(|c| c.id.clone());
        if self
            .fetches
            .as_ref()
            .is_some_and(|f| told.as_ref() == Some(&f.0))
        {
            self.fetches = None
        }
        let cfg = &desk.config;
        let asks = Asks {
            several: None,
            value: cfg.target(&cfg.model).into(),
            aliases: false,
            only: self.server(cx).map(|p| p.id),
            images: false,
        };
        // it is told about a change by the same one, a moment later
        let list = self.list.clone();
        cx.defer(move |cx| list.update(cx, |l, cx| l.asks(asks, cx)));
        cx.notify()
    }
    fn fetch(&mut self, id: Text, cx: &mut Context<Self>) {
        let patience = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            this.update(cx, |s, cx| {
                s.fetches = None;
                cx.notify()
            })
            .ok();
        });
        self.fetches = Some((id.clone(), motion::now(), patience));
        let to = self.to.clone();
        cx.defer(move |cx| {
            to.act(cx, |_, d, _| {
                d.checked = None;
                d.tell(Command::Fetch { id })
            });
        });
        cx.notify()
    }
    fn edit(&mut self, id: &Text, window: &mut Window, cx: &mut Context<Self>) {
        self.to.act(cx, |_, d, _| d.checked = None);
        cx.notify();
        if self.edited.as_ref() == Some(id) {
            self.edited = None;
            return;
        }
        let p = self.to.host.read(cx).desk.config.server(id).cloned();
        if p.is_some() {
            self.shown = Some(id.clone())
        }
        let form = cx.new(|cx| Server::new(self.to.clone(), p.as_ref(), window, cx));
        let hears = cx.subscribe(&form, |s, _, _: &Done, cx| {
            s.edited = None;
            cx.notify()
        });
        window.focus(&form.focus_handle(cx), cx);
        self.edited = Some(id.clone());
        self.form = Some((form, hears));
        self.follow(cx)
    }
    /// The form, also while it goes.
    fn form_of(&self, id: Option<&Text>, cx: &App) -> Option<Entity<Server>> {
        let form = &self.form.as_ref()?.0;
        (form.read(cx).id.as_ref() == id).then(|| form.clone())
    }
    fn one(
        &self,
        p: &Provider,
        several: bool,
        here: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let open = self.edited.as_ref() == Some(&p.id);
        let sure = self.sure.is(&p.id);
        let sign = match &*p.id {
            "xvii" => names::brand(""),
            _ if &*p.kind == "anthropic" => names::brand("anthropic"),
            _ => names::brand(&format!("{} {}", p.name, p.url)),
        };
        let detail = match () {
            _ if !p.off.is_empty() => p.off.to_string(),
            _ if !p.missing.is_empty() => format!("{} is not set for this session", p.missing),
            _ => {
                let many = match p.models.len() {
                    1 => "1 model".into(),
                    n => format!("{n} models"),
                };
                let kind = if &*p.kind == "anthropic" {
                    "anthropic"
                } else {
                    "openai"
                };
                let more = match () {
                    _ if &*p.id == "xvii" => ", by itself",
                    _ if p.keyed => "",
                    _ => ", no key",
                };
                format!("{kind} api, {many}{more}")
            }
        };
        let (a, b, c) = (p.id.clone(), p.id.clone(), p.id.clone());
        entry(p.name.to_string())
            .id(SharedString::from(format!("server-{}", p.id)))
            .verbatim()
            .icon(sign)
            .detail(detail)
            .when(several, |r| {
                r.end(
                    btn("models")
                        .text("models")
                        .selected(here)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.shown = Some(a.clone());
                            s.follow(cx)
                        })),
                )
            })
            .end(
                btn("change")
                    .wide(32.)
                    .icon("pencil", 15.)
                    .about(format!("change {}", p.name))
                    .selected(open)
                    .on_click(cx.listener(move |s, _, w, cx| s.edit(&b, w, cx))),
            )
            .end(
                btn("drop")
                    .when(!sure, |b| b.icon("trash", 15.))
                    .text(if sure { "delete it" } else { "" })
                    .about(format!("delete {}", p.name))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if s.sure.ask(&c, |s| &mut s.sure, cx) {
                            s.to.tell(Command::ProviderDrop { id: c.clone() }, cx)
                        }
                    })),
            )
            .holds(open, div().w_full().children(self.form_of(Some(&p.id), cx)))
    }
    /// A short name gets another name in its place.
    fn rename(&mut self, id: &Text, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name: Text = name.into();
        let area = cx.new(|cx| {
            let mut a = Area::new(window, cx).line().with(&name);
            a.pick_all(cx);
            a
        });
        window.focus(&area.focus_handle(cx), cx);
        let alias = id.clone();
        let hears = cx.subscribe_in(&area, window, move |s, area, e, window, cx| match e {
            AreaEvent::Submit | AreaEvent::Blur => {
                let new = area.read(cx).text().trim().to_owned();
                // it has been done with already when it loses the keyboard
                if s.names.take().is_some() && !new.is_empty() && *new != *name {
                    let c = Command::Alias {
                        id: Some(alias.clone()),
                        name: Some(new.into()),
                        model: None,
                    };
                    s.to.tell(c, cx)
                }
                cx.notify()
            }
            AreaEvent::Escape => {
                s.names = None;
                window.blur(cx);
                cx.notify()
            }
            _ => cx.notify(),
        });
        self.names = Some((id.clone(), area, hears));
        cx.notify()
    }
    fn aliases(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let all = self.to.host.read(cx).desk.config.aliases.clone();
        let mut rows = vec![];
        for a in all {
            let id = a.id.clone();
            let sure = self.sure.is(&format!("name {id}"));
            let own = self.names.as_ref().filter(|n| n.0 == id).map(|n| &n.1);
            let field = own.map(|f| short(f, 190., window, cx));
            let (to, model_of) = (self.to.clone(), id.clone());
            let (b, c, name) = (id.clone(), id.clone(), a.name.clone());
            rows.push(
                takes(
                    SharedString::from(format!("name-{id}")),
                    a.name.to_string(),
                    "pick a model",
                    &a.model,
                    &self.to.host,
                    cx,
                )
                .needed()
                .plain()
                .with(|r| {
                    r.when_some(field, |r, f| r.name(f))
                        .end(
                            btn("rename")
                                .wide(32.)
                                .bare()
                                .icon("pencil", 15.)
                                .about("rename")
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.rename(&b, &name, w, cx)),
                                ),
                        )
                        .end(
                            btn("drop")
                                .bare()
                                .when(!sure, |b| b.icon("trash", 15.))
                                .text(if sure { "sure?" } else { "" })
                                .about("delete")
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if s.sure.ask(&format!("name {c}"), |s| &mut s.sure, cx) {
                                        s.to.tell(Command::AliasDrop { id: c.clone() }, cx)
                                    }
                                })),
                        )
                })
                .on_pick(move |m, _, cx| {
                    let c = Command::Alias {
                        id: Some(model_of.clone()),
                        name: None,
                        model: Some(m),
                    };
                    to.tell(c, cx)
                }),
            )
        }
        let to = self.to.clone();
        set("short names").index(1).rows(rows).row(
            write("new-name", "add a short name, like fast").on_done(move |t, _, cx| {
                let c = Command::Alias {
                    id: None,
                    name: Some(t.into()),
                    model: None,
                };
                to.tell(c, cx)
            }),
        )
    }
    fn shelf(&self, p: &Provider, l: &Look, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let asks = self.fetches.as_ref().filter(|f| f.0 == p.id);
        let detail = match (asks, p.fetched) {
            (Some(_), _) => "asking the server".into(),
            (_, Some(at)) => format!("read {}", time::when(at * 1000)),
            _ => "not read from the server yet".into(),
        };
        let turn = if asks.is_some() && motion::moves() {
            motion::steady();
            360. * motion::round(900.)
        } else {
            0.
        };
        let told = self.to.host.read(cx).desk.checked.clone();
        let told = told
            .filter(|c| c.id == p.id && self.edited.is_none())
            .map(|c| {
                quiet(c.text.to_string(), l)
                    .px(u(18.))
                    .py(u(10.))
                    .text_color(if c.ok { l.accent } else { l.danger })
            });
        let id = p.id.clone();
        set("models")
            .row(
                entry(p.name.to_string())
                    .id("shelf")
                    .verbatim()
                    .detail(detail)
                    .end(
                        btn("fetch")
                            .icon("refresh", 15.)
                            .turned(turn)
                            .text("fetch models")
                            .enabled(self.fetches.is_none())
                            .on_click(cx.listener(move |s, _, _, cx| s.fetch(id.clone(), cx))),
                    ),
            )
            .rows(told)
            .row(div().w_full().p(u(12.)).child(self.list.clone()))
    }
}
impl Render for Servers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let cfg = self.to.host.read(cx).desk.config.clone();
        let here = self.server(cx);
        let several = cfg.providers.len() > 1;
        let servers: Vec<_> = cfg
            .providers
            .iter()
            .map(|p| self.one(p, several, here.as_ref().is_some_and(|h| h.id == p.id), cx))
            .collect();
        // one that was deleted by hand does not come back by itself
        let made = &cfg.xvii;
        let signed = made.off.as_deref() == Some("");
        let xvii = (signed && cfg.server("xvii").is_none()).then(|| {
            entry("xvii ai")
                .icon("sparkles")
                .detail(match () {
                    _ if !made.why.is_empty() => made.why.to_string(),
                    _ if made.dropped => "you are signed in, its key is made for you".into(),
                    _ => "getting it".into(),
                })
                .end({
                    let to = self.to.clone();
                    btn("add")
                        .text("add")
                        .selected(true)
                        .on_click(move |_, _, cx| to.tell(Command::Xvii { add: true }, cx))
                })
        });
        let new = Text::from("+");
        let more = entry("add a server")
            .icon("plus")
            .detail("openai or anthropic compatible")
            .opens(
                self.edited.as_ref() == Some(&new),
                cx.listener(move |s, _, w, cx| s.edit(&new, w, cx)),
                div().w_full().children(self.form_of(None, cx)),
            );
        let left = col()
            .child(set("servers").rows(servers).rows(xvii).row(more))
            .child(self.aliases(window, cx));
        let right = col().children(here.map(|p| {
            col().child(self.shelf(&p, &l, cx)).child(
                quiet(
                    "a click picks the model for new chats, a star puts it on top",
                    &l,
                )
                .px(u(6.))
                .pb(u(14.)),
            )
        }));
        two(window, left, right)
    }
}
