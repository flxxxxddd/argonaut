//! Speaking instead of typing: hold the microphone and speak, or click it and it listens until the next click. And the
//! other way round: an answer that is read aloud, and a talk without hands.
mod call;
mod ear;
mod hark;
mod lines;
mod model;
mod mouth;
mod read;

use std::time::Duration;

use argonaut_client::words::one_line;
use argonaut_ui::{
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands};
pub use call::{Call, hush};
use ear::BARS;
pub use ear::{Ear, Said, Stage};
pub use model::Model;
pub use mouth::{How, Mouth};
pub use read::{PACES, times};

/// Who holds it longer than this has spoken when it is let go.
const HELD: Duration = Duration::from_millis(350);

/// How loud a voice looks. A whisper is seen as well.
fn high(level: f32) -> f32 {
    (level.powf(0.55) * 1.25).min(1.)
}
/// The finger on the button.
#[derive(Clone, Copy, Default)]
struct Finger {
    since: Option<std::time::Instant>,
    /// this press has ended it
    ends: bool,
}

impl Column {
    /// Whether it is spoken here, and whether it is being written down already.
    pub fn voice_on(&self, cx: &App) -> Option<bool> {
        self.ear.read(cx).stage(self.id).map(|s| s == Stage::Writes)
    }
    pub fn heard(&mut self, e: &Said, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            Said::Words { who, text } if *who == self.id && self.call.is_some() => {
                self.answers(text, window, cx)
            }
            Said::Words { who, text } if *who == self.id => {
                self.foot.area.update(cx, |a, cx| a.append(text, cx));
                self.focus_in(window, cx)
            }
            Said::Nobody(who) if *who == self.id => {
                self.hang_up(window, cx);
                self.act(cx, |t, _, now| {
                    t.hint("nobody has spoken, so it does not listen any more", now)
                });
            }
            Said::Failed { who, what } if *who == self.id => {
                // without a microphone there is no talk
                if self.call.is_some() {
                    self.hang_up(window, cx)
                }
                let what = what.clone();
                self.act(cx, |t, _, now| t.hint(what, now));
            }
            _ => {}
        }
    }
    /// Starts to listen, or ends it.
    pub fn speak(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.call.is_some() {
            return self.tap(cx);
        }
        if self.voice_on(cx).is_some() {
            return self.ear.update(cx, |e, cx| e.finish(cx));
        }
        if self.wants_ear(window, cx) {
            return;
        }
        let (lang, names) = self.likely(cx);
        let id = self.id;
        self.ear
            .update(cx, |e, cx| e.start(id, &lang, names, false, cx))
    }
    /// The language that is spoken, and names that it would spell by ear otherwise.
    fn likely(&self, cx: &App) -> (String, String) {
        let host = self.host.read(cx);
        let names: Vec<String> = match self.talk(cx) {
            Some(t) => {
                let project = t.project.rsplit('/').next().unwrap_or_default().to_owned();
                let title = t.here(&host.desk).map(|r| one_line(&r.title));
                let title = title.unwrap_or_default();
                ["Argonaut, Rust, commit, push".into(), project, title]
                    .into_iter()
                    .filter(|n| !n.is_empty())
                    .collect()
            }
            None => vec![],
        };
        (host.prefs().speech.clone(), names.join(", "))
    }
    /// The button. It stays under the finger, whatever else there is no room for.
    pub fn mic(
        &mut self,
        visible: bool,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let finger = window.use_keyed_state("finger", cx, |_, _| Finger::default());
        if !visible && finger.read(cx).since.is_none() {
            return None;
        }
        let ear = self.ear.clone();
        let down = {
            let finger = finger.clone();
            cx.listener(move |c, _: &MouseDownEvent, window, cx| {
                let ends = c.voice_on(cx).is_some();
                finger.update(cx, |f, _| {
                    *f = Finger {
                        since: Some(std::time::Instant::now()),
                        ends,
                    }
                });
                c.speak(window, cx)
            })
        };
        let up = move |_: &MouseUpEvent, _: &mut Window, cx: &mut App| {
            let was = finger.update(cx, |f, cx| {
                cx.notify();
                std::mem::take(f)
            });
            if was.since.is_some_and(|t| t.elapsed() > HELD) && !was.ends {
                ear.update(cx, |e, cx| e.finish(cx))
            }
        };
        let click = to.column(|c, w, cx| c.speak(w, cx));
        Some(
            div()
                .id("mic")
                .on_mouse_down(MouseButton::Left, down)
                .on_mouse_up(MouseButton::Left, up.clone())
                .on_mouse_up_out(MouseButton::Left, up)
                .child(
                    btn("speak")
                        .square(38.)
                        .bare()
                        .icon("microphone", 18.)
                        .about("speak instead of typing")
                        // the mouse has done it when it was pressed
                        .on_click(move |e, w, cx| {
                            if matches!(e, ClickEvent::Keyboard(_)) {
                                click(e, w, cx)
                            }
                        }),
                )
                .into_any_element(),
        )
    }
    /// What is heard, in the place of the buttons: the sound of the last seconds, how long it is, and a way out.
    pub fn voice(
        &mut self,
        rise: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ear = self.ear.read(cx);
        let on = ear.stage(self.id);
        // it is still drawn while it goes
        let writes = on == Some(Stage::Writes);
        let k = own(&"voice".into(), window);
        let pen = motion::turn(key((k, "pen")), writes, 200., Ease::Out);
        let room = self.stand.wide - 220.;
        let many = ((room / 6.) as usize).clamp(8, BARS);
        let wave: Vec<f32> = (0..many)
            .map(|i| match ear.wave.len().checked_sub(i + 1) {
                Some(at) => ear.wave[at],
                None => 0.,
            })
            .collect();
        let clock = ear.clock();
        let bars = wave.into_iter().enumerate().map(|(i, loud)| {
            let high = motion::go(
                key((k, "bar", i)),
                3. + 25. * loud * rise,
                90.,
                Ease::Linear,
            );
            // it fades to where it came from
            let far = 1. - i as f32 / many as f32;
            div()
                .flex_none()
                .w(u(3.))
                .h(u(high))
                .rounded(u(1.5))
                .bg(l.accent)
                .opacity(((0.35 + loud) * 1.4 * far).min(1.))
        });
        let sound = (pen < 1.).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .flex_row_reverse()
                .items_center()
                .gap(u(3.))
                .overflow_hidden()
                .opacity(1. - pen)
                .children(bars)
        });
        let words = (pen > 0.).then(|| {
            row().absolute().inset_0().opacity(pen).child(shine(
                "writing it down",
                writes,
                l.fg,
                cx,
            ))
        });
        let ear = self.ear.clone();
        let drop = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            ear.update(cx, |e, cx| e.cancel(cx))
        };
        let ear = self.ear.clone();
        let done = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            ear.update(cx, |e, cx| e.finish(cx))
        };
        row()
            .absolute()
            .inset_0()
            .gap(u(8.))
            .opacity(rise)
            .child(
                btn("drop")
                    .square(38.)
                    .bare()
                    .icon("x", 17.)
                    .about("drop it")
                    .on_click(drop),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(u(38.))
                    .relative()
                    .children(sound)
                    .children(words),
            )
            .when(!writes, |d| {
                d.child(
                    label(clock)
                        .flex_none()
                        .pl(u(4.))
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
                .when(!self.small, |d| {
                    d.child(
                        btn("aloud")
                            .square(38.)
                            .bare()
                            .icon("headphones", 17.)
                            .about("talk without hands, it answers aloud")
                            .on_click(cx.listener(|c, _, w, cx| c.talk_aloud(w, cx))),
                    )
                })
                .child(
                    btn("done")
                        .square(38.)
                        .selected(true)
                        .icon("check", 17.)
                        .about("write it down")
                        .on_click(done),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::high;
    #[test]
    fn a_whisper_is_seen() {
        assert_eq!(high(0.), 0.);
        assert!(high(0.02) > 0.1 && high(0.02) < 0.4);
        assert_eq!(high(1.), 1.)
    }
}
