//! Who listens: one at a time for all chats, and the one that has started it gets the words.
use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_client::TalkId;
use argonaut_voice::{Mic, Stop, hear, model};
use gpui::{AppContext, Context, EventEmitter, Task};

use super::{
    hark::{Hark, Hears},
    high,
    model::{Model, comes},
};

/// How often it is asked how loud it is, and how many of the answers are drawn.
const TICK: Duration = Duration::from_millis(60);
pub const BARS: usize = 56;
/// A forgotten one must not listen on.
const LONGEST: Duration = Duration::from_secs(300);
/// A word has begun a little before it is known to be one.
const BEFORE: Duration = Duration::from_millis(700);

/// What it tells the chats.
pub enum Said {
    Words {
        who: TalkId,
        text: String,
    },
    Failed {
        who: TalkId,
        what: String,
    },
    /// it has listened by itself, and nobody has spoken for a long time
    Nobody(TalkId),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Listens,
    Writes,
}
struct Run {
    who: TalkId,
    stage: Stage,
    since: Instant,
    mic: Option<Mic>,
    /// it was let go before the microphone was open
    hasty: bool,
    lang: String,
    names: String,
    /// it finds out by itself when somebody has ended
    hark: Option<Hark>,
    stop: Arc<Stop>,
    /// opens the microphone, and writes down later
    works: Task<()>,
    ticks: Option<Task<()>>,
}
pub struct Ear {
    run: Option<Run>,
    /// how loud it was, from 0 to 1, the newest last
    pub wave: VecDeque<f32>,
    pub model: Model,
    loads: Option<Task<()>>,
}
impl EventEmitter<Said> for Ear {}
impl Default for Ear {
    fn default() -> Self {
        Self {
            run: None,
            wave: VecDeque::new(),
            model: Model::of(model::find().is_some()),
            loads: None,
        }
    }
}
impl Ear {
    pub fn on(&self) -> bool {
        self.run.is_some()
    }
    /// What it does for this chat.
    pub fn stage(&self, who: TalkId) -> Option<Stage> {
        self.run.as_ref().filter(|r| r.who == who).map(|r| r.stage)
    }
    pub fn clock(&self) -> String {
        let s = self.run.as_ref().map_or(0, |r| r.since.elapsed().as_secs());
        format!("{}:{:02}", s / 60, s % 60)
    }
    /// `names` are words that are likely, it spells them right then. `alone`: nobody presses a button at the end.
    pub fn start(
        &mut self,
        who: TalkId,
        lang: &str,
        names: String,
        alone: bool,
        cx: &mut Context<Self>,
    ) {
        if self.on() {
            return;
        }
        let opens = cx.background_spawn(async { Mic::open() });
        let works = cx.spawn(async move |this, cx| {
            let mic = opens.await;
            this.update(cx, |e, cx| e.opened(mic, cx)).ok();
        });
        self.wave.clear();
        self.run = Some(Run {
            who,
            stage: Stage::Listens,
            since: Instant::now(),
            mic: None,
            hasty: false,
            lang: lang.into(),
            names,
            hark: alone.then(|| Hark::new(Instant::now())),
            stop: Arc::default(),
            works,
            ticks: None,
        });
        cx.notify()
    }
    fn opened(&mut self, mic: Result<Mic, String>, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        match mic {
            Ok(m) => run.mic = Some(m),
            Err(e) => return self.fail(e, cx),
        }
        run.since = Instant::now();
        if run.hasty {
            return self.finish(cx);
        }
        run.ticks = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !this.update(cx, |e, cx| e.tick(cx)).unwrap_or(false) {
                    break;
                }
            }
        }))
    }
    /// False when it is over.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(run) = &mut self.run else {
            return false;
        };
        let Some(mic) = &run.mic else { return false };
        if mic.broken() {
            self.fail("dictation stopped, the microphone is gone".into(), cx);
            return false;
        }
        let level = mic.level();
        self.wave.push_back(high(level));
        if self.wave.len() > BARS {
            self.wave.pop_front();
        }
        cx.notify();
        match run.hark.as_mut().map(|h| h.hear(level, Instant::now())) {
            None => {}
            // what is said in a room before it is for us is not kept
            Some(Hears::Nothing) => {
                mic.forget(BEFORE);
                run.since = Instant::now()
            }
            Some(Hears::Speech) => {}
            Some(Hears::End) => {
                self.finish(cx);
                return false;
            }
            Some(Hears::Nobody) => {
                let who = run.who;
                self.cancel(cx);
                cx.emit(Said::Nobody(who));
                return false;
            }
        }
        let long = |r: &Run| r.since.elapsed() >= LONGEST;
        if self.run.as_ref().is_some_and(long) {
            self.finish(cx);
            return false;
        }
        true
    }
    /// It was all said, now it is written down.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.run else { return };
        if run.stage == Stage::Writes {
            return;
        }
        let Some(mic) = run.mic.take() else {
            run.hasty = true;
            return;
        };
        run.stage = Stage::Writes;
        let (lang, names, stop) = (run.lang.clone(), run.names.clone(), run.stop.clone());
        let writes = cx.background_spawn(async move { hear(&mic.finish(), &lang, &names, &stop) });
        run.works = cx.spawn(async move |this, cx| {
            let text = writes.await;
            this.update(cx, |e, cx| match text {
                Ok(text) => {
                    // this very task runs in it, so it may only go at the end
                    if let Some(run) = e.run.take() {
                        cx.emit(Said::Words { who: run.who, text });
                        run.works.detach()
                    }
                    cx.notify()
                }
                Err(what) => e.fail(what, cx),
            })
            .ok();
        });
        cx.notify()
    }
    fn fail(&mut self, what: String, cx: &mut Context<Self>) {
        if let Some(run) = self.run.take() {
            cx.emit(Said::Failed { who: run.who, what });
            run.works.detach();
            if let Some(t) = run.ticks {
                t.detach()
            }
        }
        cx.notify()
    }
    /// Nothing of it is kept.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = self.run.take() {
            run.stop.stop();
            // it ends its thread, and that takes a moment
            if let Some(mic) = run.mic {
                cx.background_spawn(async move { drop(mic) }).detach()
            }
        }
        cx.notify()
    }

    /// As if somebody spoke, for pictures.
    #[cfg(feature = "shots")]
    pub fn pretend(&mut self, who: TalkId, stage: Stage, wave: Vec<f32>, cx: &mut Context<Self>) {
        self.wave = wave.into();
        self.run = Some(Run {
            who,
            stage,
            since: Instant::now() - Duration::from_secs(7),
            mic: None,
            hasty: false,
            lang: String::new(),
            names: String::new(),
            hark: None,
            stop: Arc::default(),
            works: Task::ready(()),
            ticks: None,
        });
        cx.notify()
    }

    // ── the model ──
    pub fn get(&mut self, cx: &mut Context<Self>) {
        if matches!(self.model, Model::Comes(_) | Model::Here) {
            return;
        }
        self.model = Model::Comes(0.);
        self.loads = Some(comes(|on| model::get(on), |e, m| e.model = m, cx));
        cx.notify()
    }
}
