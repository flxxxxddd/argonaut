//! The name of the chat, and the ways out of it.
use argonaut_client::{MOST, grid::Seat, words::price};
use argonaut_ui::{motion::key, *};
use gpui::{prelude::*, *};

use crate::{
    column::{Column, Stand},
    floor::Load,
    frame::LIGHTS,
    hands::Hands,
};

pub fn head(
    c: &Column,
    stand: Stand,
    to: &Hands,
    window: &mut Window,
    cx: &mut Context<Column>,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let page = to.page.upgrade();
    let page = page.as_ref().map(|p| p.read(cx));
    // 1: the list of chats stands beside, its buttons are there
    let shift = if stand.first {
        page.map_or(1., |p| p.slide)
    } else {
        1.
    };
    let (sided, drawer) = page.map_or((false, false), |p| (p.side.is_some(), p.drawer));
    let hidden = page.map_or(0, |p| p.hidden());
    let place = page.map_or(String::new(), |p| p.place(cx));
    let host = c.host.read(cx);
    let desk = &host.desk;
    let Some(t) = desk.talk(c.id) else {
        return div();
    };
    let title = t
        .here(desk)
        .map(|r| argonaut_client::words::one_line(&r.title));
    let title = title.filter(|t| !t.is_empty());
    let empty = t.messages.is_empty();
    let trouble = t.trouble(desk);
    let down = if desk.up {
        String::new()
    } else {
        desk.down.clone()
    };
    let note = [t.note.to_string(), down, trouble, t.about(desk)]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    let spent = t
        .counted
        .as_ref()
        .and_then(|i| i.usage.as_ref()?.conversation.as_ref())
        .map_or(String::new(), |u| price(u.cost.as_ref()));
    let (trusted, typed) = (t.trusted, desk.typed);
    let more = desk.talks.len() < MOST;
    let k = own(&"head".into(), window);
    let ink = motion::dye(
        key((k, "ink")),
        if stand.front { l.fg } else { l.muted },
        200.,
    );
    let edge = if stand.edges.0 { 0. } else { 14. };
    let lead = 100. + LIGHTS;
    let small = |id: &'static str, sign: &'static str, about: &'static str| {
        btn(id)
            .square(40.)
            .icon(sign, 18.)
            .base(l.card)
            .about(about)
    };
    row()
        .w_full()
        .h(u(42.))
        .flex_none()
        .relative()
        .pl(u(edge))
        .pr(u(if stand.edges.1 { 0. } else { 14. }))
        .when(shift < 1., |d| {
            d.child(
                row()
                    .absolute()
                    .left(u(LIGHTS - 30. * shift))
                    .gap(u(6.))
                    .opacity(1. - shift)
                    .child(
                        small("list", "layout-sidebar", "the chats")
                            .selected(drawer)
                            .on_click(to.page(|p, w, cx| p.toggle_list(w, cx))),
                    )
                    .child(
                        small("new", "plus", "a new chat")
                            .enabled(!empty)
                            .on_click(to.page(|p, w, cx| p.command("new", "", w, cx))),
                    ),
            )
        })
        .child(
            name(c, stand, title.clone(), to)
                .flex_1()
                .min_w_0()
                .ml(u((lead - (lead - 4.) * shift).round()))
                .mr(u(14.))
                .child(
                    swap("title", title.clone().unwrap_or("new chat".into()), ink)
                        .size(if stand.alone { 16. } else { 15. })
                        .weight(FontWeight::BOLD),
                )
                .child(
                    swap(
                        "note",
                        argonaut_client::words::one_line(&note),
                        if t.note.is_empty() { l.muted } else { l.accent },
                    )
                    .size(12.)
                    .weight(FontWeight::MEDIUM),
                ),
        )
        .child(
            row()
                .flex_none()
                .gap(u(6.))
                .when(stand.wide > 620. && !spent.is_empty() && !trusted, |d| {
                    d.child(label(spent).pr(u(6.)).text_size(u(12.)).text_color(l.muted))
                })
                .when(trusted, |d| {
                    d.child(
                        btn("trusted")
                            .high(40.)
                            .icon("shield-check", 18.)
                            .text(if stand.wide > 660. {
                                "trusted · take it back"
                            } else {
                                ""
                            })
                            .base(l.accent.alpha(0.16))
                            .about("commands run without a question, take it back")
                            .on_click(to.does(|t, d, _| t.trust(false, d))),
                    )
                })
                // more are open than there is room for
                .when(stand.last && hidden > 0, |d| {
                    d.child(
                        btn("place")
                            .high(40.)
                            .text(place)
                            .base(l.card)
                            .about("the next chat that is open")
                            .on_click(to.page(|p, w, cx| p.around(w, cx))),
                    )
                })
                .when(stand.whole, |d| {
                    let id = c.id;
                    d.child(
                        small("whole", "minimize", "back to the others")
                            .base(l.accent.alpha(0.16))
                            .on_click(to.page(move |p, w, cx| p.whole(Seat::Talk(id), w, cx))),
                    )
                })
                .when(!stand.alone && !stand.whole, |d| {
                    let id = c.id;
                    d.child(
                        small("shut", "x", "close it, the chat stays saved")
                            .bare()
                            .on_click(to.page(move |p, w, cx| p.shut(id, w, cx))),
                    )
                })
                .when(stand.last && more, |d| {
                    d.child(
                        small("beside", "layout-columns", "one more chat beside it")
                            .on_click(to.page(|p, w, cx| p.more("", w, cx))),
                    )
                })
                .when(stand.last && typed, |d| {
                    d.child(
                        small("side", "layout-sidebar", "what belongs to this chat")
                            .flipped()
                            .selected(sided)
                            .on_click(to.page(|p, w, cx| p.aside(w, cx))),
                    )
                })
                .when(stand.last, |d| {
                    d.child(
                        small("settings", "settings", "settings")
                            .turns(60.)
                            .on_click(to.page(|p, w, cx| p.settings("models", w, cx))),
                    )
                }),
        )
}
/// The name of the chat is what it is moved by, as soon as there is another one. Two clicks give it all of the room.
fn name(c: &Column, stand: Stand, title: Option<String>, to: &Hands) -> Stateful<Div> {
    let d = col().id("name");
    if stand.alone {
        return d;
    }
    let (id, page) = (c.id, to.page.clone());
    let title = SharedString::from(title.unwrap_or("new chat".into()));
    d.cursor_grab()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            // the window stays where it is
            window.prevent_default();
            let (title, at, twice) = (title.clone(), e.position, e.click_count == 2);
            page.update(cx, |p, cx| {
                if twice {
                    p.whole(Seat::Talk(id), window, cx)
                } else if !stand.whole {
                    p.hold(Load::Seat(Seat::Talk(id)), title, at)
                }
                cx.notify()
            })
            .ok();
        })
}
