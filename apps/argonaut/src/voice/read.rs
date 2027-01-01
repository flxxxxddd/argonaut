//! An answer that is read aloud: its sentences go to the voice as they come, the one that is heard has a light, and the
//! talk goes along with it.
use std::rc::Rc;

use argonaut_client::protocol::{Role, Text};
use argonaut_ui::{
    motion::{Ease, key},
    words::{Aloud, Spot},
    *,
};
use gpui::{prelude::*, *};

use super::{
    lines::{Line, lines},
    model::Model,
    mouth::{NEW, Read, Run, Said},
};
use crate::{
    column::Column,
    talk::{
        lag::MOST,
        rows::{Is, Row},
        seek::Glide,
    },
};

/// How fast it can read, one after the other.
pub const PACES: [f32; 5] = [1., 1.2, 1.45, 1.75, 0.85];

/// What of an answer can be read, and is not here yet. `known` is the last that is.
fn fresh(rows: &[Row], message: &str, whole: bool, known: Option<&Said>) -> Vec<Said> {
    let mine: Vec<&Row> = rows.iter().filter(|r| *r.message.id == *message).collect();
    let mut out = vec![];
    for (i, r) in mine.iter().enumerate() {
        let Some(p) = r.part.as_ref().filter(|_| r.is == Is::Text) else {
            continue;
        };
        let (row, whole) = (r.key(), whole || i + 1 < mine.len());
        let after = |l: &Line| {
            known.is_none_or(|k| {
                (row.1, l.order, l.at.start) > (k.row.1, k.line.order, k.line.at.start)
            })
        };
        let all = lines(&p.text, whole).into_iter().filter(after);
        out.extend(all.map(|line| Said {
            row: row.clone(),
            line,
        }))
    }
    out
}

impl Column {
    /// The voice has to be here first, and where it is to be had.
    pub(super) fn wants_voice(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let here = self.mouth(cx).read(cx).model() == Model::Here;
        if !here {
            self.act(cx, |t, _, now| {
                t.hint("get the voice first, it stays on this computer", now)
            });
            self.page(window, cx, |p, w, cx| {
                p.setting("window", "the voice", w, cx)
            })
        }
        !here
    }
    pub(super) fn mouth(&self, cx: &App) -> Entity<super::Mouth> {
        self.host.read(cx).mouth.clone()
    }
    /// Reads this answer, or ends it. Without an id it is the last one.
    pub fn read_aloud(&mut self, id: Option<Text>, window: &mut Window, cx: &mut Context<Self>) {
        let mouth = self.mouth(cx);
        let now = mouth.read(cx).of(self.id).map(|r| r.message.clone());
        let last = || {
            let mut all = self.talk(cx)?.messages.iter().rev();
            Some(all.find(|m| m.role == Role::Assistant)?.id.clone())
        };
        match (now, &id) {
            (Some(_), None) => return mouth.update(cx, |m, cx| m.end(cx)),
            (Some(n), Some(id)) if n == *id => return mouth.update(cx, |m, cx| m.end(cx)),
            _ => {}
        }
        let Some(id) = id.or_else(last) else {
            self.act(cx, |t, _, now| t.hint("nothing was said here yet", now));
            return;
        };
        if self.wants_voice(window, cx) {
            return;
        }
        self.begin_reading(id, cx);
        // it can be far above
        let first = self
            .mouth(cx)
            .read(cx)
            .of(self.id)
            .and_then(|r| r.lines.first().cloned());
        match first {
            Some(s) => self.bring_line(&s, cx),
            None if self.mouth(cx).read(cx).of(self.id).is_none() => {
                self.act(cx, |t, _, now| {
                    t.hint("there is nothing in it to read aloud", now)
                });
            }
            None => {}
        }
    }
    pub(super) fn begin_reading(&mut self, id: Text, cx: &mut Context<Self>) {
        let Some(chat) = self.talk(cx).map(|t| t.current.clone()) else {
            return;
        };
        let (who, how) = (self.id, self.host.read(cx).how());
        self.mouth(cx)
            .update(cx, |m, cx| m.start(who, chat, id, &how, cx));
        self.follow_voice(cx);
        // nothing else may come after which it could find out that this was all
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NEW).await;
            this.update(cx, |c, cx| c.follow_voice(cx)).ok();
        })
        .detach()
    }
    /// The answer has grown, or is another one.
    pub fn follow_voice(&mut self, cx: &mut Context<Self>) {
        self.read_by_itself(cx);
        let mouth = self.mouth(cx);
        let Some(run) = mouth.read(cx).of(self.id) else {
            return;
        };
        let Some(t) = self.talk(cx) else { return };
        // a chat gets its name with the first answer
        let other = t.current != run.chat && !run.chat.is_empty();
        let message = t.messages.iter().find(|m| m.id == run.message);
        let Some(m) = message.filter(|_| !other) else {
            return mouth.update(cx, |m, cx| m.end(cx));
        };
        let busy = t.busy(&self.host.read(cx).desk);
        let last = t.messages.last().is_some_and(|l| l.id == m.id);
        let live = last && m.took.is_none() && (busy || run.is_new());
        let mut new = fresh(&self.rows, &m.id, !live, run.lines.last());
        // who does not look at it has to hear that it went wrong
        let wrong = self.call.is_some() && !live && !m.error.is_empty();
        if wrong && run.live {
            new.push(Said {
                row: (m.id.clone(), usize::MAX),
                line: Line {
                    order: usize::MAX,
                    at: 0..0,
                    say: m.error.to_string(),
                    rest: 320,
                },
            })
        }
        if !new.is_empty() || live != run.live {
            mouth.update(cx, |m, cx| m.more(new, live, cx))
        }
    }
    /// Every answer, when the user wants that, or talks without hands. Only one that is seen to come.
    fn read_by_itself(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.talk(cx) else { return };
        let host = self.host.read(cx);
        let Some(m) = t.messages.last().filter(|m| m.role == Role::Assistant) else {
            // the first question of a chat: its answer is new
            if !t.messages.is_empty() {
                self.newest.get_or_insert_default();
            }
            return;
        };
        let (id, at) = (m.id.clone(), m.at);
        let wants = self.call.is_some() || host.prefs().aloud && self.stand.front;
        let mouth = host.mouth.read(cx);
        // the last one is heard to its end
        if self.call.is_some() && mouth.of(self.id).is_some_and(|r| r.message != id) {
            return;
        }
        let here = mouth.model() == Model::Here;
        // an answer that was there when the chat was opened is not news
        let Some(was) = self.newest.replace((id.clone(), at)) else {
            return;
        };
        if was.0 != id && at > was.1 && wants && here {
            self.begin_reading(id, cx)
        }
    }
    pub fn read(&mut self, e: &Read, cx: &mut Context<Self>) {
        if let Read::Failed { who, what } = e
            && *who == self.id
        {
            let what = what.clone();
            self.act(cx, |t, _, now| t.hint(what, now));
        }
    }
    /// The sentences of this line of the talk that have a light.
    pub(crate) fn voiced(&self, r: &Row, cx: &Context<Self>) -> Vec<Aloud> {
        let mouth = self.host.read(cx).mouth.read(cx);
        let Some(run) = mouth.of(self.id).filter(|_| r.is == Is::Text) else {
            return vec![];
        };
        let k = r.key();
        let one = |now: &super::mouth::Now, here: bool| {
            let s = run.lines.get(now.at).filter(|s| s.row == k)?;
            let (part, shown) = now.light();
            if shown <= 0. && !here {
                return None;
            }
            let me = cx.weak_entity();
            let at = now.at;
            Some(Aloud {
                order: s.line.order,
                at: s.line.at.clone(),
                part,
                shown,
                seen: here.then(|| -> words::Seen {
                    Rc::new(move |spot, window, cx| {
                        let me = me.clone();
                        window.defer(cx, move |window, cx| {
                            me.update(cx, |c, cx| c.goes_along(at, spot, window, cx))
                                .ok();
                        })
                    })
                }),
            })
        };
        let now = run.now.as_ref();
        if now.is_some() && !run.paused && run.sounds() {
            motion::steady()
        }
        let before = run.before.as_ref().and_then(|n| one(n, false));
        before
            .into_iter()
            .chain(now.and_then(|n| one(n, true)))
            .collect()
    }
    /// The sentence was drawn here. Whoever has gone somewhere else with the talk is not called back.
    fn goes_along(&mut self, at: usize, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let mouth = self.mouth(cx);
        let Some(run) = mouth.read(cx).of(self.id) else {
            return;
        };
        let along = run.along;
        self.voice_at = Some(at);
        if self.small {
            self.spot = along.then_some(spot.at);
            return;
        }
        let one = argonaut_ui::at(1., window);
        let room = self.list.viewport_bounds();
        // the one who holds it lies over the end
        let (top, low) = (room.top() + one * (MOST + 20.), room.bottom() - one * 64.);
        let inside = spot.at.top() >= top && spot.at.bottom() <= low;
        if self.glide.is_some() {
            return;
        }
        if inside {
            if !along {
                mouth.update(cx, |m, _| m.along(true))
            }
        } else if along {
            self.hold();
            let end = self.list.is_scrolled_to_end().unwrap_or(false);
            let by = spot.at.center().y - (top + (low - top) * 0.35);
            // there is nothing below the end
            if !(end && by > px(0.)) {
                self.glide = Some(Glide::by(by));
                cx.notify()
            }
        }
    }
    /// The wheel was turned: the talk stays where the user wants it, until the voice is there again.
    pub fn wheeled(&mut self, cx: &mut Context<Self>) {
        let mouth = self.mouth(cx);
        if mouth.read(cx).of(self.id).is_some_and(|r| r.along) {
            mouth.update(cx, |m, _| m.along(false))
        }
    }
    /// The talk goes to a sentence that is not drawn right now.
    pub(super) fn bring_line(&mut self, s: &Said, cx: &mut Context<Self>) {
        let Some(i) = self.rows.iter().position(|r| r.key() == s.row) else {
            return;
        };
        let seen = self.list.viewport_bounds();
        let drawn = self
            .list
            .bounds_for_item(i)
            .is_some_and(|b| b.bottom() > seen.top() + px(MOST) && b.top() < seen.bottom());
        if !drawn && !self.small {
            self.hold();
            self.list.scroll_to(ListOffset {
                item_ix: i,
                offset_in_item: px(0.),
            });
            self.list.scroll_by(-px(MOST + 30.))
        }
        cx.notify()
    }
    /// The next sentence can be in a line that is not drawn.
    pub fn voice_moved(&mut self, cx: &mut Context<Self>) {
        let mouth = self.mouth(cx);
        let reads = mouth.read(cx).of(self.id).is_some();
        if !std::mem::replace(&mut self.reads, reads) && !reads {
            return;
        }
        let next = mouth.read(cx).of(self.id).and_then(|r| {
            let now = r.now?;
            (r.along && self.voice_at != Some(now.at)).then(|| r.lines.get(now.at).cloned())?
        });
        if let Some(s) = next {
            self.bring_line(&s, cx)
        }
        cx.notify()
    }

    // ── what it is held with ──
    /// A pill over the end of the talk: whether it reads, how far it is, and the way out.
    pub fn player(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        // without hands there is a place of its own for it
        let on = self.call.is_none();
        let host = self.host.read(cx);
        let run = host.mouth.read(cx).of(self.id).filter(|_| on);
        let now = run.map(|r| (told(r), r.paused));
        let k = own(&"player".into(), window);
        let rise = motion::rise(
            key((k, "rise")),
            now.is_some(),
            (360., Ease::Back(1.5)),
            (170., Ease::In),
        );
        self.over = rise.clamp(0., 1.);
        if rise <= 0. {
            return None;
        }
        let l = look(cx);
        // it keeps its words while it goes
        let kept = window.use_keyed_state("player-kept", cx, |_, _| (String::new(), false));
        if let Some(now) = now.filter(|n| n != kept.read(cx)) {
            kept.update(cx, |k, _| *k = now)
        }
        let host = self.host.read(cx);
        let m = host.mouth.read(cx);
        let run = m.of(self.id);
        let (text, paused) = kept.read(cx).clone();
        let sounds = run.is_some_and(|r| !r.paused && r.sounds());
        let pace = host.prefs().pace;
        let slim = self.stand.wide < 430.;
        let wave: Vec<f32> = (0..5)
            .map(|i: usize| match m.wave.len().checked_sub(i * 2 + 1) {
                Some(at) if sounds => m.wave[at],
                _ => 0.,
            })
            .collect();
        let bars = [3, 1, 0, 2, 4].map(|i| {
            let high = motion::go(key((k, "bar", i)), 4. + 16. * wave[i], 110., Ease::Linear);
            div().w(u(3.)).h(u(high)).rounded(u(1.5)).bg(l.accent)
        });
        let small = |id: &'static str, sign: &'static str, about: &'static str| {
            btn(id).icon(sign, 15.).square(34.).bare().about(about)
        };
        let mouth = self.mouth(cx);
        let does = |f: fn(&mut super::Mouth, &mut Context<super::Mouth>)| {
            let mouth = mouth.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| mouth.update(cx, f)
        };
        let (hold, about) = match paused {
            true => ("player-play", "go on"),
            false => ("player-pause", "hold it"),
        };
        let line = swap("text", text, l.fg).size(12.);
        let w = motion::go(key((k, "text")), line.width(window) + 2., 200., Ease::Out);
        let back = cx.listener(|c, _, _, cx| {
            let m = c.mouth(cx);
            m.update(cx, |m, _| m.along(true));
            c.voice_at = None;
            c.voice_moved(cx)
        });
        Some(
            div()
                .relative()
                .top(u(18. * (1. - rise)))
                .opacity(rise.min(1.))
                .child(
                    frost(&l)
                        .id("player")
                        .occlude()
                        .h(u(44.))
                        .rounded(u(l.round(22.)))
                        .px(u(5.))
                        .flex()
                        .items_center()
                        .gap(u(1.))
                        .child(small("hold", hold, about).on_click(does(|m, cx| {
                            let on = m.paused();
                            m.pause(!on, cx)
                        })))
                        .child(
                            div()
                                .id("where")
                                .flex()
                                .items_center()
                                .h(u(34.))
                                .gap(u(10.))
                                .px(u(8.))
                                .cursor_pointer()
                                .on_click(back)
                                .child(
                                    row()
                                        .w(u(23.))
                                        .h(u(22.))
                                        .gap(u(2.))
                                        .justify_center()
                                        .children(bars),
                                )
                                .when(!slim, |d| d.child(div().w(u(w)).child(line))),
                        )
                        .child(
                            small("before", "player-skip-forward", "the sentence before")
                                .turned(180.)
                                .on_click(does(|m, cx| m.step(-1, cx))),
                        )
                        .child(
                            small("next", "player-skip-forward", "the next sentence")
                                .on_click(does(|m, cx| m.step(1, cx))),
                        )
                        .child(
                            btn("pace")
                                .high(34.)
                                .least(40.)
                                .pad(14.)
                                .font(12.)
                                .bare()
                                .text(times(pace))
                                .about("how fast it reads")
                                .on_click(cx.listener(|c, _, _, cx| c.next_pace(cx))),
                        )
                        .child(small("end", "x", "read no more").on_click(does(|m, cx| m.end(cx)))),
                )
                .into_any_element(),
        )
    }
    /// As if this sentence of the last answer was heard, for pictures.
    #[cfg(feature = "shots")]
    pub fn pretend_read(&mut self, at: usize, part: f32, paused: bool, cx: &mut Context<Self>) {
        let Some(t) = self.talk(cx) else { return };
        let Some(m) = t.messages.iter().rfind(|m| m.role == Role::Assistant) else {
            return;
        };
        let run = (self.id, t.current.clone(), m.id.clone());
        let all = fresh(&self.rows, &m.id, true, None);
        let line = all.get(at).cloned();
        self.mouth(cx).update(cx, |m, cx| {
            m.pretend(run, all, at, part);
            if paused {
                m.pause(true, cx)
            }
            cx.notify()
        });
        if let Some(l) = line {
            self.bring_line(&l, cx)
        }
    }
    fn next_pace(&mut self, cx: &mut Context<Self>) {
        let was = self.host.read(cx).prefs().pace;
        let at = PACES.iter().position(|p| (p - was).abs() < 0.01);
        let next = PACES[at.map_or(0, |i| (i + 1) % PACES.len())];
        self.host.update(cx, |h, cx| h.set(cx, |p| p.pace = next));
        let (how, mouth) = (self.host.read(cx).how(), self.mouth(cx));
        mouth.update(cx, |m, cx| m.faster(&how, cx))
    }
}
/// `1.2×`
pub fn times(pace: f32) -> String {
    format!("{}×", (pace * 100.).round() / 100.)
}
fn told(r: &Run) -> String {
    match r.place() {
        _ if r.lines.is_empty() => "waits for words".into(),
        None => "one moment".into(),
        // the agent works on, and says something later
        Some(_) if r.live && !r.sounds() => "waits for more".into(),
        Some(at) if r.live => format!("sentence {}", at + 1),
        Some(at) => format!("{} of {}", at + 1, r.lines.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::talk::rows::rows;
    use argonaut_client::{Desk, protocol::Line};
    use core::prelude::v1::test;

    fn desk(parts: &str) -> Desk {
        let mut d = Desk::new("t");
        d.up = true;
        d.take(Line::read(
            &format!(
                r#"{{"dialog":{{"id":"c","messages":[
            {{"id":"a","role":"user","at":1,"text":"Fix it"}},
            {{"id":"b","role":"assistant","at":2,"parts":[{parts}]}}]}}}}"#
            )
            .replace('\n', " "),
        ));
        d
    }
    fn say(all: &[Said]) -> Vec<(usize, &str)> {
        all.iter().map(|s| (s.row.1, &*s.line.say)).collect()
    }
    #[test]
    fn sentences_come_as_they_are_written_and_none_twice() {
        let first = r#"{"type":"text","text":"I will look at the files first. Then I"}"#;
        let some = fresh(&rows(desk(first).front()), "b", false, None);
        assert_eq!(say(&some), [(0, "I will look at the files first.")]);
        // a step has come, so the text before it has ended
        let more = r#"{"type":"text","text":"I will look at the files first. Then I change them."},
            {"type":"thinking","text":"hm, what now"},
            {"type":"tool","id":"1","name":"run_command","state":"done","command":"make"},
            {"type":"text","text":"All of the work is done now. Shall I"}"#;
        let d = desk(more);
        let new = fresh(&rows(d.front()), "b", false, some.last());
        assert_eq!(
            say(&new),
            [
                (0, "Then I change them."),
                (3, "All of the work is done now.")
            ]
        );
        let end = fresh(&rows(d.front()), "b", true, new.last());
        assert_eq!(say(&end), [(3, "Shall I")]);
        assert!(fresh(&rows(d.front()), "b", true, end.last()).is_empty());
        assert!(fresh(&rows(d.front()), "a", true, None).is_empty());
    }
    #[test]
    fn a_pace_is_short() {
        assert_eq!(times(1.), "1×");
        assert_eq!(times(1.45), "1.45×");
    }
}
