//! The settings of the program: pages on the left, cards on the right, and a search over all of their rows.
mod agent;
mod appearance;
mod automation;
mod chats;
pub(crate) mod find;
mod hooks;
mod keys;
mod link;
mod memory;
mod models;
pub(crate) mod parts;
mod recipes;
mod schedules;
mod screens;
mod server;
mod servers;
mod window;

use std::time::Instant;

use argonaut_ui::{
    area::{Area, AreaEvent, field},
    motion::{self, Ease, key},
    sets::Aim,
    *,
};
use gpui::{prelude::*, *};

use crate::{frame::LIGHTS, hands::Hands};
use find::Hit;

struct Leaf {
    group: &'static str,
    name: &'static str,
    icon: &'static str,
    about: &'static str,
    /// other words that it is looked for with
    words: &'static str,
}
const fn leaf(
    group: &'static str,
    name: &'static str,
    icon: &'static str,
    about: &'static str,
    words: &'static str,
) -> Leaf {
    Leaf {
        group,
        name,
        icon,
        about,
        words,
    }
}
#[rustfmt::skip]
static PAGES: [Leaf; 10] = [
    leaf("ai", "models", "sparkles", "servers, their models and short names for them", "llm claude gpt openai anthropic api key provider модели нейросеть сервер ключ"),
    leaf("ai", "agent", "wand", "how it works, how hard it thinks and who helps", "limits effort reasoning subagents агент лимиты"),
    leaf("ai", "screens", "devices", "pages, phones and programs that the agent sees and uses", "browser simulator iphone ipad android chrome helium brave obscura x86sim xcode preview debug браузер симулятор айфон айпад андроид экран превью отладка"),
    leaf("ai", "chats", "message", "what is kept, and the same chats on your other computers", "history undo sync link история чаты синхронизация"),
    leaf("ai", "memory", "database", "what goes along with every chat", "facts skills profiles память факты навыки профили"),
    leaf("ai", "commands", "bookmark", "questions you ask often, each by its name", "prompts templates slash recipes custom шаблоны команды промпты заготовки"),
    leaf("ai", "automation", "clock", "questions by the clock, tool servers and own commands", "schedule cron mcp hooks расписание автоматизация хуки"),
    leaf("this window", "appearance", "palette", "glass or solid, colors and motion", "theme dark light accent zoom тема темная светлая цвет размер анимации"),
    leaf("this window", "shortcuts", "keyboard", "every key, and a press on it takes another one", "keys hotkeys keybindings keyboard клавиши сочетания горячие хоткеи бинды"),
    leaf("this window", "window", "layout-sidebar", "the list, notices, speaking and what version it is", "version about окно версия уведомления"),
];

/// How wide the list of pages is, with their names and without.
const WIDE: f32 = 236.;
const SLIM: f32 = 66.;

pub struct Settings {
    to: Hands,
    page: usize,
    body: AnyView,
    find: Entity<Area>,
    found: Vec<Hit>,
    focus: FocusHandle,
    names: Roll,
    roll: Roll,
    turned: Instant,
    _hears: Subscription,
}
impl Focusable for Settings {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
fn place(name: &str) -> usize {
    // the whole of it is also called so
    let name = if name == "ai" { "models" } else { name };
    PAGES.iter().position(|p| p.name == name).unwrap_or(0)
}
/// Whether a page has a title of its group over it, and how far down it is.
fn head(i: usize) -> bool {
    i == 0 || PAGES[i - 1].group != PAGES[i].group
}
fn over(i: usize) -> f32 {
    match i {
        0 => 26.,
        i if head(i) => 34.,
        _ => 0.,
    }
}
fn down(i: usize) -> f32 {
    (0..i).map(|n| over(n) + 42.).sum::<f32>() + over(i)
}

impl Settings {
    pub fn new(name: &str, to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let find = cx.new(|cx| Area::new(window, cx).line().hinted("find a setting"));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let page = place(name);
        Self {
            _hears: cx.subscribe_in(&find, window, Self::heard),
            body: Self::body(page, &to, window, cx),
            to,
            page,
            find,
            found: vec![],
            focus,
            names: Roll::default(),
            roll: Roll::default(),
            turned: motion::now(),
        }
    }
    fn body(i: usize, to: &Hands, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let to = to.clone();
        match PAGES[i].name {
            "agent" => cx.new(|cx| agent::Agent::new(to, window, cx)).into(),
            "screens" => cx.new(|cx| screens::Screens::new(to, window, cx)).into(),
            "chats" => cx.new(|cx| chats::Kept::new(to, window, cx)).into(),
            "memory" => cx.new(|cx| memory::Memory::new(to, cx)).into(),
            "automation" => cx
                .new(|cx| automation::Automation::new(to, window, cx))
                .into(),
            "commands" => cx.new(|cx| recipes::Kept::new(to, window, cx)).into(),
            "appearance" => cx.new(|_| appearance::Appearance::default()).into(),
            "shortcuts" => cx.new(|cx| keys::Shortcuts::new(to, cx)).into(),
            "window" => cx.new(|cx| window::Own::new(to, cx)).into(),
            _ => cx.new(|cx| models::Servers::new(to, window, cx)).into(),
        }
    }
    pub fn go(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.turn(place(name), window, cx)
    }
    fn turn(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if i != self.page {
            self.page = i;
            self.body = Self::body(i, &self.to, window, cx);
            self.roll.to_top();
            self.turned = motion::now()
        }
        cx.notify()
    }
    fn heard(
        &mut self,
        find: &Entity<Area>,
        e: &AreaEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            AreaEvent::Changed => self.found = find::hits(find.read(cx).text()),
            AreaEvent::Submit => {
                if let Some(h) = self.found.first().cloned() {
                    self.show(&h, window, cx)
                }
            }
            AreaEvent::Escape if !find.read(cx).text().is_empty() => self.forget(cx),
            AreaEvent::Escape => self.leave(window, cx),
            AreaEvent::Turn(_) => window.focus(&self.focus, cx),
            _ => {}
        }
        cx.notify()
    }
    fn forget(&mut self, cx: &mut Context<Self>) {
        self.find.update(cx, |f, cx| f.set("", cx));
        self.found.clear()
    }
    /// The page of it, and there the row lights up.
    fn show(&mut self, h: &Hit, window: &mut Window, cx: &mut Context<Self>) {
        self.turn(h.page, window, cx);
        if !h.whole {
            self.aim(h.title, cx)
        }
        self.forget(cx);
        window.focus(&self.focus, cx);
        cx.notify()
    }
    /// A row lights up, and comes into sight.
    pub fn aim(&self, title: &'static str, cx: &mut Context<Self>) {
        cx.set_global(Aim {
            title: title.into(),
            since: motion::now(),
            roll: self.roll.clone(),
        })
    }
    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.to.later(window, cx, |p, w, cx| p.shut_settings(w, cx))
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (&*e.keystroke.key, e.keystroke.modifiers);
        if m.control || m.alt || m.platform {
            return;
        }
        let here = self.focus.is_focused(window);
        let step = |by: usize| (self.page + PAGES.len() + by - 1) % PAGES.len();
        match k {
            // from a page back to the list, and from there out
            "escape" if here => self.leave(window, cx),
            "escape" => window.focus(&self.focus, cx),
            "tab" if m.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            _ if !here => return,
            "down" => self.turn(step(2), window, cx),
            "up" => self.turn(step(0), window, cx),
            "right" => window.focus_next(cx),
            // one just starts to write
            _ => {
                let Some(t) = e
                    .keystroke
                    .key_char
                    .clone()
                    .filter(|t| !t.trim().is_empty())
                else {
                    return;
                };
                self.find.update(cx, |f, cx| {
                    f.end(cx);
                    f.insert(&t, cx)
                });
                self.found = find::hits(self.find.read(cx).text());
                let focus = self.find.focus_handle(cx);
                window.focus(&focus, cx)
            }
        }
        cx.stop_propagation();
        cx.notify()
    }

    /// The pages by their groups. One light goes along to the one that is open.
    fn list(&self, slim: bool, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let k = key(("settings", cx.entity_id()));
        let y = motion::go(key((k, "light")), down(self.page) + 1., 320., Ease::Quint);
        let all = down(PAGES.len() - 1) + 42.;
        let leaves: Vec<_> = PAGES
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let on = i == self.page;
                let ink = motion::dye(
                    key((k, "ink", i)),
                    if on { l.accent_fg } else { l.fg },
                    180.,
                );
                let it = tile(
                    p.name,
                    Tile::new(transparent_black(), l.round(14.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .pl(u(if slim { 11. } else { 13. }))
                            .gap(u(12.))
                            .child(icon(p.icon, 18., ink))
                            .when(!slim, |d| {
                                d.child(label(p.name).text_size(u(14.)).text_color(ink))
                            })
                    },
                );
                let head = (head(i) && !slim).then(|| {
                    label(p.group)
                        .absolute()
                        .top(u(down(i) - 24.))
                        .left(u(13.))
                        .h(u(20.))
                        .text_size(u(11.))
                        .text_color(l.accent)
                });
                div().children(head).child(
                    it.absolute()
                        .top(u(down(i) + 1.))
                        .left_0()
                        .w_full()
                        .h(u(40.))
                        .on_click(cx.listener(move |s, _, window, cx| {
                            s.turn(i, window, cx);
                            window.focus(&s.focus, cx)
                        })),
                )
            })
            .collect();
        div()
            .w_full()
            .relative()
            .h(u(all))
            .child(
                div()
                    .absolute()
                    .top(u(y))
                    .left_0()
                    .w_full()
                    .h(u(40.))
                    .rounded(u(l.round(14.)))
                    .bg(l.accent),
            )
            .children(leaves)
    }
    fn hits(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut all = vec![];
        for (i, h) in self.found.iter().enumerate() {
            let base = if i == 0 {
                l.control
            } else {
                transparent_black()
            };
            let about = if h.whole { "page" } else { PAGES[h.page].name };
            let it = tile(
                ("hit", i),
                Tile::new(base, l.round(14.)),
                window,
                cx,
                |d, _| {
                    d.flex()
                        .flex_col()
                        .justify_center()
                        .px(u(13.))
                        .child(label(h.title).text_size(u(14.)))
                        .child(label(about).text_size(u(11.)).text_color(l.muted))
                },
            );
            let h = h.clone();
            let it = it
                .w_full()
                .h(u(50.))
                .on_click(cx.listener(move |s, _, w, cx| s.show(&h, w, cx)));
            all.push(arrive(self.turned).wrap(it))
        }
        let none = all.is_empty().then(|| {
            label("nothing like that")
                .px(u(13.))
                .py(u(10.))
                .text_color(l.muted)
        });
        col().w_full().gap(u(4.)).children(all).children(none)
    }
}
impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let seeks = !self.find.read(cx).text().trim().is_empty();
        let writes = seeks || self.find.focus_handle(cx).is_focused(window);
        let slim = parts::wide(window) < 720. && !writes;
        let k = key(("settings", cx.entity_id()));
        let side = motion::go(
            key((k, "side")),
            if slim { SLIM } else { WIDE },
            280.,
            Ease::Quint,
        );
        let top = if LIGHTS > 0. { 30. } else { 0. };
        let list = if seeks {
            self.hits(&l, window, cx)
        } else {
            self.list(slim, &l, window, cx)
        };
        let back = if l.glass {
            l.fg.alpha(0.05)
        } else {
            look::tint(l.bg, l.bg_alt.alpha(0.6))
        };
        let list = scroller("pages", &self.names, l.under(back), list, window);
        let bar = col()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(u(side))
            .overflow_hidden()
            .rounded_bl(u(crate::frame::corner(window)))
            .bg(back)
            .px(u(13.))
            .pt(u(20. + top))
            .pb(u(8.))
            .child(
                label("settings")
                    .h(u(30.))
                    .mb(u(14.))
                    .pl(u(11.))
                    .flex_none()
                    .text_size(u(22.))
                    .font_weight(FontWeight::BOLD)
                    .opacity(((side - SLIM) / (WIDE - SLIM)).clamp(0., 1.)),
            )
            .child(
                field(&self.find, "search", window, cx)
                    .h(u(40.))
                    .mb(u(12.))
                    .flex_none()
                    .when(slim, |d| d.px(u(10.))),
            )
            .child(div().flex_1().min_h_0().w_full().child(list));
        let page = &PAGES[self.page];
        let come = motion::after(self.turned, 0., 260., Ease::Out);
        let body = div()
            .w_full()
            .pb(u(20.))
            .opacity(come)
            .child(self.body.clone());
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Settings")
            .on_key_down(cx.listener(Self::key))
            .child(crate::frame::handle())
            .child(bar)
            .child(
                col()
                    .absolute()
                    .left(u(side + 24.))
                    .right(u(20.))
                    .top_0()
                    .bottom_0()
                    .pt(u(20.))
                    .child(
                        row()
                            .w_full()
                            .flex_none()
                            .mb(u(16.))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(4.))
                                    .child(
                                        swap("name", page.name, l.fg)
                                            .size(27.)
                                            .weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        swap("about", page.about, l.muted)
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
                                    .about("close the settings")
                                    .on_click(cx.listener(|s, _, w, cx| s.leave(w, cx))),
                            ),
                    )
                    .child(div().flex_1().min_h_0().w_full().child(scroller(
                        "page",
                        &self.roll,
                        l.under(l.panel),
                        body,
                        window,
                    ))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn pages_are_found_by_their_names() {
        assert_eq!(PAGES[place("ai")].name, "models");
        assert_eq!(PAGES[place("automation")].name, "automation");
        assert_eq!(place("no such page"), 0);
    }
    #[test]
    fn a_group_has_its_name_over_it() {
        assert_eq!((down(0), down(1)), (26., 68.));
        let i = place("appearance");
        assert_eq!(down(i) - down(i - 1), 42. + 34.);
    }
}
