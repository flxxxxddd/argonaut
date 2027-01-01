//! The shortcuts: what each of them does, and a click on the keys takes other ones.
use std::{collections::BTreeMap, time::Instant};

use argonaut_client::keys::{self, ARROW, Action, Keys};
use argonaut_ui::{
    motion,
    sets::{Set, entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::parts::two;
use crate::{hands::Hands, page::pressed, parts::caps};

pub struct Shortcuts {
    to: Hands,
    /// the one that waits for its new keys
    takes: Option<&'static str>,
    /// keys that are someone else's, until they are pressed once more
    asks: Option<String>,
    /// why these can not be taken
    why: String,
    focus: FocusHandle,
    /// the one that was changed last
    last: Option<(&'static str, Instant)>,
    _subs: [Subscription; 1],
}
impl Shortcuts {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        Self {
            _subs: [cx.observe(&to.host, |_, _, cx| cx.notify())],
            to,
            takes: None,
            asks: None,
            why: String::new(),
            focus: cx.focus_handle(),
            last: None,
        }
    }
    fn take(&mut self, id: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) {
        (self.takes, self.asks) = (id, None);
        self.why.clear();
        if id.is_some() {
            window.focus(&self.focus, cx)
        } else {
            window.blur(cx)
        }
        cx.notify()
    }
    fn keep(&mut self, id: &'static str, own: BTreeMap<String, String>, cx: &mut Context<Self>) {
        self.last = Some((id, motion::now()));
        self.to.host.update(cx, |h, cx| h.set(cx, |p| p.keys = own));
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(a) = self.takes.and_then(keys::named) else {
            return;
        };
        cx.stop_propagation();
        window.prevent_default();
        if e.is_held {
            return;
        }
        let now = self.to.host.read(cx).keys.clone();
        let chord = pressed(&e.keystroke, now.mac());
        match &*chord {
            "escape" => return self.take(None, window, cx),
            "backspace" => {
                let mut own = self.to.host.read(cx).prefs().keys.clone();
                own.insert(a.id.into(), String::new());
                self.keep(a.id, own, cx);
                return self.take(None, window, cx);
            }
            _ => {}
        }
        match fits(a, chord, &now, self.asks.as_deref()) {
            Ok(chord) => {
                self.keep(a.id, now.give(a.id, &chord), cx);
                self.take(None, window, cx)
            }
            Err((asks, why)) => {
                (self.asks, self.why) = (asks, why);
                cx.notify()
            }
        }
    }
    fn row(
        &self,
        a: &'static Action,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let keys = &self.to.host.read(cx).keys;
        let takes = self.takes == Some(a.id);
        let own = keys.changed(a.id);
        let detail = match () {
            _ if takes && !self.why.is_empty() => self.why.clone(),
            _ if takes => "esc leaves it as it is, backspace takes them away".into(),
            _ => String::new(),
        };
        let born = self.last.filter(|(id, _)| *id == a.id).map(|(_, at)| at);
        let all: Vec<_> = keys.of(a.id).into_iter().map(str::to_owned).collect();
        let mac = keys.mac();
        let shown = if takes {
            row()
                .h(u(28.))
                .px(u(12.))
                .rounded(u(l.round(9.)))
                .bg(l.accent)
                .child(
                    label(if a.many().is_some() {
                        "hold the keys, and one of them"
                    } else {
                        "press the keys"
                    })
                    .text_size(u(12.))
                    .text_color(l.accent_fg),
                )
                .into_any_element()
        } else if all.is_empty() {
            label("no keys")
                .text_size(u(12.))
                .text_color(l.muted)
                .into_any_element()
        } else {
            let caps = row()
                .gap(u(12.))
                .children(all.iter().map(|k| caps(k, mac, l)));
            match born {
                Some(at) => arrive(at).from(10.).wrap(caps).into_any_element(),
                None => caps.into_any_element(),
            }
        };
        let face = Tile::new(transparent_black(), l.round(10.));
        let press = tile(("keys", place(a)), face, window, cx, |d, _| {
            d.p(u(3.)).child(shown)
        })
        .flex_none()
        .debug_selector(move || format!("keys-{}", a.id))
        .aria_label(format!("{}, press to take other keys", a.title))
        .on_click(cx.listener(move |s, _, w, cx| {
            let to = (s.takes != Some(a.id)).then_some(a.id);
            s.take(to, w, cx)
        }));
        entry(a.title)
            .icon(a.icon)
            .detail(detail)
            .danger(takes && !self.why.is_empty())
            .when(own && !takes, |e| {
                e.end(
                    btn(("first", place(a)))
                        .bare()
                        .square(28.)
                        .icon("arrow-back-up", 15.)
                        .turns(-90.)
                        .about("the keys it had in the beginning")
                        .on_click(cx.listener(move |s, _, w, cx| {
                            let own = s.to.host.read(cx).keys.reset(a.id);
                            s.keep(a.id, own, cx);
                            s.take(None, w, cx)
                        })),
                )
            })
            .end(press)
            .into_any_element()
    }
    fn group(
        &self,
        name: &'static str,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Set {
        let rows: Vec<_> = keys::ALL
            .iter()
            .filter(|a| a.group == name)
            .map(|a| self.row(a, l, window, cx))
            .collect();
        set(name).rows(rows)
    }
}
fn place(a: &Action) -> usize {
    keys::ALL.iter().position(|b| b.id == a.id).unwrap_or(0)
}
/// What is to be kept for these keys, or the ones to ask about and why.
fn fits(
    a: &Action,
    chord: String,
    now: &Keys,
    asked: Option<&str>,
) -> Result<String, (Option<String>, String)> {
    let chord = match a.many() {
        None => chord,
        Some(f) => match keys::wide(&chord).filter(|c| c.ends_with(f)) {
            Some(c) => c,
            None if f == ARROW => return Err((None, "it goes with the four arrows".into())),
            None => return Err((None, "it goes with the digits from 1 to 9".into())),
        },
    };
    if let Some(why) = keys::refused(&chord) {
        return Err((None, why.into()));
    }
    let other = now.find(&chord).filter(|id| *id != a.id);
    if let Some(had) = other.and_then(keys::named)
        && asked != Some(&chord)
    {
        let why = format!(
            "these are for \u{201c}{}\u{201d}, press again to take them",
            had.title
        );
        return Err((Some(chord), why));
    }
    Ok(chord)
}
impl Render for Shortcuts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        // who clicks somewhere else has changed their mind
        if self.takes.is_some() && !self.focus.is_focused(window) {
            (self.takes, self.asks) = (None, None);
            self.why.clear()
        }
        let changed = !self.to.host.read(cx).prefs().keys.is_empty();
        let left = col()
            .child(self.group("chats", &l, window, cx))
            .child(self.group("answers", &l, window, cx).index(1));
        let right =
            col()
                .child(self.group("window", &l, window, cx))
                .child(self.group("writing", &l, window, cx).index(1))
                .child(
                    set("").index(2).row(
                        entry("all keys as in the beginning")
                            .icon("rotate")
                            .detail("what was changed here is forgotten")
                            .enabled(changed)
                            .end(btn("reset").text("reset").enabled(changed).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.last = None;
                                    s.to.host.update(cx, |h, cx| h.set(cx, |p| p.keys.clear()));
                                    cx.notify()
                                }),
                            )),
                    ),
                );
        div()
            .w_full()
            .track_focus(&self.focus)
            .when(self.takes.is_some(), |d| d.key_context("Taking"))
            .capture_key_down(cx.listener(Self::key))
            .child(two(window, left, right))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn keys_are_taken_from_another_only_when_pressed_twice() {
        let now = Keys::new(&BTreeMap::new(), false);
        let model = keys::named("model").unwrap();
        assert_eq!(fits(model, "main-e".into(), &now, None).unwrap(), "main-e");
        let (asks, why) = fits(model, "main-t".into(), &now, None).unwrap_err();
        assert!(why.contains("one more chat beside"), "{why}");
        assert!(fits(model, "main-t".into(), &now, asks.as_deref()).is_ok());
        // others than those that were asked about are asked about too
        assert!(fits(model, "main-n".into(), &now, asks.as_deref()).is_err());
        assert!(fits(model, "a".into(), &now, None).is_err());
        // its own keys are nobody else's
        assert!(fits(model, "main-shift-m".into(), &now, None).is_ok());
    }
    #[test]
    fn digits_and_arrows_are_taken_all_at_once() {
        let now = Keys::new(&BTreeMap::new(), false);
        let number = keys::named("number").unwrap();
        assert_eq!(
            fits(number, "alt-3".into(), &now, None).unwrap(),
            "alt-digit"
        );
        assert!(fits(number, "alt-t".into(), &now, None).is_err());
        let go = keys::named("go").unwrap();
        assert_eq!(
            fits(go, "main-alt-up".into(), &now, None).unwrap(),
            "main-alt-arrow"
        );
    }
}
