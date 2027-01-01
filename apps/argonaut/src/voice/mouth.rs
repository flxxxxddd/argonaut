//! Who reads aloud: one voice for all chats. A chat gives it sentences, and hears back which one is heard right now.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use argonaut_client::{TalkId, protocol::Text};
use argonaut_ui::motion;
use argonaut_voice::{
    Speaker, voices,
    wire::{Order, Ring, Told},
};
use gpui::{Context, EventEmitter, Task};

use super::{
    lines::Line,
    model::{Model, comes},
};
use crate::talk::rows::RowKey;

/// How many of the last moments are drawn.
pub const BARS: usize = 24;

pub const NEW: Duration = Duration::from_millis(900);

/// What it tells the chats.
pub enum Read {
    /// all of it was read
    Over(TalkId),
    Failed {
        who: TalkId,
        what: String,
    },
}
/// How it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct How {
    pub voice: String,
    pub speed: f32,
    /// the language of the user, empty when nobody knows
    pub lang: String,
}
/// A sentence, and the line of the talk that it stands in.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub row: RowKey,
    pub line: Line,
}
/// The sentence that is heard.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub at: usize,
    begun: Instant,
    ms: f32,
    /// how far it was when it was held, in milliseconds
    held: Option<f32>,
    /// it is over, and its light goes
    over: Option<Instant>,
}
impl Now {
    fn new(at: usize, ms: u32) -> Self {
        Self {
            at,
            begun: motion::now(),
            ms: ms.max(1) as f32,
            held: None,
            over: None,
        }
    }
    fn gone(&self) -> f32 {
        let end = self.over.unwrap_or_else(motion::now);
        self.held
            .unwrap_or(end.duration_since(self.begun).as_secs_f32() * 1000.)
    }
    /// How much of it was heard, and how much of its light there is.
    pub fn light(&self) -> (f32, f32) {
        let come = motion::after(self.begun, 0., 180., motion::Ease::Out);
        let gone = self
            .over
            .map_or(0., |t| motion::after(t, 0., 260., motion::Ease::Linear));
        ((self.gone() / self.ms).min(1.), come * (1. - gone))
    }
    fn hold(&mut self, on: bool) {
        match (on, self.held) {
            (true, None) => self.held = Some(self.gone()),
            (false, Some(ms)) => {
                let back = Duration::from_secs_f32(ms / 1000.);
                self.begun = motion::now().checked_sub(back).unwrap_or(self.begun);
                self.held = None
            }
            _ => {}
        }
    }
}
pub struct Run {
    pub who: TalkId,
    pub chat: Text,
    /// the answer that is read
    pub message: Text,
    pub lines: Vec<Said>,
    pub now: Option<Now>,
    /// where it goes, until that is heard
    to: Option<usize>,
    /// the one before it, while its light goes
    pub before: Option<Now>,
    pub paused: bool,
    /// more may come
    pub live: bool,
    /// all that is here was read
    quiet: bool,
    /// the talk goes along with the voice
    pub along: bool,
    /// the number of its first sentence for the one who reads
    first: u64,
    since: Instant,
}
impl Run {
    /// The sentence that is heard, or the one that will be in a moment.
    pub fn place(&self) -> Option<usize> {
        self.to.or(self.now.map(|n| n.at))
    }
    /// It has just begun. The word that an answer is on its way can come a little after the answer.
    pub fn is_new(&self) -> bool {
        self.since.elapsed() < NEW
    }
    /// Something is heard, or will be in a moment.
    pub fn sounds(&self) -> bool {
        !self.quiet && !self.lines.is_empty()
    }
}
#[derive(Default)]
pub struct Mouth {
    speaker: Option<(Speaker, Task<()>)>,
    run: Option<Run>,
    /// it stays awake between two answers
    warm: bool,
    /// only a sample is heard
    tries: bool,
    /// why the last sample was not
    pub trouble: Option<String>,
    next: u64,
    pub wave: VecDeque<f32>,
    pub model: Option<Model>,
    loads: Option<Task<()>>,
}
impl EventEmitter<Read> for Mouth {}

impl Mouth {
    pub fn model(&self) -> Model {
        let here = || Model::of(voices::find().is_some());
        self.model.clone().unwrap_or_else(here)
    }
    /// What it reads for this chat.
    pub fn of(&self, who: TalkId) -> Option<&Run> {
        self.run.as_ref().filter(|r| r.who == who)
    }
    pub fn reads(&self, message: &str) -> bool {
        self.run.as_ref().is_some_and(|r| *r.message == *message)
    }
    pub fn paused(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.paused)
    }
    pub fn loud(&self) -> f32 {
        self.wave.back().copied().unwrap_or_default()
    }
    fn tell(&self, o: Order) {
        if let Some((s, _)) = &self.speaker {
            s.tell(o)
        }
    }
    fn wake(&mut self, how: &How, cx: &mut Context<Self>) -> Result<(), String> {
        if self.speaker.is_none() {
            let (says, hears) = async_channel::unbounded();
            let s = Speaker::start(move |t| says.send_blocking(t).is_ok())?;
            let task = cx.spawn(async move |this, cx| {
                while let Ok(t) = hears.recv().await {
                    if this.update(cx, |m, cx| m.told(t, cx)).is_err() {
                        break;
                    }
                }
            });
            self.speaker = Some((s, task))
        }
        self.how(how);
        Ok(())
    }
    fn how(&self, how: &How) {
        self.tell(Order::How {
            voice: Some(how.voice.clone()),
            speed: Some(how.speed),
            lang: Some(how.lang.clone()),
        })
    }
    /// Begins with an answer. What was read before is not any more.
    pub fn start(
        &mut self,
        who: TalkId,
        chat: Text,
        message: Text,
        how: &How,
        cx: &mut Context<Self>,
    ) {
        // what it has still to say of the last one is not wanted, and it has no way to forget
        if self.run.take().is_some() {
            self.speaker = None
        }
        self.wave.clear();
        self.trouble = None;
        if let Err(what) = self.wake(how, cx) {
            cx.emit(Read::Failed { who, what });
            return cx.notify();
        }
        self.run = Some(Run {
            who,
            chat,
            message,
            lines: vec![],
            now: None,
            to: None,
            before: None,
            paused: false,
            live: true,
            quiet: true,
            along: true,
            first: self.next,
            since: Instant::now(),
        });
        cx.notify()
    }
    /// More of it has come.
    pub fn more(&mut self, lines: Vec<Said>, live: bool, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        run.live = live;
        for l in lines {
            let id = run.first + run.lines.len() as u64;
            if let Some((s, _)) = &self.speaker {
                s.tell(Order::Say {
                    id,
                    text: l.line.say.clone(),
                    rest: l.line.rest,
                })
            }
            self.next = id + 1;
            run.quiet = false;
            run.lines.push(l)
        }
        self.rests(cx);
        cx.notify()
    }
    /// Nothing is left to read, and nothing more comes.
    fn rests(&mut self, cx: &mut Context<Self>) {
        let over = |r: &mut Run| !r.live && r.quiet;
        if let Some(r) = self.run.take_if(over) {
            if !self.warm {
                self.speaker = None
            }
            cx.emit(Read::Over(r.who))
        }
    }
    fn told(&mut self, t: Told, cx: &mut Context<Self>) {
        // a sentence of an answer that is not read any more has a smaller number
        let at = |run: &Run, id: u64| {
            let i = id.checked_sub(run.first)? as usize;
            (i < run.lines.len()).then_some(i)
        };
        match t {
            Told::Begins { id, ms } => {
                let Some(run) = &mut self.run else { return };
                let Some(i) = at(run, id) else { return };
                // one that was on its way when somebody went further is not it
                run.to.take_if(|to| i >= *to);
                let mut new = Now::new(i, ms);
                if run.paused {
                    new.hold(true)
                }
                if let Some(mut was) = run.now.replace(new) {
                    was.over.get_or_insert_with(motion::now);
                    run.before = Some(was)
                }
            }
            Told::Ends(id) => {
                let Some(run) = &mut self.run else { return };
                let Some(i) = at(run, id) else { return };
                if let Some(now) = run.now.as_mut().filter(|n| n.at == i) {
                    now.over = Some(motion::now())
                }
            }
            Told::Loud(n) => {
                self.wave.push_back(super::high(n));
                if self.wave.len() > BARS {
                    self.wave.pop_front();
                }
            }
            Told::Quiet => {
                self.wave.clear();
                if let Some(run) = &mut self.run {
                    run.quiet = true;
                    run.to = None
                }
                if std::mem::take(&mut self.tries) && self.run.is_none() && !self.warm {
                    self.speaker = None
                }
                self.rests(cx)
            }
            Told::Failed(what) => {
                match self.run.take() {
                    Some(r) => cx.emit(Read::Failed { who: r.who, what }),
                    None if self.tries => self.trouble = Some(what),
                    None => {}
                }
                self.tries = false;
                // this runs in its task, so it may only go at the end
                if let Some((s, task)) = self.speaker.take() {
                    drop(s);
                    task.detach()
                }
            }
        }
        cx.notify()
    }
    pub fn pause(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        run.paused = on;
        if let Some(n) = &mut run.now {
            n.hold(on)
        }
        self.tell(Order::Pause(on));
        cx.notify()
    }
    /// Another speed, heard at once: what was made ahead is made anew.
    pub fn faster(&mut self, how: &How, cx: &mut Context<Self>) {
        self.how(how);
        let Some(run) = self.run.as_ref().filter(|r| r.sounds()) else {
            return;
        };
        let Some(now) = run.now else { return };
        // most of this one was heard
        let next = now.at + usize::from(now.light().0 > 0.6);
        let to = run.to.unwrap_or(next);
        if to < run.lines.len() {
            self.tell(Order::From(run.first + to as u64))
        }
        cx.notify()
    }
    /// The talk goes along with the voice, or stays where the user has put it.
    pub fn along(&mut self, on: bool) {
        if let Some(r) = &mut self.run {
            r.along = on
        }
    }
    /// A word with a voice that could be chosen.
    pub fn sample(&mut self, text: &str, how: &How, cx: &mut Context<Self>) {
        self.end(cx);
        self.speaker = None;
        self.trouble = self.wake(how, cx).err();
        self.tell(Order::Say {
            id: self.next,
            text: text.into(),
            rest: 200,
        });
        self.next += 1;
        self.tries = self.trouble.is_none()
    }
    /// To the sentence before, or the next one.
    pub fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(run) = &self.run else { return };
        let last = run.lines.len().saturating_sub(1);
        let (Some(at), Some(now)) = (run.place(), run.now) else {
            return;
        };
        // back in the middle of a sentence is to its beginning
        let inside = by < 0 && now.over.is_none() && now.gone() > 1400.;
        let to = at as isize + if inside { 0 } else { by };
        self.go(to.clamp(0, last as isize) as usize, cx)
    }
    pub fn go(&mut self, to: usize, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        if to >= run.lines.len() {
            return;
        }
        run.quiet = false;
        run.along = true;
        run.to = Some(to);
        if let Some(n) = &mut run.now {
            n.over.get_or_insert_with(motion::now);
        }
        let (id, paused) = (run.first + to as u64, std::mem::take(&mut run.paused));
        self.tell(Order::From(id));
        if paused {
            self.tell(Order::Pause(false))
        }
        cx.notify()
    }
    /// It is silent at once.
    pub fn end(&mut self, cx: &mut Context<Self>) {
        let was = self.run.take();
        self.wave.clear();
        if let Some(r) = was {
            self.speaker = None;
            cx.emit(Read::Over(r.who))
        }
        cx.notify()
    }
    /// Awake for a talk without hands: the next answer begins sooner.
    pub fn warm(&mut self, how: &How, cx: &mut Context<Self>) -> Result<(), String> {
        self.warm = true;
        self.wake(how, cx)
    }
    pub fn cool(&mut self) {
        self.warm = false;
        if self.run.is_none() {
            self.speaker = None
        }
    }
    pub fn ring(&mut self, r: Ring, how: &How, cx: &mut Context<Self>) {
        if self.wake(how, cx).is_ok() {
            self.tell(Order::Ring(r))
        }
    }
    pub fn get(&mut self, cx: &mut Context<Self>) {
        if matches!(self.model(), Model::Comes(_) | Model::Here) {
            return;
        }
        self.model = Some(Model::Comes(0.));
        self.loads = Some(comes(
            |on| voices::get(on),
            |m, now| m.model = Some(now),
            cx,
        ));
        cx.notify()
    }

    /// As if it was heard, for pictures: the sentence, and how far in it.
    #[cfg(feature = "shots")]
    pub fn pretend(&mut self, run: (TalkId, Text, Text), lines: Vec<Said>, at: usize, part: f32) {
        let mut now = Now::new(at, 4000);
        now.begun = motion::now() - Duration::from_millis(600);
        now.held = Some(4000. * part);
        self.model = Some(Model::Here);
        self.wave = (0..BARS)
            .map(|i| super::high(0.05 + 0.3 * ((i * 7 % 11) as f32 / 11.)))
            .collect();
        self.run = Some(Run {
            who: run.0,
            chat: run.1,
            message: run.2,
            lines,
            now: Some(now),
            to: None,
            before: None,
            paused: false,
            live: true,
            quiet: false,
            along: true,
            first: 0,
            since: Instant::now(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{super::lines::lines, *};
    use argonaut_client::Desk;
    use gpui::{AppContext, TestAppContext};

    #[gpui::test]
    fn quick_steps_add_up_before_anything_is_heard(cx: &mut TestAppContext) {
        let mouth = cx.new(|_| Mouth::default());
        mouth.update(cx, |m, cx| {
            let said = lines("All of it is done, and nothing is left.", true);
            m.run = Some(Run {
                who: Desk::new("t").front().id,
                chat: "aa".into(),
                message: "m".into(),
                lines: (0..6)
                    .map(|_| Said {
                        row: ("m".into(), 0),
                        line: said[0].clone(),
                    })
                    .collect(),
                now: None,
                to: None,
                before: None,
                paused: false,
                live: true,
                quiet: false,
                along: true,
                first: 0,
                since: Instant::now(),
            });
            let at = |m: &Mouth| m.run.as_ref().and_then(Run::place);
            let begins = |id| Told::Begins { id, ms: 2000 };
            m.told(begins(0), cx);
            m.step(1, cx);
            m.step(1, cx);
            assert_eq!(at(m), Some(2));
            // this one was on its way already
            m.told(begins(1), cx);
            assert_eq!(at(m), Some(2));
            m.told(begins(2), cx);
            m.told(begins(3), cx);
            assert_eq!(at(m), Some(3));
            // it has just begun, so back is to the one before, and never before the first
            for to in [2, 1, 0, 0] {
                m.step(-1, cx);
                assert_eq!(at(m), Some(to));
            }
        });
    }
}
