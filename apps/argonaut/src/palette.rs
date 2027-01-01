//! The palette: one field over the window that finds everything there is to do, to open and to pick.
use std::{collections::HashSet, time::Duration};

use argonaut_client::{
    keys,
    names::{self, Row, Want},
    palette::{Go, Hit, Line, Thing, lines},
    protocol::{Command, Text},
    recipe, slash,
    words::{one_line, tilde},
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    flow::{self, Flow},
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, parts::caps, settings, time};

const ROW: f32 = 46.;
/// What one wants most, before a word is typed.
const FIRST: [&str; 6] = ["new", "beside", "terminal", "model", "tiles", "settings"];
/// Shortcuts that need more than their name, or are this very thing.
const LEFT_OUT: [&str; 6] = ["number", "go", "carry", "palette", "write", "find"];

pub struct Palette {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    find: Entity<Area>,
    /// what there is besides the models, looked up when it opens
    things: Vec<Thing>,
    list: Flow<Line>,
    was: Vec<Line>,
    at: usize,
    pub open: bool,
    ask: Option<Task<()>>,
    _subs: [Subscription; 2],
}
impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.find.focus_handle(cx)
    }
}
/// The folders that were worked in, the last one first.
pub fn folders(host: &Host) -> Vec<Text> {
    let mut seen = HashSet::new();
    let mut all: Vec<_> = host.desk.chats.iter().collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.updated));
    all.into_iter()
        .map(|c| c.project.clone())
        .filter(|p| !p.is_empty() && seen.insert(p.clone()))
        .collect()
}
/// The last part of a path.
pub fn folder(path: &str) -> &str {
    path.rsplit('/').find(|p| !p.is_empty()).unwrap_or(path)
}

impl Palette {
    pub fn new(
        host: Entity<Host>,
        page: &Page,
        window: &mut Window,
        cx: &mut Context<Page>,
    ) -> Entity<Self> {
        let things = things(host.read(cx), page, cx);
        let me = cx.weak_entity();
        cx.new(|cx| {
            let hint = "what do you want to do?";
            let find = cx.new(|cx| Area::new(window, cx).line().hinted(hint));
            let focus = find.focus_handle(cx);
            window.focus(&focus, cx);
            let _subs = [
                cx.observe(&host, |p: &mut Self, _, cx| p.follow(cx)),
                cx.subscribe(&find, |p, _, e: &AreaEvent, cx| {
                    if matches!(e, AreaEvent::Changed) {
                        p.typed(cx)
                    }
                }),
            ];
            let mut p = Self {
                host,
                page: me,
                find,
                things,
                list: Flow::new(2., 0.),
                was: vec![],
                at: 0,
                open: true,
                ask: None,
                _subs,
            };
            p.follow(cx);
            p
        })
    }
    fn words(&self, cx: &App) -> String {
        self.find.read(cx).text().trim().to_owned()
    }
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.list.roll.to_top();
        self.follow(cx);
        self.at = self.first();
        let words = self.words(cx);
        // the engine looks through what was said in the chats
        self.ask = (words.chars().count() > 2).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(140))
                    .await;
                this.update(cx, |p, cx| {
                    p.host
                        .update(cx, |h, cx| h.tell(Command::Find { q: words }, cx))
                })
                .ok();
            })
        })
    }
    fn first(&self) -> usize {
        let hit = |l: &Line| matches!(l, Line::Hit(_));
        self.was.iter().position(hit).unwrap_or(0)
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        let words = self.words(cx);
        let desk = &self.host.read(cx).desk;
        let mut all = self.things.clone();
        if !words.is_empty() {
            let want = Want {
                words: &words,
                aliases: true,
                ..Default::default()
            };
            all.extend(
                names::rows(&desk.config, &want)
                    .into_iter()
                    .filter_map(|r| match r {
                        Row::Model(m) => Some(Thing {
                            group: "models",
                            words: format!("{} {} model модель", m.model, m.detail),
                            first: false,
                            hit: Hit::new(Go::Model(m.model.clone()), m.icon, one_line(&m.name))
                                .says(one_line(&m.detail)),
                        }),
                        Row::Head(_) => None,
                    }),
            );
            // what was said in a chat counts like other words for it
            if let Some(found) = desk.found.as_ref().filter(|f| *f.q == *words) {
                for h in &found.hits {
                    let is = |t: &&mut Thing| matches!(&t.hit.go, Go::Chat(id) if *id == h.id);
                    if let Some(t) = all.iter_mut().find(is) {
                        t.words = format!("{} {words}", t.words);
                        t.hit.detail = one_line(&h.bit)
                    }
                }
            }
        }
        let new = lines(&all, &words);
        if new == self.was {
            return;
        }
        let line = |l: &Line| {
            let (key, high) = match l {
                Line::Head(h) => (key(("head", h)), 30.),
                Line::Hit(h) => (key(format!("{:?}", h.go)), ROW),
            };
            flow::Line {
                key,
                high,
                what: l.clone(),
            }
        };
        self.list.set(new.iter().map(line).collect());
        // the one that is picked stays picked while more is found
        let was = self.was.get(self.at).cloned();
        self.was = new;
        self.at = was
            .and_then(|w| match w {
                Line::Hit(h) => self
                    .was
                    .iter()
                    .position(|l| matches!(l, Line::Hit(x) if x.go == h.go)),
                Line::Head(_) => None,
            })
            .unwrap_or(self.first());
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (&*e.keystroke.key, e.keystroke.modifiers);
        let down = k == "down" || k == "tab" && !m.shift;
        match k {
            "up" | "down" | "tab" => {
                let n = self.was.len();
                let mut i = self.at;
                for _ in 0..n {
                    i = (i + if down { 1 } else { n - 1 }) % n;
                    if matches!(self.was[i], Line::Hit(_)) {
                        break;
                    }
                }
                self.at = i;
                // its head comes along
                self.list.bring(i.saturating_sub(1), window);
                self.list.bring(i, window);
                cx.notify()
            }
            "enter" => self.take(self.at, m.control || m.platform, window, cx),
            "escape" => self.leave(window, cx),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation()
    }
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.shut_palette(true, w, cx)).ok();
        })
    }
    fn take(&mut self, i: usize, beside: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Line::Hit(hit)) = self.was.get(i).cloned() else {
            return;
        };
        let (page, words) = (self.page.clone(), self.words(cx));
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.picked(hit, &words, beside, w, cx))
                .ok();
        })
    }
    fn row(
        &self,
        i: usize,
        h: &Hit,
        mac: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let here = i == self.at;
        let off = !h.off.is_empty();
        let base = if here {
            l.accent.alpha(0.19)
        } else {
            transparent_black()
        };
        let detail = if off { h.off.into() } else { h.detail.clone() };
        let ask = h.go == Go::Ask;
        tile("hit", Tile::new(base, l.round(15.)), window, cx, |d, _| {
            d.flex()
                .items_center()
                .pl(u(7.))
                .pr(u(12.))
                .gap(u(11.))
                .opacity(if off { 0.5 } else { 1. })
                .child(
                    badge(
                        h.icon,
                        30.,
                        if here { l.accent_fg } else { l.accent },
                        if here { l.accent } else { l.control },
                    )
                    .rounded(u(l.round(10.))),
                )
                .child(
                    said(h.title.clone())
                        .when(ask, |d| d.flex_1())
                        .when(!ask, |d| d.max_w(relative(0.62)).flex_none())
                        .text_size(u(14.)),
                )
                .child(
                    said(detail)
                        .when(!ask, |d| d.flex_1())
                        .when(ask, |d| d.flex_none())
                        .text_size(u(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(l.muted),
                )
                .children(h.keys.as_deref().map(|k| caps(k, mac, &l)))
        })
        .size_full()
        .on_mouse_move(cx.listener(move |p, _, _, cx| {
            if p.at != i {
                p.at = i;
                cx.notify()
            }
        }))
        .on_click(cx.listener(move |p, e: &ClickEvent, w, cx| {
            let m = e.modifiers();
            p.take(i, m.control || m.platform, w, cx)
        }))
        .into_any_element()
    }
}
/// All there is, apart from the models: those are too many to keep.
fn things(host: &Host, page: &Page, cx: &App) -> Vec<Thing> {
    let desk = &host.desk;
    let mut out = vec![];
    let mut recent = 0;
    let mut chats: Vec<_> = desk.chats.iter().collect();
    chats.sort_by_key(|c| std::cmp::Reverse(c.updated));
    for c in chats {
        let front = c.id == desk.front().current;
        let first = !front && recent < 4;
        recent += first as usize;
        let mut detail = if c.project.is_empty() {
            time::ago(c.updated)
        } else {
            format!("{} · {}", folder(&c.project), time::ago(c.updated))
        };
        if c.asks {
            detail = "it waits for you".into()
        } else if c.busy {
            detail = "it works".into()
        }
        let icon = match () {
            _ if c.asks => "bell",
            _ if c.pinned => "pin",
            _ => "message",
        };
        out.push(Thing {
            group: "chats",
            words: format!("{} chat чат", tilde(&c.project)),
            first,
            hit: Hit::new(Go::Chat(c.id.clone()), icon, one_line(&c.title)).says(detail),
        })
    }
    for a in keys::ALL.iter().filter(|a| !LEFT_OUT.contains(&a.id)) {
        let waits = desk.front().waiting().is_some();
        if matches!(a.id, "allow" | "deny") && !waits {
            continue;
        }
        let mut hit = Hit::new(Go::Key(a.id), a.icon, a.title);
        hit.keys = host.keys.of(a.id).first().map(|k| k.to_string());
        hit.off = page.off(a.id, cx);
        out.push(Thing {
            group: "do",
            words: format!("{} {}", a.id, a.words),
            first: FIRST.contains(&a.id),
            hit,
        })
    }
    // those with a shortcut are there already
    for s in slash::ALL.iter().filter(|s| keys::named(s.name).is_none()) {
        let mut hit = Hit::new(Go::Slash(s.name), s.icon, s.about).says(format!("/{}", s.name));
        hit.off = page.off(s.name, cx);
        out.push(Thing {
            group: "do",
            words: format!("/{} {}", s.name, s.also.join(" ")),
            first: false,
            hit,
        })
    }
    let kept = desk.recipes(&desk.front().project);
    for r in kept.iter().filter(|r| !recipe::hidden(&r.name)) {
        let mut hit = Hit::new(
            Go::Recipe(r.name.clone()),
            "bookmark",
            format!("/{}", r.name),
        )
        .says(recipe::about(r));
        hit.keys = host
            .keys
            .of(&recipe::key(&r.name))
            .first()
            .map(|k| k.to_string());
        out.push(Thing {
            group: "your commands",
            words: format!("{} {} command prompt команда", r.about, r.text),
            first: false,
            hit,
        })
    }
    for (i, p) in folders(host).into_iter().enumerate() {
        out.push(Thing {
            group: "a new chat in",
            words: format!("{p} project folder проект папка"),
            first: i < 3,
            hit: Hit::new(Go::Folder(p.clone()), "folder", folder(&p)).says(tilde(&p)),
        })
    }
    for (title, page, row, words) in settings::find::all() {
        out.push(Thing {
            group: "settings",
            words: format!("{words} settings настройки"),
            first: false,
            hit: Hit::new(Go::Setting(page, row), "settings", title.to_lowercase())
                .says(if row.is_some() { page } else { "page" }),
        })
    }
    out
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = key(("palette", cx.entity_id()));
        let color = l.under(l.float);
        let mac = self.host.read(cx).keys.mac();
        // the list is drawn with what all of this knows
        let mut list = std::mem::replace(&mut self.list, Flow::new(0., 0.));
        let high = motion::go(key((k, "high")), list.high().min(430.), 240., Ease::Out);
        let me = &*self;
        let places: Vec<Line> = me.was.clone();
        let drawn = list.draw(
            "everything",
            color,
            window,
            cx,
            |line, window, cx| match line {
                Line::Head(text) => row()
                    .size_full()
                    .items_end()
                    .pl(u(12.))
                    .pb(u(5.))
                    .child(label(*text).text_size(u(12.)).text_color(l.accent))
                    .into_any_element(),
                Line::Hit(h) => {
                    let i = places.iter().position(|p| p == line).unwrap_or(0);
                    me.row(i, h, mac, window, cx)
                }
            },
        );
        self.list = list;
        let hint = |keys: &'static str, about: &'static str| {
            row()
                .gap(u(6.))
                .child(crate::parts::cap(keys, &l))
                .child(label(about).text_size(u(11.)).text_color(l.muted))
        };
        frost(&l)
            .w_full()
            .rounded(u(l.round(24.)))
            .p(u(12.))
            .flex()
            .flex_col()
            .capture_key_down(cx.listener(Self::key))
            .child(field(&self.find, "search", window, cx).flex_none())
            .child(div().mt(u(6.)).h(u(high)).w_full().relative().child(drawn))
            .child(
                row()
                    .mt(u(8.))
                    .px(u(6.))
                    .gap(u(16.))
                    .child(hint("↑ ↓", "choose"))
                    .child(hint("↵", "do it"))
                    .child(hint(
                        if mac { "⌘ ↵" } else { "ctrl ↵" },
                        "a chat beside this one",
                    ))
                    .child(div().flex_1())
                    .child(hint("esc", "away")),
            )
    }
}
