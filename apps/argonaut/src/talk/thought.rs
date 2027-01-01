//! What the model has thought. While it does, the end of it runs by under the line; a click shows all of it.
use argonaut_client::{protocol::Part, words::span};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::talk::rows::Row;

/// So much of it is seen while it goes on.
const PEEK: f32 = 58.;

pub fn thought<F: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
    r: &Row,
    now: bool,
    opened: bool,
    flip: F,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement + use<F> {
    let l = look(cx);
    let p: Part = r.part.as_deref().cloned().unwrap_or_default();
    let said: SharedString = p.text.trim().to_string().into();
    let k = own(&ElementId::from(("thought", r.index)), window);
    // since when it is thought about, as far as we have seen it
    let begun = window.use_keyed_state(("begun", r.index), cx, |_, _| motion::now());
    let seconds = if now {
        motion::now().duration_since(*begun.read(cx)).as_secs()
    } else {
        0
    };
    let text = match p.took {
        _ if now => "thinking".into(),
        Some(t) if t >= 1. => format!("thought for {}", span(t.round())),
        _ => "thought".into(),
    };
    let alpha = if now && motion::moves() {
        motion::steady();
        1. - 0.55 * motion::breath(1400.)
    } else {
        1.
    };
    let bulb = icon("bulb", 18., if now { l.accent } else { l.muted }).opacity(alpha);
    let peeks = now && !opened;
    let some = !said.is_empty();
    let short: String = said.chars().take(240).collect();
    work(
        SharedString::from(format!("thought-{}", r.index)),
        bulb,
        text,
    )
    .shines(now)
    .can(some)
    .side(
        if seconds > 0 {
            span(seconds as f64)
        } else {
            String::new()
        },
        false,
    )
    .detail(if now { String::new() } else { short }, false)
    .open(opened || now && some)
    .card(opened)
    .threaded(r.threaded)
    .on_flip(flip)
    .body(move |window, cx| mind(k, said, peeks, window, cx))
}

fn mind(k: u64, text: SharedString, peeks: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let l = look(cx);
    let words = div()
        .w_full()
        .text_size(u(13.))
        .line_height(relative(1.45))
        .font_weight(FontWeight::MEDIUM)
        .text_color(l.muted)
        .child(words::words(text, key((k, "words")), 0));
    // how high all of it is, as it was drawn the last time
    let high = window.use_keyed_state("mind", cx, |_, _| 0f32);
    let tall = *high.read(cx);
    let part = motion::turn(key((k, "whole")), !peeks, 280., Ease::Quint);
    let up = motion::go(key((k, "up")), (tall - PEEK).max(0.), 360., Ease::Out);
    let measure = canvas(
        move |b, w, cx| {
            let now = f32::from(b.size.height) / f32::from(at(1., w));
            if (*high.read(cx) - now).abs() > 0.5 {
                high.update(cx, |h, _| *h = now);
                w.refresh()
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    let words = div().relative().w_full().child(words).child(measure);
    if part >= 1. {
        return words.into_any_element();
    }
    let small = tall.min(PEEK);
    div()
        .w_full()
        .relative()
        .overflow_hidden()
        .h(u(small + (tall - small) * part))
        .child(words.absolute().left_0().top(u(-up * (1. - part))))
        // it comes out of nowhere at the top
        .when(tall > PEEK, |d| {
            d.child(fade(30. * (1. - part), 0., l.panel))
        })
        .into_any_element()
}
