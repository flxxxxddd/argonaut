//! A talk without hands: it listens, sends what was said, reads the answer aloud while it is written, and listens again.
//! Whose turn it is comes from what goes on, and is not kept anywhere.
use std::time::Duration;

use argonaut_client::{
    TalkId,
    protocol::{Role, Text},
    words::one_line,
};
use argonaut_ui::{
    motion::{Ease, key},
    waves::{Calm, waves},
    *,
};
use argonaut_voice::wire::Ring;
use gpui::{prelude::*, *};

use super::{Stage, hark::made_up, lines::Line, model::Model, mouth::Said};
use crate::{column::Column, hands::Hands};

/// The sound that says "now you" is over by then, and is not heard by the microphone.
const RINGS: Duration = Duration::from_millis(480);

/// For so long it has to be quiet before it is the turn of the user.
const SURE: Duration = Duration::from_millis(240);

/// Whose turn it is.
#[derive(Clone, Copy, Debug, Hash, PartialEq)]
pub enum Turn {
    /// the microphone opens in a moment
    Opens,
    Listens,
    Writes,
    Thinks,
    Speaks,
    /// something needs a yes, and that is never given by a voice
    Waits,
    /// it is held
    Rests,
}
pub struct Call {
    pub focus: FocusHandle,
    pub turn: Turn,
    opens: Option<Task<()>>,
    rests: bool,
    /// nobody has to hear once more that it listens
    silent: bool,
    /// what was understood last
    said: String,
    /// the question that was read, and the step that waits for a yes
    asked: Text,
    waits: Text,
}

impl Call {
    fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            turn: Turn::Rests,
            opens: None,
            rests: false,
            silent: false,
            said: String::new(),
            asked: "".into(),
            waits: "".into(),
        }
    }
}

/// Words that end it.
fn ends(said: &str) -> bool {
    const ALL: [&str; 14] = [
        "пока",
        "всё пока",
        "хватит",
        "на этом всё",
        "это всё",
        "спасибо это всё",
        "всё спасибо",
        "спасибо пока",
        "goodbye",
        "bye bye",
        "that's all",
        "that is all",
        "thanks that's all",
        "we are done",
    ];
    let bare = |t: &str| {
        let t = t.to_lowercase().replace('ё', "е").replace('’', "'");
        let words = t.split(|c: char| !c.is_alphanumeric() && c != '\'');
        words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let said = bare(said);
    ALL.iter().any(|a| bare(a) == said)
}

impl Column {
    /// Begins one, or ends the one that goes on.
    pub fn talk_aloud(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.call.is_some() {
            return self.hang_up(window, cx);
        }
        // there is no room for it in the small one
        if self.small {
            return self.page(window, cx, |p, w, cx| p.command("talk", "", w, cx));
        }
        if self.wants_ear(window, cx) || self.wants_voice(window, cx) {
            return;
        }
        let several = self
            .talk(cx)
            .is_some_and(|t| t.race.is_some() || !t.many().is_empty());
        if several {
            self.act(cx, |t, _, now| {
                t.hint("one voice can only speak for one model", now)
            });
            return;
        }
        let (mouth, how) = (self.mouth(cx), self.host.read(cx).how());
        if let Err(why) = mouth.update(cx, |m, cx| m.warm(&how, cx)) {
            self.act(cx, |t, _, now| t.hint(why, now));
            return;
        }
        // somebody dictates somewhere
        self.ear.update(cx, |e, cx| {
            if e.on() {
                e.cancel(cx)
            }
        });
        // only what comes from now on is read; an answer that is on its way belongs to it
        let host = self.host.read(cx);
        self.newest = self.talk(cx).and_then(|t| {
            let busy = t.busy(&host.desk);
            let whole = |m: &&_| {
                let m: &std::sync::Arc<argonaut_client::protocol::Message> = m;
                m.role == Role::Assistant && (m.took.is_some() || !busy)
            };
            t.messages
                .iter()
                .rev()
                .find(whole)
                .map(|m| (m.id.clone(), m.at))
        });
        self.newest.get_or_insert_with(Default::default);
        let call = Call::new(cx);
        window.focus(&call.focus, cx);
        self.call = Some(call);
        self.follow_voice(cx);
        self.follow_call(cx);
        cx.notify()
    }
    /// As if one talked, for pictures. Nobody may open a microphone for them, so somebody is heard or works already.
    #[cfg(feature = "shots")]
    pub fn pretend_call(&mut self, said: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut call = Call::new(cx);
        call.said = said.into();
        window.focus(&call.focus, cx);
        self.call = Some(call);
        self.follow_call(cx);
        cx.notify()
    }
    /// It is over, and one writes again.
    pub fn hang_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.silence(cx);
        self.focus_in(window, cx)
    }
    /// Nothing is heard and nothing is said for this chat any more.
    pub fn silence(&mut self, cx: &mut Context<Self>) {
        hush(
            self.id,
            self.call.take().is_some(),
            &self.ear,
            &self.mouth(cx),
            cx,
        );
        cx.notify()
    }
    fn whose(&self, call: &Call, cx: &App) -> Turn {
        let host = self.host.read(cx);
        if call.rests {
            return Turn::Rests;
        }
        match self.ear.read(cx).stage(self.id) {
            Some(Stage::Listens) => return Turn::Listens,
            Some(Stage::Writes) => return Turn::Writes,
            None => {}
        }
        if host.mouth.read(cx).of(self.id).is_some_and(|r| r.sounds()) {
            return Turn::Speaks;
        }
        let Some(t) = self.talk(cx) else {
            return Turn::Rests;
        };
        match () {
            _ if self
                .dock
                .asks()
                .is_some_and(|a| a.read(cx).aloud().is_some()) =>
            {
                Turn::Opens
            }
            _ if t.waiting().is_some() || t.question().is_some() => Turn::Waits,
            _ if t.busy(&host.desk) => Turn::Thinks,
            _ => Turn::Opens,
        }
    }
    /// Something has happened: what comes next begins.
    pub fn follow_call(&mut self, cx: &mut Context<Self>) {
        if self.ask_aloud(cx) {
            return;
        }
        let Some(call) = &self.call else { return };
        let turn = self.whose(call, cx);
        let needs = match turn {
            Turn::Waits => self.talk(cx).and_then(|t| {
                let p = t.waiting().or(t.question())?;
                Some(p.id.clone())
            }),
            _ => None,
        };
        let others = self.ear.read(cx).on();
        let Some(call) = &mut self.call else { return };
        let was = std::mem::replace(&mut call.turn, turn);
        if was != turn {
            cx.notify()
        }
        if turn != Turn::Opens {
            call.opens = None
        }
        let (how, mouth) = (self.host.read(cx).how(), self.host.read(cx).mouth.clone());
        match needs {
            Some(id) if call.waits != id => {
                call.waits = id;
                mouth.update(cx, |m, cx| m.ring(Ring::Waits, &how, cx))
            }
            _ => {}
        }
        if turn == Turn::Opens && call.opens.is_none() && !others {
            let silent = std::mem::take(&mut call.silent);
            call.opens = Some(cx.spawn(async move |this, cx| {
                let clock = cx.background_executor().clone();
                if !silent {
                    // one answer ends and the next one begins: that is no silence for the user
                    clock.timer(SURE).await;
                    mouth.update(cx, |m, cx| m.ring(Ring::Listens, &how, cx));
                    clock.timer(RINGS).await
                }
                this.update(cx, |c, cx| c.listens(cx)).ok();
            }))
        }
    }
    /// A question of the agent is read with all that can be chosen. True when it begins.
    fn ask_aloud(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(call) = &self.call else { return false };
        let asks = self.dock.asks().and_then(|a| a.read(cx).aloud());
        let Some((id, all)) = asks.filter(|(id, _)| call.asked != *id && !call.rests) else {
            return false;
        };
        let Some(t) = self.talk(cx) else { return false };
        let Some(m) = t.messages.last() else {
            return false;
        };
        let (chat, message) = (t.current.clone(), m.id.clone());
        let row = (message.clone(), m.parts.len().saturating_sub(1));
        let n = all.len();
        let lines = all.into_iter().enumerate().map(|(i, say)| Said {
            row: row.clone(),
            line: Line {
                // it stands nowhere in the talk, so nothing there gets a light
                order: usize::MAX,
                at: i..i,
                say,
                rest: if i == 0 || i + 1 == n { 320 } else { 180 },
            },
        });
        let (lines, who, how) = (lines.collect(), self.id, self.host.read(cx).how());
        if let Some(call) = &mut self.call {
            call.asked = id;
            call.opens = None
        }
        // who spoke at this moment has to hear it first
        self.ear.update(cx, |e, cx| {
            if e.stage(who).is_some() {
                e.cancel(cx)
            }
        });
        self.mouth(cx).update(cx, |m, cx| {
            if m.of(who).is_none_or(|r| r.message != message) {
                m.start(who, chat, message, &how, cx)
            }
            m.more(lines, true, cx)
        });
        true
    }
    fn listens(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        // this can run in that very task
        if let Some(t) = call.opens.take() {
            t.detach()
        }
        let (lang, names) = self.likely(cx);
        let id = self.id;
        self.ear
            .update(cx, |e, cx| e.start(id, &lang, names, true, cx));
        self.follow_call(cx)
    }
    /// What was said, as it was written down.
    pub(super) fn answers(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.trim();
        if made_up(text) {
            if let Some(c) = &mut self.call {
                c.silent = true
            }
            return self.follow_call(cx);
        }
        if ends(text) {
            return self.hang_up(window, cx);
        }
        if let Some(c) = &mut self.call {
            c.said = one_line(text)
        }
        if let Some(ask) = self.dock.asks().filter(|a| a.read(cx).aloud().is_some()) {
            let fits = ask.update(cx, |a, cx| a.hear(text, window, cx));
            if !fits {
                self.act(cx, |t, _, now| t.hint("that is none of the answers", now));
            }
            return self.follow_call(cx);
        }
        let sent = self.act(cx, |t, d, now| {
            // what was typed before stays there
            let draft = t.draft.clone();
            let mut with = t.extra.clone();
            with.push("spoken".into());
            let sent = t.send(text, Some(with), d, now);
            if sent {
                t.write(draft, now)
            }
            sent
        });
        if sent == Some(true) {
            self.foot.flown = Some(motion::now());
            self.stick();
            return self.follow_call(cx);
        }
        // nothing that was said is lost
        self.hang_up(window, cx);
        self.foot.area.update(cx, |a, cx| a.append(text, cx));
        self.act(cx, |t, _, now| t.hint("it could not be sent", now));
    }
    /// The one large button of it: what is said is sent now, or the voice ends and one speaks.
    pub fn tap(&mut self, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        match call.turn {
            Turn::Listens => self.ear.update(cx, |e, cx| e.finish(cx)),
            Turn::Rests => self.rest(false, cx),
            Turn::Speaks | Turn::Thinks | Turn::Opens => {
                let (id, mouth) = (self.id, self.mouth(cx));
                mouth.update(cx, |m, cx| {
                    if m.of(id).is_some() {
                        m.end(cx)
                    }
                });
                self.listens(cx)
            }
            Turn::Writes | Turn::Waits => {}
        }
        cx.notify()
    }
    /// Held, and on again.
    fn rest(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(call) = &mut self.call else { return };
        call.rests = on;
        call.opens = None;
        let (id, mouth) = (self.id, self.mouth(cx));
        if on {
            self.ear.update(cx, |e, cx| {
                if e.stage(id).is_some() {
                    e.cancel(cx)
                }
            })
        }
        mouth.update(cx, |m, cx| {
            if m.of(id).is_some() {
                m.pause(on, cx)
            }
        });
        self.follow_call(cx);
        cx.notify()
    }
    /// The ear has to have its model first, and where it is to be had.
    pub(super) fn wants_ear(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.ear.read(cx).model == Model::Here;
        if !here {
            self.act(cx, |t, _, now| {
                t.hint("get the speech model first, it stays on this computer", now)
            });
            self.page(window, cx, |p, w, cx| {
                p.setting("window", "speech model", w, cx)
            })
        }
        !here
    }

    // ── how it looks ──
    /// It stands where one writes: the waves of who speaks, whose turn it is, and the way out.
    pub fn called(
        &mut self,
        to: &Hands,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let Some(call) = &self.call else {
            return div().into_any_element();
        };
        let (turn, focus) = (call.turn, call.focus.clone());
        let host = self.host.read(cx);
        let Some(t) = host.desk.talk(self.id) else {
            return div().into_any_element();
        };
        let busy = t.busy(&host.desk);
        let free = t.mode.word();
        let slim = wide < 430.;
        let k = own(&"call".into(), window);

        // ── who is heard ──
        let heard = match turn {
            Turn::Listens => self.ear.read(cx).wave.back().copied().unwrap_or_default(),
            Turn::Speaks => host.mouth.read(cx).loud(),
            _ => 0.,
        };
        let loud = motion::go(key((k, "loud")), heard, 130., Ease::Out);
        let dye = match turn {
            Turn::Listens | Turn::Opens | Turn::Writes => l.accent,
            Turn::Rests => l.muted,
            _ => l.amber,
        };
        let dye = motion::dye(key((k, "dye")), dye, 420.);
        let calm = match turn {
            Turn::Writes | Turn::Thinks => Calm::Works,
            _ => Calm::Rests,
        };
        let dim = motion::go(
            key((k, "dim")),
            if turn == Turn::Rests { 0.35 } else { 1. },
            300.,
            Ease::Out,
        );

        // ── whose turn it is ──
        let what = match turn {
            Turn::Opens | Turn::Listens => "it listens",
            Turn::Writes => "writing it down",
            Turn::Thinks => "it works",
            Turn::Speaks => "it speaks",
            Turn::Waits => "it needs your yes",
            Turn::Rests => "on hold",
        };
        let said = match call.said.is_empty() {
            true => String::new(),
            false => format!("“{}”", call.said),
        };
        let detail = match turn {
            Turn::Opens | Turn::Listens if said.is_empty() => {
                "just say it, space sends it at once".into()
            }
            Turn::Listens | Turn::Opens => "space sends it at once".into(),
            Turn::Speaks => "space, and you speak".into(),
            Turn::Writes => "one moment".into(),
            Turn::Waits => "that is only given by hand".into(),
            Turn::Rests => "nothing is heard, space goes on".into(),
            _ if said.is_empty() => format!("{free} mode"),
            _ => said,
        };
        let small = |id: &'static str, sign: &'static str, about: &'static str| {
            btn(id)
                .square(40.)
                .icon(sign, 17.)
                .base(l.fg.alpha(0.07))
                .about(about)
        };
        let held = turn == Turn::Rests;
        let hold = match held {
            true => small("hold", "player-play", "go on"),
            false => small("hold", "player-pause", "hold it, nothing is heard then"),
        };
        let round = l.round(24.);
        let back = look::tint(l.card, dye.alpha(0.03 + 0.04 * loud));
        div()
            .id("call")
            .track_focus(&focus)
            .key_context("Call")
            .on_key_down(cx.listener(|c, e: &KeyDownEvent, window, cx| {
                let Some(call) = &c.call else { return };
                let mine = call.focus.is_focused(window) && !e.keystroke.modifiers.modified();
                match &*e.keystroke.key {
                    "escape" => c.hang_up(window, cx),
                    "space" | "enter" if mine => {
                        if !e.is_held {
                            c.tap(cx)
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation()
            }))
            .w_full()
            .relative()
            .child(div().absolute().inset_0().rounded(u(round)).bg(back))
            .child(
                edge("edge", round)
                    .mark(turn == Turn::Waits, l.amber, (0., 0.))
                    .focused(focus.is_focused(window))
                    .busy(matches!(turn, Turn::Thinks | Turn::Writes)),
            )
            .child(
                div()
                    .id("tap")
                    .w_full()
                    .h(u(104.))
                    .pt(u(12.))
                    .px(u(18.))
                    .cursor_pointer()
                    .opacity(dim)
                    .on_click(cx.listener(|c, _, window, cx| {
                        if let Some(call) = &c.call {
                            let focus = call.focus.clone();
                            window.focus(&focus, cx)
                        }
                        c.tap(cx)
                    }))
                    .child(waves(loud, calm, dye, &l)),
            )
            .child(
                row()
                    .w_full()
                    .pl(u(20.))
                    .pr(u(12.))
                    .pb(u(12.))
                    .gap(u(6.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(u(1.))
                            .child(
                                swap("turn", what, l.fg)
                                    .size(14.)
                                    .weight(FontWeight::BOLD)
                                    .shines(calm == Calm::Works),
                            )
                            .child(
                                swap("detail", detail, l.muted)
                                    .size(12.)
                                    .weight(FontWeight::MEDIUM),
                            ),
                    )
                    .when(busy && !slim, |d| {
                        d.child(
                            small("stop", "player-stop", "stop the answer")
                                .on_click(to.does(|t, d, _| t.stop(d))),
                        )
                    })
                    .child(hold.on_click(cx.listener(move |c, _, _, cx| c.rest(!held, cx))))
                    .child(
                        small("end", "x", "end the talk")
                            .on_click(cx.listener(|c, _, w, cx| c.hang_up(w, cx))),
                    ),
            )
            .into_any_element()
    }
}
/// What is still heard or said for a chat ends with it.
pub fn hush(
    id: TalkId,
    called: bool,
    ear: &Entity<super::Ear>,
    mouth: &Entity<super::Mouth>,
    cx: &mut App,
) {
    ear.update(cx, |e, cx| {
        if e.stage(id).is_some() {
            e.cancel(cx)
        }
    });
    mouth.update(cx, |m, cx| {
        if m.of(id).is_some() {
            m.end(cx)
        }
        if called {
            m.cool()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::ends;
    #[test]
    fn a_good_bye_ends_it_and_a_question_does_not() {
        for t in [
            "Всё, пока!",
            "Хватит.",
            "That's all.",
            "That’s all",
            "Спасибо, это все",
        ] {
            assert!(ends(t), "{t}")
        }
        for t in [
            "Пока не трогай это",
            "Хватит ли памяти?",
            "that's all wrong",
            "",
        ] {
            assert!(!ends(t), "{t}")
        }
    }
}
