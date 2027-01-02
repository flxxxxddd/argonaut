//! Programs of others that come here with a click: what each of them is for, and how far it is.
use std::collections::HashMap;

use argonaut_client::protocol::{Can, SceneGet, Text};
use argonaut_ui::{
    motion::key,
    sets::{Entry, entry},
    *,
};
use gpui::{prelude::*, *};

/// What the engine calls it, what one reads, and why it is of use.
pub struct Part {
    pub name: &'static str,
    title: &'static str,
    about: String,
}
fn mb(bytes: u64) -> String {
    format!("{:.0}\u{a0}MB", bytes as f64 / 1e6)
}
/// A browser where there is none, or a small one beside the others.
pub fn obscura(can: &Can, title: &'static str) -> Option<Part> {
    let size = mb(can.obscura.as_ref()?.bytes);
    if can.browsers.iter().any(|b| &*b.id == "obscura") {
        return None;
    }
    Some(Part {
        name: "obscura",
        title,
        about: match can.browsers.is_empty() {
            true => format!(
                "no Chromium, Chrome, Helium, Brave or Edge is here. Obscura is a small one that is made for agents, {size}"
            ),
            false => format!("a small browser that is made for agents, {size}"),
        },
    })
}
/// What is missing for phones here, when something is.
pub fn lacks(can: &Can) -> Option<Part> {
    if can.mac {
        return (can.xcode && !can.axe).then(|| Part {
            name: "axe",
            title: "hands for the simulator",
            about: "AXe, a small free program that taps and types there".into(),
        });
    }
    (!can.x86sim).then(|| Part {
        name: "x86sim",
        title: "an iPhone on this computer",
        about: "x86sim runs the simulator of Apple here. the terms of Apple allow it on its own computers only, so this is for you to decide".into(),
    })
}
/// Its row: with a button, or with how far it is.
/// A text under the name of an entry that is shown to its end.
pub fn whole(text: impl Into<SharedString>, bad: bool, l: &Look) -> Div {
    div().pl(u(60.)).pr(u(18.)).pb(u(14.)).mt(u(-8.)).child(
        quiet(text, l)
            .text_size(u(11.))
            .when(bad, |d| d.text_color(l.danger)),
    )
}
pub fn part(
    p: Part,
    gets: &HashMap<Text, SceneGet>,
    get: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Entry {
    let l = look(cx);
    let got = gets.get(p.name);
    let fails = got.map(|g| g.error.to_string()).filter(|e| !e.is_empty());
    let bad = fails.is_some();
    let about = match (&fails, got) {
        (Some(e), _) => e.clone(),
        (_, Some(g)) if !g.said.is_empty() => one_line(&g.said),
        _ => p.about,
    };
    // what has to be read is not cut off at the end of its line
    let long = about.chars().count() > 56;
    let it = entry(p.title).id(p.name).icon("download").danger(bad);
    let it = match long {
        true => it.below(whole(about, bad, &l)),
        false => it.detail(about),
    };
    match got.filter(|_| !bad) {
        Some(g) => match g.done {
            Some(d) => it.end(
                row()
                    .gap(u(10.))
                    .child(label(format!("{:.0} %", d * 100.)))
                    .child(ring(("got", key(p.name)), d as f32, 22.)),
            ),
            None => it.end(mark(("got", key(p.name)), marks::Kind::Run).size(18.)),
        },
        None => it.end(
            btn(("get", key(p.name)))
                .high(36.)
                .icon("download", 15.)
                .text(if bad { "try again" } else { "get it" })
                .on_click(get),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_client::protocol::{Called, Load};
    use core::prelude::v1::test;
    #[test]
    fn what_is_missing_has_a_way_to_come() {
        let mut can = Can::default();
        assert_eq!(lacks(&can).unwrap().name, "x86sim");
        can.x86sim = true;
        assert!(lacks(&can).is_none());
        (can.mac, can.xcode) = (true, true);
        assert_eq!(lacks(&can).unwrap().name, "axe");
        can.axe = true;
        assert!(lacks(&can).is_none());
    }
    #[test]
    fn obscura_is_offered_until_it_is_here() {
        let mut can = Can::default();
        assert!(obscura(&can, "a").is_none());
        can.obscura = Some(Load {
            bytes: 72_000_000,
            ..Default::default()
        });
        assert!(obscura(&can, "a").unwrap().about.ends_with("72\u{a0}MB"));
        can.browsers.push(Called {
            id: "obscura".into(),
            ..Default::default()
        });
        assert!(obscura(&can, "a").is_none());
    }
}
