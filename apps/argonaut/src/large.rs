//! One diagram over all of the window: it is moved by the hand, and the wheel brings it nearer.
use std::{cell::Cell, rc::Rc, time::Instant};

use argonaut_ui::{
    diagram::{self, Canvas, Sight, Stage},
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::page::Page;

/// a step of a key or a button
const STEP: f32 = 1.3;
/// a letter of it is never larger than that many times its own size
const MOST: f32 = 8.;

pub struct Large {
    page: WeakEntity<Page>,
    focus: FocusHandle,
    source: SharedString,
    canvas: Canvas,
    came: Instant,
    /// None: as large as all of it can be seen
    scale: Option<f32>,
    off: Point<f32>,
    glides: bool,
    place: Rc<Cell<Bounds<Pixels>>>,
    /// where the hand has taken it, and where it was then
    held: Option<(Point<Pixels>, Point<f32>)>,
}
impl Focusable for Large {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Where it stands after it has become larger or smaller: what is under `at` stays there. All is counted from the
/// middle of the place.
fn about(at: Point<f32>, off: Point<f32>, from: f32, to: f32) -> Point<f32> {
    at - (at - off) * (to / from)
}
/// A part of it is always to be seen.
fn kept(off: Point<f32>, all: Size<f32>, place: Size<f32>) -> Point<f32> {
    let most = |all: f32, place: f32| ((all + place) / 2. - 90.).max(0.);
    let (x, y) = (most(all.width, place.width), most(all.height, place.height));
    point(off.x.clamp(-x, x), off.y.clamp(-y, y))
}

impl Large {
    pub fn new(
        source: SharedString,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            page,
            focus,
            source,
            canvas: Canvas::default(),
            came: motion::now(),
            scale: None,
            off: Point::default(),
            glides: true,
            place: Default::default(),
            held: None,
        }
    }
    /// how large it is when it stands still, and as large as all of it is seen
    fn sizes(&self, window: &Window, cx: &mut App) -> Option<(f32, f32, Size<f32>)> {
        let Stage::Done(d) = diagram::drawing(&self.source, cx) else {
            return None;
        };
        let whole = Sight::whole(&d, self.place.get(), f32::from(at(1., window)));
        Some((self.scale.unwrap_or(whole), whole, size(d.wide, d.high)))
    }
    fn zoom(
        &mut self,
        by: f32,
        under: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some((now, whole, all)) = self.sizes(window, cx) else {
            return;
        };
        let one = f32::from(at(1., window));
        let to = (now * by).clamp((whole * 0.5).min(0.4 * one), MOST * one);
        let place = self.place.get();
        let under = under.map_or(Point::default(), |p| (p - place.center()).map(f32::from));
        self.scale = Some(to);
        let off = about(under, self.off, now, to);
        self.off = kept(off, all.map(|n| n * to), place.size.map(f32::from));
        cx.notify()
    }
    fn shift(&mut self, by: Point<f32>, window: &Window, cx: &mut Context<Self>) {
        let Some((now, _, all)) = self.sizes(window, cx) else {
            return;
        };
        let place = self.place.get().size.map(f32::from);
        self.off = kept(self.off + by, all.map(|n| n * now), place);
        cx.notify()
    }
    fn whole(&mut self, cx: &mut Context<Self>) {
        (self.scale, self.off, self.glides) = (None, Point::default(), true);
        cx.notify()
    }
    fn step(&mut self, by: f32, window: &Window, cx: &mut Context<Self>) {
        self.glides = true;
        self.zoom(by, None, window, cx)
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let far = f32::from(at(90., window));
        let by = match &*e.keystroke.key {
            "+" | "=" => return self.step(STEP, window, cx),
            "-" => return self.step(1. / STEP, window, cx),
            "0" | "home" => return self.whole(cx),
            "left" => point(far, 0.),
            "right" => point(-far, 0.),
            "up" => point(0., far),
            "down" => point(0., -far),
            _ => return,
        };
        self.glides = true;
        self.shift(by, window, cx);
        cx.stop_propagation()
    }
    fn wheel(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let nears = e.modifiers.control || e.modifiers.platform;
        match e.delta {
            // two fingers move it
            ScrollDelta::Pixels(d) if !nears => {
                self.glides = false;
                self.shift(d.map(f32::from), window, cx)
            }
            ScrollDelta::Pixels(d) => {
                self.glides = false;
                let by = (f32::from(d.y) / 160.).exp();
                self.zoom(by, Some(e.position), window, cx)
            }
            ScrollDelta::Lines(d) => {
                self.glides = true;
                let by = (d.y * 0.08).clamp(-0.4, 0.4).exp();
                self.zoom(by, Some(e.position), window, cx)
            }
        }
        cx.stop_propagation()
    }
    fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>),
    ) {
        self.page.update(cx, |p, cx| f(p, window, cx)).ok();
    }

    /// The buttons that hang over its lower edge.
    fn tools(&self, percent: u32, l: &Look, cx: &mut Context<Self>) -> Div {
        let small = |id: &'static str, icon: &'static str, about: &'static str| {
            btn(id).icon(icon, 17.).square(36.).bare().about(about)
        };
        let part = || div().w(px(1.)).h(u(18.)).mx(u(4.)).bg(l.line);
        frost(l)
            .flex()
            .items_center()
            .p(u(5.))
            .child(
                small("farther", "minus", "smaller")
                    .on_click(cx.listener(|t, _, w, cx| t.step(1. / STEP, w, cx))),
            )
            .child(
                div().w(u(52.)).child(
                    swap("percent", format!("{percent}%"), l.fg)
                        .size(13.)
                        .middle(),
                ),
            )
            .child(
                small("nearer", "plus", "larger")
                    .on_click(cx.listener(|t, _, w, cx| t.step(STEP, w, cx))),
            )
            .child(part())
            .child(
                small("whole", "maximize", "all of it")
                    .selected(self.scale.is_none())
                    .on_click(cx.listener(|t, _, _, cx| t.whole(cx))),
            )
            .child(part())
            .child(marks::copy("source", self.source.clone()))
    }
}

impl Render for Large {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let drawing = diagram::drawing(&self.source, cx);
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        let one = f32::from(at(1., window));
        let k = key(("large", cx.entity_id()));
        let now = self.sizes(window, cx).map_or(1., |s| s.0);
        let plate = match drawing {
            Stage::Done(d) => {
                let takes = diagram::takes(&d) * 0.7;
                let shown = motion::after(self.came, 120., takes, Ease::Linear);
                let sight = Sight {
                    scale: self.scale,
                    off: self.off,
                    glides: self.glides && self.held.is_none(),
                    place: self.place.clone(),
                };
                let it = diagram::plate(d, self.source.clone(), self.canvas.clone(), k, shown);
                it.seen(sight).into_any_element()
            }
            _ => div().into_any_element(),
        };
        let board = div()
            .id("board")
            .size_full()
            .relative()
            .overflow_hidden()
            .rounded(u(l.round(20.)))
            .bg(diagram::sheet(&l))
            .border_1()
            .border_color(l.line)
            .cursor(if self.held.is_some() {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|t, e: &MouseDownEvent, w, cx| {
                    w.focus(&t.focus, cx);
                    if e.click_count == 2 {
                        t.held = None;
                        if t.scale.is_some() {
                            return t.whole(cx);
                        }
                        t.glides = true;
                        return t.zoom(2., Some(e.position), w, cx);
                    }
                    t.held = Some((e.position, t.off));
                    cx.notify()
                }),
            )
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, w, cx| {
                let Some((from, off)) = t.held else {
                    return;
                };
                if e.pressed_button != Some(MouseButton::Left) {
                    t.held = None;
                    return cx.notify();
                }
                let by = off + (e.position - from).map(f32::from) - t.off;
                t.glides = false;
                t.shift(by, w, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|t, _, _, cx| {
                    t.held = None;
                    cx.notify()
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|t, _, _, cx| {
                    t.held = None;
                    cx.notify()
                }),
            )
            .on_scroll(cx.listener(Self::wheel))
            .on_pinch(cx.listener(|t, e: &PinchEvent, w, cx| {
                t.glides = false;
                t.zoom(1. + e.delta.clamp(-0.5, 1.), Some(e.position), w, cx)
            }))
            .child(plate);
        let percent = (now / one * 100.).round() as u32;
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            // the wheel brings it nearer by steps
            .key_context("Large Steps")
            .on_key_down(cx.listener(Self::key))
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .px(u(18.))
                    .pt(u(16. + top))
                    .pb(u(18.))
                    .gap(u(14.))
                    .child(
                        row()
                            .w_full()
                            .flex_none()
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(8.))
                                    .child(
                                        label(diagram::kind(&self.source))
                                            .text_size(u(22.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        label("drag it, and the wheel brings it nearer")
                                            .text_size(u(13.))
                                            .text_color(l.muted),
                                    ),
                            )
                            .child(
                                btn("shut")
                                    .square(42.)
                                    .base(l.card)
                                    .icon("x", 20.)
                                    .turns(90.)
                                    .about("back to the chat")
                                    .on_click(cx.listener(|t, _, w, cx| {
                                        t.page(w, cx, |p, w, cx| p.uncover(w, cx))
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .relative()
                            .child(board)
                            .child(div().absolute().bottom(u(16.)).left_0().right_0().child(
                                arrive(self.came).index(4).from(20.).wrap(
                                    row().justify_center().child(self.tools(percent, &l, cx)),
                                ),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn what_is_under_the_pointer_stays_there() {
        let (at, off) = (point(120., -40.), point(30., 10.));
        let to = about(at, off, 1., 2.5);
        // the same place of the drawing, before and after
        let before = at - off;
        let after = (at - to) * (1. / 2.5);
        assert!((before.x - after.x).abs() < 0.001 && (before.y - after.y).abs() < 0.001);
        assert_eq!(about(at, off, 1., 1.), off);
    }
    #[test]
    fn it_can_not_be_lost() {
        let (all, place) = (size(400., 200.), size(1000., 600.));
        let far = kept(point(5000., -5000.), all, place);
        // ninety of it are still inside
        assert_eq!(far, point(610., -310.));
        assert_eq!(kept(point(3., 4.), all, place), point(3., 4.));
        assert_eq!(
            kept(point(9., 9.), size(10., 10.), size(20., 20.)),
            point(0., 0.)
        )
    }
}
