//! The form of a server: its kind, name, address and key.
use std::time::{Duration, Instant};

use argonaut_client::protocol::{Command, Provider, ProviderSet, Text};
use argonaut_ui::{
    area::{Area, AreaEvent},
    *,
};
use gpui::{prelude::*, *};

use super::parts::line;
use crate::hands::Hands;

pub struct Server {
    to: Hands,
    /// the one that is changed, nothing for a new one
    pub id: Option<Text>,
    keyed: bool,
    kind: &'static str,
    name: Entity<Area>,
    url: Entity<Area>,
    key: Entity<Area>,
    /// since when it is looked at
    asked: Option<Instant>,
    patience: Option<Task<()>>,
    _subs: Vec<Subscription>,
}
/// The form is not needed any more.
pub struct Done;
impl EventEmitter<Done> for Server {}
impl Focusable for Server {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        if self.id.is_some() {
            self.url.focus_handle(cx)
        } else {
            self.name.focus_handle(cx)
        }
    }
}
impl Server {
    pub fn new(
        to: Hands,
        p: Option<&Provider>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut area = |f: fn(Area) -> Area, text: &str| {
            let text = text.to_owned();
            cx.new(|cx| f(Area::new(window, cx).line()).with(&text))
        };
        let name = area(|a| a.hinted("name"), p.map_or("", |p| &p.name));
        let url = area(|a| a, p.map_or("", |p| &p.url));
        let key = area(|a| a.secret(), "");
        let mut subs = vec![cx.observe(&to.host, |s, h, cx| {
            if h.read(cx).desk.checked.is_some() {
                s.asked = None
            }
            cx.notify()
        })];
        for (a, next) in [(&name, Some(&url)), (&url, Some(&key)), (&key, None)] {
            let next = next.cloned();
            subs.push(cx.subscribe_in(a, window, move |s, _, e, window, cx| {
                match (e, &next) {
                    (AreaEvent::Submit, Some(n)) => window.focus(&n.focus_handle(cx), cx),
                    (AreaEvent::Submit, None) => s.save(window, cx),
                    (AreaEvent::Escape, _) => cx.emit(Done),
                    (AreaEvent::Turn(by), _) if *by > 0 => window.focus_next(cx),
                    (AreaEvent::Turn(_), _) => window.focus_prev(cx),
                    _ => {}
                }
                cx.notify()
            }))
        }
        Self {
            to,
            id: p.map(|p| p.id.clone()),
            keyed: p.is_some_and(|p| p.keyed),
            kind: match p {
                Some(p) if &*p.kind == "anthropic" => "anthropic",
                _ => "openai",
            },
            name,
            url,
            key,
            asked: None,
            patience: None,
            _subs: subs,
        }
    }
    /// An empty key leaves the one that is there.
    fn told(&self, cx: &App) -> ProviderSet {
        let text = |a: &Entity<Area>| a.read(cx).text().trim().to_owned();
        ProviderSet {
            id: self.id.clone(),
            name: text(&self.name),
            kind: self.kind.into(),
            url: text(&self.url),
            key: Some(text(&self.key)).filter(|k| !k.is_empty()),
        }
    }
    fn ready(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<ProviderSet> {
        let set = self.told(cx);
        if set.url.is_empty() {
            window.focus(&self.url.focus_handle(cx), cx);
            return None;
        }
        Some(set)
    }
    fn save(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(set) = self.ready(window, cx) {
            self.to.tell(Command::Provider(set), cx)
        }
    }
    fn check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(set) = self.ready(window, cx) else {
            return;
        };
        self.asked = Some(Instant::now());
        self.to.act(cx, |_, d, _| {
            d.checked = None;
            d.tell(Command::Check(set))
        });
        self.patience = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(40))
                .await;
            this.update(cx, |s, cx| {
                s.asked = None;
                cx.notify()
            })
            .ok();
        }));
        cx.notify()
    }
}
impl Render for Server {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let hint = match self.kind {
            "anthropic" => "https://api.anthropic.com/v1",
            _ => "https://api.openai.com/v1",
        };
        self.url.update(cx, |a, _| a.hint(hint));
        let hint = if self.keyed {
            "the key is saved, type to replace it"
        } else {
            "api key"
        };
        self.key.update(cx, |a, _| a.hint(hint));
        let some = !self.url.read(cx).text().trim().is_empty();
        let busy = self.asked.is_some();
        let told = self.to.host.read(cx).desk.checked.clone();
        let told = told.filter(|_| !busy).map(|c| {
            quiet(c.text.to_string(), &l).px(u(4.)).text_color(if c.ok {
                l.accent
            } else {
                l.danger
            })
        });
        let me = cx.weak_entity();
        col()
            .w_full()
            .gap(u(8.))
            .child(
                row().child(
                    seg(
                        "kind",
                        [("openai", "openai"), ("anthropic", "anthropic")],
                        self.kind,
                    )
                    .on_pick(move |v, _, cx| {
                        me.update(cx, |s, cx| {
                            s.kind = v;
                            cx.notify()
                        })
                        .ok();
                    }),
                ),
            )
            .child(line(&self.name, "", window, cx))
            .child(line(&self.url, "link", window, cx))
            .child(line(&self.key, "key", window, cx))
            .children(told)
            .child(
                row()
                    .gap(u(6.))
                    .child(
                        btn("save")
                            .text("save")
                            .selected(true)
                            .enabled(some)
                            .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                    )
                    .child(
                        btn("check")
                            .icon("server", 15.)
                            .text(if busy { "checking" } else { "check it" })
                            .enabled(!busy)
                            .on_click(cx.listener(|s, _, w, cx| s.check(w, cx))),
                    )
                    .child(
                        btn("cancel")
                            .bare()
                            .text("cancel")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Done))),
                    ),
            )
    }
}
