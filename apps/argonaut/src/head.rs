//! The name of the chat, and the ways out of it.
use argonaut_client::{grid::Seat, names, protocol::Command, words::price};
use argonaut_ui::{motion::key, *};
use gpui::{prelude::*, *};

use crate::{
    column::{Column, Stand},
    floor::Load,
    frame::LIGHTS,
    hands::Hands,
    page::Page,
};

pub fn head(
    c: &Column,
    stand: Stand,
    to: &Hands,
    window: &mut Window,
    cx: &mut Context<Column>,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let host = c.host.read(cx);
    let desk = &host.desk;
    let Some(t) = desk.talk(c.id) else {
        return div();
    };
    let title = t
        .here(desk)
        .map(|r| argonaut_client::words::one_line(&r.title));
    let title = title.filter(|t| !t.is_empty());
    // all that answer the same have the same name: who it is says more
    let race = t.race.as_ref();
    let title = match race {
        Some(_) => Some(names::label(&desk.config, &t.model)),
        None => title,
    };
    let place = race.map_or(String::new(), |r| {
        let how = if r.copy {
            " · in a copy of the project"
        } else {
            ""
        };
        format!("answer {} of {}{how}", r.at + 1, r.n)
    });
    let trouble = t.trouble(desk);
    let down = if desk.up {
        String::new()
    } else {
        desk.down.clone()
    };
    let note = [t.note.to_string(), down, trouble, place, t.about(desk)]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
    let spent = t
        .counted
        .as_ref()
        .and_then(|i| i.usage.as_ref()?.conversation.as_ref())
        .map_or(String::new(), |u| price(u.cost.as_ref()));
    // nothing is asked in any chat: that is said before all else, and a click ends it
    let skips = desk.typed && desk.config.agent.skip;
    let trusted = t.trusted && race.is_none() && !skips;
    let opened = to
        .page
        .upgrade()
        .is_some_and(|p| p.read(cx).more_open(c.id, cx));
    let id = c.id;
    let changes = race.is_none() && desk.gits && !t.project.is_empty() && stand.wide > 560.;
    let k = own(&"head".into(), window);
    let ink = motion::dye(
        key((k, "ink")),
        if stand.front { l.fg } else { l.muted },
        200.,
    );
    let name = grip(
        Seat::Talk(c.id),
        stand,
        title.clone().unwrap_or("new chat".into()).into(),
        &to.page,
    )
    .child(
        swap("title", title.unwrap_or("new chat".into()), ink)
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
    );
    let own = row()
        .gap(u(6.))
        .when(
            stand.wide > 620. && !spent.is_empty() && !trusted && !skips,
            |d| d.child(label(spent).pr(u(6.)).text_size(u(12.)).text_color(l.muted)),
        )
        .when(skips, |d| {
            d.child(
                btn("skips")
                    .high(40.)
                    .icon("shield-off", 18.)
                    .text(if stand.wide > 660. {
                        "asks nothing · end it"
                    } else {
                        ""
                    })
                    .base(l.danger.alpha(0.18))
                    .face(l.danger)
                    .about("nothing is asked in any chat, also outside the fence. end it")
                    .on_click(to.says(|_| Command::Access {
                        skip: Some(false),
                        follow: None,
                    })),
            )
        })
        .when(changes, |d| {
            d.child(
                btn("git")
                    .square(40.)
                    .icon("git-branch", 18.)
                    .base(l.card)
                    .about("what has changed in the project")
                    .on_click(to.page(|p, w, cx| p.command("git", "", w, cx))),
            )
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
        .when(desk.typed && race.is_none(), |d| {
            d.child(
                c.spots.mark(
                    c.id,
                    "more",
                    btn("more")
                        .square(40.)
                        .icon("dots", 18.)
                        .base(if opened { l.accent.alpha(0.16) } else { l.card })
                        .about("everything for this chat")
                        .on_click(to.page(move |p, w, cx| p.more_of(id, w, cx))),
                ),
            )
        });
    bar(
        Seat::Talk(c.id),
        stand,
        name,
        Some(own.into_any_element()),
        &to.page,
        cx,
    )
}
/// What happens with the page on a click.
fn on(
    page: &WeakEntity<Page>,
    f: impl Fn(&mut Page, &mut Window, &mut Context<Page>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_, w, cx| {
        page.update(cx, |p, cx| f(p, w, cx)).ok();
    }
}
/// One line over a chat or a terminal: its name, its own buttons, and those of the page where it stands at the edge.
pub fn bar(
    seat: Seat,
    stand: Stand,
    name: Stateful<Div>,
    own: Option<AnyElement>,
    to: &WeakEntity<Page>,
    cx: &App,
) -> Div {
    let l = look(cx);
    let Some(page) = to.upgrade() else {
        return div();
    };
    let page = page.read(cx);
    // 1: the list of chats stands beside, its buttons are there
    let shift = if stand.first { page.slide } else { 1. };
    let (sided, drawer, hidden) = (page.side.is_some(), page.drawer, page.hidden());
    let desk = &page.host.read(cx).desk;
    let (typed, more) = (desk.typed, !desk.full());
    let (shells, empty) = (desk.shells_too, desk.front().messages.is_empty());
    let (screens, seen) = (page.screens(cx), desk.stage.shown);
    let place = page.place(cx);
    let last_chat = matches!(seat, Seat::Talk(_)) && desk.talks.len() == 1;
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
                            .on_click(on(to, |p, w, cx| p.toggle_list(w, cx))),
                    )
                    .child(
                        small("new", "plus", "a new chat")
                            .enabled(!empty)
                            .on_click(on(to, |p, w, cx| p.command("new", "", w, cx))),
                    ),
            )
        })
        .child(
            name.flex_1()
                .min_w_0()
                .ml(u((lead - (lead - 4.) * shift).round()))
                .mr(u(14.)),
        )
        .child(
            row()
                .flex_none()
                .gap(u(6.))
                .children(own)
                // more are open than there is room for
                .when(stand.last && hidden > 0, |d| {
                    d.child(
                        btn("place")
                            .high(40.)
                            .text(place)
                            .base(l.card)
                            .about("the next one that is open")
                            .on_click(on(to, |p, w, cx| p.around(w, cx))),
                    )
                })
                .when(stand.whole, |d| {
                    d.child(
                        small("whole", "minimize", "back to the others")
                            .base(l.accent.alpha(0.16))
                            .on_click(on(to, move |p, w, cx| p.whole(seat, w, cx))),
                    )
                })
                .when(!stand.alone && !stand.whole && !last_chat, |d| {
                    let about = match seat {
                        Seat::Shell(_) => "close it, and end what runs in it",
                        Seat::Stage => "put it away, what is open stays open",
                        _ => "close it, the chat stays saved",
                    };
                    d.child(
                        small("shut", "x", about)
                            .bare()
                            .on_click(on(to, move |p, w, cx| p.close(seat, w, cx))),
                    )
                })
                .when(stand.last && more && shells && stand.wide > 480., |d| {
                    d.child(
                        small("terminal", "terminal-2", "a terminal of your own")
                            .on_click(on(to, |p, w, cx| p.terminal(w, cx))),
                    )
                })
                .when(stand.last && screens && stand.wide > 430., |d| {
                    d.child(
                        small(
                            "screen",
                            "devices",
                            "a page, a phone or a program, that the agent sees too",
                        )
                        .selected(seen)
                        .on_click(on(to, |p, w, cx| p.command("screen", "", w, cx))),
                    )
                })
                .when(stand.last && more, |d| {
                    d.child(
                        small("beside", "layout-columns", "one more chat beside it")
                            .on_click(on(to, |p, w, cx| p.more("", w, cx))),
                    )
                })
                .when(stand.last && typed, |d| {
                    d.child(
                        small("side", "layout-sidebar", "what belongs to this chat")
                            .flipped()
                            .selected(sided)
                            .on_click(on(to, |p, w, cx| p.aside(w, cx))),
                    )
                })
                .when(stand.last, |d| {
                    d.child(
                        small("settings", "settings", "settings")
                            .turns(60.)
                            .on_click(on(to, |p, w, cx| p.settings("models", w, cx))),
                    )
                }),
        )
}
/// Its name is what it is moved by, as soon as there is another one. Two clicks give it all of the room.
pub fn grip(
    seat: Seat,
    stand: Stand,
    title: SharedString,
    page: &WeakEntity<Page>,
) -> Stateful<Div> {
    let d = col().id("name");
    if stand.alone {
        return d;
    }
    let page = page.clone();
    d.cursor_grab()
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            // the window stays where it is
            window.prevent_default();
            let (title, at, twice) = (title.clone(), e.position, e.click_count == 2);
            page.update(cx, |p, cx| {
                if twice {
                    p.whole(seat, window, cx)
                } else if !stand.whole {
                    p.hold(Load::Seat(seat), title, at)
                }
                cx.notify()
            })
            .ok();
        })
}
