//! What several pages of the settings are made of.
use std::{rc::Rc, time::Duration};

use argonaut_client::{names, protocol::Text};
use argonaut_ui::{
    area::{Area, field},
    sets::{Entry, entry},
    *,
};
use gpui::{prelude::*, *};

use crate::{
    host::Host,
    models::{Asks, Models, Picked},
};

/// How wide the window is, in the lengths of `u`.
pub fn wide(window: &Window) -> f32 {
    f32::from(window.viewport_size().width) / f32::from(at(1., window))
}
/// The cards of a page: two columns of them, one in a narrow window.
pub fn two(window: &Window, left: impl IntoElement, right: impl IntoElement) -> Div {
    let half = |it: AnyElement| col().flex_1().min_w_0().child(it);
    if wide(window) - super::WIDE - 44. >= 760. {
        row()
            .w_full()
            .items_start()
            .gap(u(16.))
            .child(half(left.into_any_element()))
            .child(half(right.into_any_element()))
    } else {
        col().w_full().child(left).child(right)
    }
}
/// A field inside a form.
pub fn line(a: &Entity<Area>, sign: &str, window: &Window, cx: &App) -> Div {
    field(a, sign, window, cx).h(u(40.))
}
/// A field at the end of a row.
pub fn short(a: &Entity<Area>, wide: f32, window: &Window, cx: &App) -> Div {
    field(a, "", window, cx)
        .w(u(wide))
        .h(u(36.))
        .px(u(12.))
        .rounded(u(12.))
}

/// A second click within four seconds is a yes.
#[derive(Default)]
pub struct Sure {
    what: String,
    calm: Option<Task<()>>,
}
impl Sure {
    pub fn is(&self, what: &str) -> bool {
        self.what == what && !what.is_empty()
    }
    /// `me` says where it is kept.
    pub fn ask<V: 'static>(
        &mut self,
        what: &str,
        me: fn(&mut V) -> &mut Sure,
        cx: &mut Context<V>,
    ) -> bool {
        cx.notify();
        if self.is(what) {
            self.what.clear();
            return true;
        }
        self.what = what.into();
        self.calm = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |v, cx| {
                me(v).what.clear();
                cx.notify()
            })
            .ok();
        }));
        false
    }
}

type Pick = Rc<dyn Fn(Text, &mut Window, &mut App)>;
/// A row that takes a model: the list opens under it. Nothing chosen can mean something too.
#[derive(IntoElement)]
pub struct Takes {
    id: ElementId,
    row: Entry,
    host: Entity<Host>,
    asks: Asks,
    clearable: bool,
    pick: Pick,
}
/// The list while it is open, and while it goes.
struct Taking {
    open: bool,
    list: Option<(Entity<Models>, Subscription)>,
    pick: Pick,
}
/// `none` is what it says when there is no model.
pub fn takes(
    id: impl Into<ElementId>,
    title: impl Into<SharedString>,
    none: &str,
    value: &Text,
    host: &Entity<Host>,
    cx: &App,
) -> Takes {
    let cfg = &host.read(cx).desk.config;
    let id = id.into();
    let row = entry(title).id(id.clone());
    let row = if value.is_empty() {
        row.icon("sparkles").detail(none.to_owned())
    } else {
        let mut about = names::label(cfg, value);
        let server = cfg.route(value).and_then(|r| cfg.server(r.0));
        if let Some(s) = server.filter(|_| cfg.providers.len() > 1) {
            about += &format!(", {}", s.name)
        }
        row.icon(names::brand(cfg.target(value)))
            .detail(about)
            .detail_verbatim()
    };
    Takes {
        id,
        row,
        host: host.clone(),
        asks: Asks {
            value: value.clone(),
            aliases: true,
            ..Default::default()
        },
        clearable: true,
        pick: Rc::new(|_, _, _| {}),
    }
}
impl Takes {
    /// there is always one
    pub fn needed(mut self) -> Self {
        self.clearable = false;
        self
    }
    /// no short names: it is one itself
    pub fn plain(mut self) -> Self {
        self.asks.aliases = false;
        self
    }
    pub fn with(mut self, f: impl FnOnce(Entry) -> Entry) -> Self {
        self.row = f(self.row);
        self
    }
    pub fn on_pick(mut self, f: impl Fn(Text, &mut Window, &mut App) + 'static) -> Self {
        self.pick = Rc::new(f);
        self
    }
}
impl RenderOnce for Takes {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = ElementId::NamedChild(std::sync::Arc::new(self.id), "takes".into());
        let state = window.use_keyed_state(id, cx, |_, _| Taking {
            open: false,
            list: None,
            pick: self.pick.clone(),
        });
        state.update(cx, |s, _| s.pick = self.pick.clone());
        let (open, list) = {
            let s = state.read(cx);
            (s.open, s.list.as_ref().map(|l| l.0.clone()))
        };
        let clear = self.clearable && !self.asks.value.is_empty();
        let pick = self.pick;
        let (host, asks) = (self.host, self.asks);
        let flip = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            state.update(cx, |s, cx| {
                s.open = !s.open;
                cx.notify();
                if !s.open {
                    return;
                }
                let list = cx.new(|cx| {
                    let mut m = Models::new(host.clone(), asks.clone(), window, cx);
                    m.room = 330.;
                    m
                });
                let hears = cx.subscribe_in(&list, window, |s: &mut Taking, _, e, window, cx| {
                    s.open = false;
                    window.blur(cx);
                    cx.notify();
                    if let Picked::Model(m) = e {
                        let (pick, m) = (s.pick.clone(), m.clone());
                        window.defer(cx, move |w, cx| pick(m, w, cx))
                    }
                });
                window.focus(&list.focus_handle(cx), cx);
                s.list = Some((list, hears))
            })
        };
        self.row
            .when(clear, |r| {
                r.end(
                    btn("none")
                        .wide(32.)
                        .bare()
                        .icon("x", 15.)
                        .about("none")
                        .on_click(move |_, w, cx| pick("".into(), w, cx)),
                )
            })
            .opens(open, flip, div().w_full().children(list))
    }
}
