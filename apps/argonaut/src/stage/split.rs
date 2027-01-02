//! Two pictures in one place, and a line between them that is pulled: how it was on the left of it, how it is on the
//! right.
use std::{cell::Cell, path::PathBuf, rc::Rc};

use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

struct Pulled {
    /// where the line is, from 0 to 1
    at: f32,
    held: bool,
    /// nobody has pulled it yet: it shows by itself that it can be
    fresh: bool,
    place: Rc<Cell<Bounds<Pixels>>>,
}
/// What is over an edge is cut straight, so a picture has its round corners itself.
fn picture(path: &std::path::Path, round: f32) -> Img {
    img(path.to_path_buf())
        .size_full()
        .rounded(u(round))
        .object_fit(ObjectFit::Fill)
}
/// `size` in the lengths of `u`. Without the second picture one looks at what is under it.
pub fn split(
    id: impl Into<ElementId>,
    size: (f32, f32),
    before: PathBuf,
    after: Option<PathBuf>,
    round: f32,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let l = look(cx);
    let id: ElementId = id.into();
    let k = own(&id, window);
    let state = window.use_keyed_state(id.clone(), cx, |_, _| Pulled {
        at: 0.5,
        held: false,
        fresh: true,
        place: Rc::default(),
    });
    let (at_, held, fresh, place) = {
        let s = state.read(cx);
        (s.at, s.held, s.fresh, s.place.clone())
    };
    // it comes from the left once, so one sees that there are two
    let shown = match fresh {
        true => motion::go_from(key((k, "first")), 0.04, at_, 900., Ease::InOut),
        false => motion::go(key((k, "at")), at_, if held { 0. } else { 120. }, Ease::Out),
    };
    let (wide, high) = size;
    let x = wide * shown;
    let hot = motion::turn(key((k, "hot")), held || motion::is_hot(k), 160., Ease::Out);
    let set = {
        let (state, place) = (state.clone(), place.clone());
        Rc::new(move |p: Point<Pixels>, held: bool, cx: &mut App| {
            let b = place.get();
            let to = f32::from(p.x - b.left()) / f32::from(b.size.width).max(1.);
            state.update(cx, |s, cx| {
                (s.at, s.held, s.fresh) = (to.clamp(0., 1.), held, false);
                cx.notify()
            })
        })
    };
    let (press, moves) = (set.clone(), set);
    let ears = canvas(
        {
            let place = place.clone();
            move |b, _, _| place.set(b)
        },
        move |_, _, window, _| {
            if !held {
                return;
            }
            let to = moves.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    to(e.position, e.pressed_button.is_some(), cx)
                }
            });
            let to = moves.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    to(e.position, false, cx)
                }
            })
        },
    );
    let knob = 30. + 5. * hot;
    lively(
        div()
            .id(id)
            .relative()
            .w(u(wide))
            .h(u(high))
            .overflow_hidden()
            .rounded(u(round))
            .cursor_col_resize(),
        k,
    )
    .on_mouse_down(MouseButton::Left, move |e, w, cx| {
        w.prevent_default();
        cx.stop_propagation();
        press(e.position, true, cx)
    })
    .children(after.map(|p| div().absolute().inset_0().child(picture(&p, round))))
    .child(
        div()
            .absolute()
            .left_0()
            .top_0()
            .h_full()
            .w(u(x))
            .overflow_hidden()
            .child(div().w(u(wide)).h(u(high)).child(picture(&before, round))),
    )
    .child(
        div()
            .absolute()
            .top_0()
            .left(u(x - 1.))
            .w(u(2.))
            .h_full()
            .bg(l.accent),
    )
    .child(
        div()
            .absolute()
            .left(u(x - knob / 2.))
            .top(u(high / 2. - knob / 2.))
            .size(u(knob))
            .rounded_full()
            .bg(l.accent)
            .shadow(l.shadow())
            .flex()
            .items_center()
            .justify_center()
            .child(icon("chevron-left", 13., l.accent_fg).mr(u(-3.)))
            .child(icon("chevron-right", 13., l.accent_fg).ml(u(-3.))),
    )
    .child(ears.absolute().inset_0())
}
