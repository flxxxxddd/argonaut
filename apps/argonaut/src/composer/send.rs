//! One button for both: it sends what is written, and stops an answer when nothing is.
use std::time::Instant;

use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::hands::Hands;

#[expect(clippy::too_many_arguments)]
pub fn send(
    full: bool,
    busy: bool,
    dye: Hsla,
    face: Hsla,
    flown: Option<Instant>,
    to: &Hands,
    window: &mut Window,
    cx: &App,
) -> impl IntoElement + use<> {
    let l = look(cx);
    let k = own(&"send".into(), window);
    let stops = busy && !full;
    let turn = motion::turn(key((k, "turn")), stops, 360., Ease::Back(1.8));
    // it gives a start when there is something to send
    let pop = match motion::since(key((k, "full")), full) {
        Some(t) if full && t < 70. => 1. - 0.3 * motion::part(t, 0., 70., Ease::Linear),
        Some(t) if full && t < 470. => 0.7 + 0.3 * motion::part(t, 70., 400., Ease::Back(3.)),
        _ => 1.,
    };
    // the arrow flies off, and a new one comes from below
    let hop = flown.map_or(0., |at| {
        let up = motion::after(at, 0., 170., Ease::InBack);
        if up < 1. {
            -34. * up
        } else {
            30. * (1. - motion::after(at, 170., 300., Ease::Back(1.7)))
        }
    });
    let ink = if full { face } else { l.muted };
    let about = match (stops, busy) {
        (true, _) => "stop",
        (_, true) => "send after this answer",
        _ => "send",
    };
    let on = full || busy;
    let click = to.column(move |c, w, cx| {
        if stops {
            c.act(cx, |t, d, _| t.stop(d));
        } else {
            c.send(w, cx)
        }
    });
    let plane = (turn < 1.).then(|| {
        div()
            .absolute()
            .left_0()
            .top(u(hop))
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .opacity((1. - turn).clamp(0., 1.))
            .child(icon_as(
                "arrow-up",
                19.,
                ink,
                (1. - 0.5 * turn) * pop,
                90. * turn,
            ))
    });
    let square = (turn > 0.).then(|| {
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .opacity(turn.clamp(0., 1.))
            .child(icon_as(
                "player-stop",
                16.,
                l.fg,
                0.5 + 0.5 * turn,
                -90. * (1. - turn),
            ))
    });
    tile(
        "send",
        Tile::new(if full { dye } else { l.control }, l.round(14.)).enabled(on),
        window,
        cx,
        |d, _| {
            d.relative()
                .overflow_hidden()
                .children(plane)
                .children(square)
        },
    )
    .aria_label(about)
    .w(u(40.))
    .h(u(38.))
    .flex_none()
    .when(on, |d| d.on_click(click))
}
