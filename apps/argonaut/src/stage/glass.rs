//! The picture of a screen, and the hands in it: the mouse and the keys go to what is shown, in the points of its own.
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use argonaut_client::{
    protocol::{SceneAct, SceneArea, SceneTouch, Text},
    stage::Shown,
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use super::Stage;

/// A hand is heard this often there, which looks like always.
const HEARD: Duration = Duration::from_millis(15);
/// What lies under it is not waited for any longer than that.
const WAITS: Duration = Duration::from_millis(900);

#[derive(Default)]
pub struct Hand {
    /// where the picture is in the window
    pub place: Rc<Cell<Bounds<Pixels>>>,
    /// a button is held, and which
    down: Option<bool>,
    count: u32,
    /// what it has done since it was heard
    moved: Option<(f64, f64)>,
    rolled: Option<(f64, f64, f64, f64)>,
    late: Option<Task<()>>,
    /// where one points to, and what lies there
    wants: Option<(f64, f64)>,
    asked: Option<(u64, Instant)>,
    n: u64,
    pub under: Option<(SceneArea, Text)>,
    /// it was pointed at, and lights up
    pub hit: Option<(SceneArea, Instant)>,
}
/// How a screen stands in a room, in the lengths of `u`: how large it is, and the edge around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub wide: f32,
    pub high: f32,
    pub edge: f32,
    pub round: f32,
}
pub fn fit(size: (f32, f32), hand: bool, room: (f32, f32)) -> Fit {
    let (w, h) = (size.0.max(1.), size.1.max(1.));
    let edge = if hand { 9. } else { 0. };
    let scale = ((room.0 - 2. * edge) / w)
        .min((room.1 - 2. * edge) / h)
        .clamp(0.05, 1.);
    let (wide, high) = ((w * scale).round(), (h * scale).round());
    let small = wide.min(high);
    let round = match hand {
        true if w.min(h) < 600. => small * 0.12,
        true => small * 0.035,
        false => 10.,
    };
    Fit {
        wide,
        high,
        edge,
        round,
    }
}
/// The name that the engine has for a key with what is held beside it.
fn name(k: &Keystroke) -> String {
    let m = k.modifiers;
    let held = [
        (m.control, "ctrl+"),
        (m.alt, "alt+"),
        (m.shift, "shift+"),
        (m.platform, "cmd+"),
    ];
    let mut out: String = held.iter().filter(|h| h.0).map(|h| h.1).collect();
    out += match &*k.key {
        "+" => "plus",
        "-" => "minus",
        key => key,
    };
    out
}
/// What a key writes, when it is one that writes.
fn letters(k: &Keystroke) -> Option<&str> {
    let m = k.modifiers;
    if m.control || m.platform || m.function || m.alt && !cfg!(target_os = "macos") {
        return None;
    }
    let text = k.key_char.as_deref()?;
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

/// The key that writes this one letter on any keyboard.
fn single(text: &str) -> Option<&str> {
    match text {
        " " => Some("space"),
        "+" => Some("plus"),
        "-" => Some("minus"),
        t if t.len() == 1 && t.is_ascii() => Some(t),
        _ => None,
    }
}

impl Stage {
    /// A place in the window is one of the screen.
    fn point(&self, at: Point<Pixels>, s: &Shown) -> (f64, f64) {
        let b = self.hand.place.get();
        let part = |at: Pixels, from: Pixels, all: Pixels, of: f64| {
            (f64::from(at - from) / f64::from(all).max(1.)).clamp(0., 1.) * of
        };
        (
            part(at.x, b.left(), b.size.width, s.scene.size.w),
            part(at.y, b.top(), b.size.height, s.scene.size.h),
        )
    }
    fn touch(&self, id: &Text, touch: SceneTouch, cx: &mut Context<Self>) {
        let id = id.clone();
        self.act(SceneAct::Touch { id, touch }, cx)
    }
    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.glass, cx);
        cx.stop_propagation();
        let Some(s) = self.front(cx) else { return };
        let (x, y) = self.point(e.position, &s);
        let id = s.scene.id.clone();
        if self.picks {
            if e.button == MouseButton::Left {
                if let Some((area, _)) = self.hand.under.clone() {
                    self.hand.hit = Some((area, motion::now()))
                }
                self.act(SceneAct::Pick { id, x, y }, cx);
                // with shift one goes on to the next thing
                if !e.modifiers.shift {
                    self.point_at(false, cx)
                }
            }
            return cx.notify();
        }
        self.says(cx);
        let right = e.button == MouseButton::Right;
        self.hand.down = Some(right);
        self.hand.count = e.click_count as u32;
        let count = self.hand.count;
        self.touch(&id, SceneTouch::Down { x, y, count, right }, cx);
        cx.notify()
    }
    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(right) = self.hand.down.take() else {
            return;
        };
        cx.notify();
        let Some(s) = self.front(cx) else { return };
        self.says(cx);
        let ((x, y), count) = (self.point(at, &s), self.hand.count);
        self.touch(&s.scene.id, SceneTouch::Up { x, y, count, right }, cx)
    }
    fn hover(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(s) = self.front(cx) else { return };
        let to = self.point(at, &s);
        if self.picks {
            self.hand.wants = Some(to);
            return self.seek(cx);
        }
        // a finger that touches nothing is not there
        if &*s.scene.kind == "phone" && self.hand.down.is_none() {
            return;
        }
        self.hand.moved = Some(to);
        self.gathers(cx)
    }
    fn wheel(&mut self, e: &ScrollEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let Some(s) = self.front(cx).filter(|_| !self.picks) else {
            return;
        };
        let (x, y) = self.point(e.position, &s);
        let b = self.hand.place.get();
        let scale = s.scene.size.w / f64::from(b.size.width).max(1.);
        let (by, whole) = match e.delta {
            ScrollDelta::Pixels(d) => (d, scale),
            ScrollDelta::Lines(_) => (e.delta.pixel_delta(px(40.)), 1.),
        };
        let was = self.hand.rolled.unwrap_or_default();
        self.hand.rolled = Some((
            x,
            y,
            was.2 - f64::from(by.x) * whole,
            was.3 - f64::from(by.y) * whole,
        ));
        self.gathers(cx)
    }
    /// The first move is told at once, and those after it together.
    fn gathers(&mut self, cx: &mut Context<Self>) {
        if self.hand.late.is_some() {
            return;
        }
        self.says(cx);
        self.hand.late = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HEARD).await;
            this.update(cx, |s, cx| {
                if let Some(t) = s.hand.late.take() {
                    t.detach()
                }
                if s.hand.moved.is_some() || s.hand.rolled.is_some() {
                    s.gathers(cx)
                }
            })
            .ok();
        }))
    }
    fn says(&mut self, cx: &mut Context<Self>) {
        let (moved, rolled) = (self.hand.moved.take(), self.hand.rolled.take());
        let Some(s) = self.front(cx) else { return };
        if let Some((x, y)) = moved {
            self.touch(&s.scene.id, SceneTouch::Move { x, y }, cx)
        }
        if let Some((x, y, dx, dy)) = rolled {
            self.touch(&s.scene.id, SceneTouch::Wheel { x, y, dx, dy }, cx)
        }
    }

    // ── pointing at something ──
    pub fn point_at(&mut self, on: bool, cx: &mut Context<Self>) {
        self.picks = on;
        let hand = &mut self.hand;
        (hand.wants, hand.asked, hand.under) = (None, None, None);
        cx.notify()
    }
    fn seek(&mut self, cx: &mut Context<Self>) {
        let waits = self.hand.asked.is_some_and(|a| a.1.elapsed() < WAITS);
        if waits {
            return;
        }
        let (Some((x, y)), Some(s)) = (self.hand.wants.take(), self.front(cx)) else {
            return;
        };
        self.hand.n += 1;
        let (id, n) = (s.scene.id.clone(), self.hand.n);
        self.hand.asked = Some((n, Instant::now()));
        self.act(SceneAct::Under { id, x, y, n }, cx)
    }
    /// The engine has said what lies there.
    pub(super) fn found(&mut self, cx: &mut Context<Self>) {
        let Some(u) = self.host.read(cx).frames.read(cx).under.clone() else {
            return;
        };
        if !self.hand.asked.is_some_and(|a| a.0 == u.n) {
            return;
        }
        self.hand.asked = None;
        let some = u.area.w > 0. && u.area.h > 0.;
        self.hand.under = some.then_some((u.area, u.name));
        self.seek(cx)
    }

    // ── the keys ──
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let k = &e.keystroke;
        let m = k.modifiers;
        let main = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control
        };
        if &*k.key == "escape" && (m.shift || self.picks) {
            return match self.picks {
                true => self.point_at(false, cx),
                false => self.leave(window, cx),
            };
        }
        let Some(s) = self.front(cx) else { return };
        let id = s.scene.id.clone();
        if main && !m.alt && &*k.key == "v" {
            let text = cx.read_from_clipboard().and_then(|c| c.text());
            if let Some(text) = text.filter(|t| !t.is_empty()) {
                self.act(SceneAct::Text { id, text }, cx)
            }
            return;
        }
        if main && !m.alt && !m.shift && &*k.key == "c" && &*s.scene.kind == "page" {
            return self.act(SceneAct::Copy { id }, cx);
        }
        let page = &*s.scene.kind == "page";
        self.act(
            match (letters(k), name(k).into()) {
                // what listens to the keys of a page hears these, and not only what they write
                (Some(t), _) if page && single(t).is_some() => SceneAct::Key {
                    id,
                    key: single(t).unwrap_or_default().into(),
                },
                (Some(t), _) => SceneAct::Text { id, text: t.into() },
                (None, key) => SceneAct::Key { id, key },
            },
            cx,
        )
    }

    // ── how it looks ──
    /// The screen in the middle of its room, `room` in the lengths of `u`.
    pub(super) fn glass(
        &mut self,
        s: &Shown,
        room: (f32, f32),
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scene = &s.scene;
        let size = (scene.size.w as f32, scene.size.h as f32);
        let hand = scene.size.hand || &*scene.kind == "phone";
        let to = fit(size, hand, room);
        // it grows from one size to the other, but it does not run after an edge that is pulled
        let sized = key((scene.size.w as u32, scene.size.h as u32, &scene.id));
        let fresh = motion::since(key((k, "sized")), sized).is_some_and(|t| t < 460.);
        let ms = if fresh { 420. } else { 0. };
        let go = |what: &str, to: f32| motion::go(key((k, what)), to, ms, Ease::Quint);
        let (wide, high) = (go("w", to.wide), go("h", to.high));
        let (edge, round) = (go("edge", to.edge), go("round", to.round));
        let image = self.host.read(cx).frames.read(cx).of(&scene.id);
        self.eyes(scene, to, window, cx);

        let place = self.hand.place.clone();
        let held = self.hand.down.is_some();
        let me = cx.weak_entity();
        let corner = at(round, window);
        let drawn = image.clone();
        let picture = canvas(
            move |b, _, _| place.set(b),
            move |b, _, window, _| {
                if let Some(i) = drawn {
                    let round = Corners::all(corner);
                    window.paint_image(b, b, round, i, 0, false).ok();
                }
                if !held {
                    return;
                }
                let s = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        s.update(cx, |s, cx| match e.pressed_button {
                            Some(_) => s.hover(e.position, cx),
                            _ => s.release(e.position, cx),
                        })
                        .ok();
                    }
                });
                let s = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        s.update(cx, |s, cx| s.release(e.position, cx)).ok();
                    }
                })
            },
        );
        let focused = self.glass.is_focused(window);
        // the agent has its hands in it
        let busy = motion::turn(key((k, "busy")), !scene.does.is_empty(), 260., Ease::InOut);
        let breath = if busy > 0. && motion::moves() {
            motion::dozes();
            0.55 + 0.45 * motion::breath(1900.)
        } else {
            1.
        };
        let scale = wide / size.0.max(1.);
        let marks = self.marks(k, scale, l, window);
        let empty = image.is_none() || !scene.error.is_empty();
        let over = empty.then(|| self.waits(s, k, l, cx));
        let inside = div()
            .id("glass")
            .key_context("Terminal")
            .track_focus(&self.glass)
            .w(u(wide))
            .h(u(high))
            .relative()
            .overflow_hidden()
            .rounded(u(round))
            .bg(if empty { l.control } else { l.bg.alpha(1.) })
            .cursor(match self.picks {
                true => CursorStyle::Crosshair,
                false => CursorStyle::Arrow,
            })
            .aria_label("the screen")
            .on_key_down(cx.listener(Self::key))
            .on_any_mouse_down(cx.listener(Self::press))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.hand.down.is_none() {
                    s.hover(e.position, cx)
                }
            }))
            .on_scroll(cx.listener(|s, e, _, cx| s.wheel(e, cx)))
            .child(picture.absolute().inset_0())
            .children(marks)
            .children(over);
        let lit = if busy > 0. {
            l.accent.alpha(busy * breath)
        } else if focused {
            l.accent.alpha(0.8)
        } else {
            l.line
        };
        let shell = div()
            .flex_none()
            .relative()
            .child(
                div()
                    .absolute()
                    .inset(u(-3.))
                    .rounded(u(round + edge + 3.))
                    .border(u(1.5 + 1.5 * busy))
                    .border_color(motion::dye(key((k, "lit")), lit, 160.)),
            )
            .child(
                div()
                    .p(u(edge))
                    .rounded(u(round + edge))
                    .when(edge > 0.5, |d| d.bg(hsla(0., 0., 0.05, 1.)))
                    .child(inside),
            );
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(shell)
    }
    /// What one points at has a frame and its name.
    fn marks(&mut self, k: u64, scale: f32, l: &Look, window: &mut Window) -> Vec<AnyElement> {
        let mut out = vec![];
        let shown = self.picks && self.hand.under.is_some();
        let part = motion::turn(key((k, "under")), shown, 140., Ease::Out);
        if let Some((a, name)) = self.hand.under.clone() {
            let ms = if part > 0.5 { 130. } else { 0. };
            let go = |what: &str, to: f64| {
                motion::go(key((k, what)), to as f32 * scale, ms, Ease::Quint)
            };
            let (x, y) = (go("ux", a.x), go("uy", a.y));
            let (w, h) = (go("uw", a.w), go("uh", a.h));
            out.push(
                div()
                    .absolute()
                    .left(u(x))
                    .top(u(y))
                    .w(u(w))
                    .h(u(h))
                    .rounded(u(4.))
                    .bg(l.accent.alpha(0.18 * part))
                    .border(u(1.5))
                    .border_color(l.accent.alpha(part))
                    .into_any_element(),
            );
            let text = one_line(&name).chars().take(60).collect::<String>();
            let wide = measure(&text, 12., FontWeight::BOLD, window) + 18.;
            let all = f32::from(self.hand.place.get().size.width) / f32::from(at(1., window));
            let over = y > 28.;
            out.push(
                said(text)
                    .absolute()
                    .left(u(x.min(all - wide - 4.).max(4.)))
                    .top(u(if over { y - 26. } else { y + h + 4. }))
                    .h(u(22.))
                    .px(u(8.))
                    .rounded(u(7.))
                    .bg(l.accent.alpha(part))
                    .text_color(l.accent_fg)
                    .text_size(u(12.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(u(22.))
                    .into_any_element(),
            )
        }
        if let Some((a, when)) = self.hand.hit {
            let gone = motion::after(when, 0., 620., Ease::Out);
            if gone >= 1. {
                self.hand.hit = None
            }
            let more = 10. * gone;
            out.push(
                div()
                    .absolute()
                    .left(u(a.x as f32 * scale - more))
                    .top(u(a.y as f32 * scale - more))
                    .w(u(a.w as f32 * scale + 2. * more))
                    .h(u(a.h as f32 * scale + 2. * more))
                    .rounded(u(6. + more))
                    .border(u(2.))
                    .border_color(l.accent.alpha(1. - gone))
                    .bg(l.accent.alpha(0.25 * (1. - gone)))
                    .into_any_element(),
            )
        }
        out
    }
    /// Nothing is to be seen yet, or not any more.
    fn waits(&self, s: &Shown, k: u64, l: &Look, cx: &mut Context<Self>) -> Div {
        let scene = &s.scene;
        let bad = !scene.error.is_empty();
        let text = match () {
            _ if bad => scene.error.to_string(),
            _ if !scene.wait.is_empty() => scene.wait.to_string(),
            _ => "it opens".into(),
        };
        let id = scene.id.clone();
        let again = bad && &*scene.kind == "page";
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(u(14.))
            .p(u(22.))
            .bg(l.control.alpha(1.))
            .child(match bad {
                true => icon("alert-triangle", 26., l.danger).into_any_element(),
                false => mark(("waits", k), Kind::Run).size(24.).into_any_element(),
            })
            .child(
                div()
                    .max_w(u(420.))
                    .text_center()
                    .text_size(u(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if bad { l.fg } else { l.muted })
                    .child(text),
            )
            .when(again, |d| {
                d.child(
                    btn("again")
                        .high(36.)
                        .icon("refresh", 15.)
                        .text("try it again")
                        .selected(true)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let id = id.clone();
                            s.act(SceneAct::Reload { id }, cx)
                        })),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn a_screen_is_never_larger_than_it_is() {
        let f = fit((1280., 800.), false, (2000., 1500.));
        assert_eq!((f.wide, f.high, f.edge), (1280., 800., 0.));
        let f = fit((1280., 800.), false, (640., 700.));
        assert_eq!((f.wide, f.high), (640., 400.));
        let f = fit((390., 844.), true, (600., 440.));
        assert_eq!(f.high, 422.);
        assert!(f.round > 20.);
    }
    #[test]
    fn a_key_has_the_name_that_the_engine_knows() {
        let k = |t: &'static str| Keystroke::parse(t).unwrap();
        assert_eq!(name(&k("ctrl-shift-a")), "ctrl+shift+a");
        assert_eq!(name(&k("enter")), "enter");
        assert_eq!(name(&k("cmd-k")), "cmd+k");
        let mut a = k("a");
        a.key_char = Some("ф".into());
        assert_eq!(letters(&a), Some("ф"));
        assert_eq!((single("ф"), single("-")), (None, Some("minus")));
        a.modifiers.control = true;
        assert_eq!(letters(&a), None);
    }
}
