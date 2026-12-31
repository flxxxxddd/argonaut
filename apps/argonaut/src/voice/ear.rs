//! Who listens: one at a time for all chats, and the one that has started it gets the words.
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use argonaut_client::TalkId;
use argonaut_voice::{Mic, Stop, hear, model};
use gpui::{AppContext, Context, EventEmitter, Task};

/// How often it is asked how loud it is, and how many of the answers are drawn.
const TICK: Duration = Duration::from_millis(60);
pub const BARS: usize = 56;
/// A forgotten one must not listen on.
const LONGEST: Duration = Duration::from_secs(300);

/// What it tells the chats.
pub enum Said {
    Words { who: TalkId, text: String },
    Failed { who: TalkId, what: String },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Listens,
    Writes,
}
/// The file that whisper knows everything from.
#[derive(Clone, Debug, PartialEq)]
pub enum Model {
    None,
    /// so much of it is here, from 0 to 1
    Comes(f32),
    Here,
    Failed(String),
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
            model: if model::find().is_some() {
                Model::Here
            } else {
                Model::None
            },
            loads: None,
        }
    }
}
/// Quiet sounds are drawn higher than they are.
fn high(level: f32) -> f32 {
    (level.powf(0.55) * 1.25).min(1.)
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
    /// `names` are words that are likely, it spells them right then.
    pub fn start(&mut self, who: TalkId, lang: &str, names: String, cx: &mut Context<Self>) {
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
        let Some(run) = &self.run else { return false };
        let Some(mic) = &run.mic else { return false };
        if mic.broken() {
            self.fail("dictation stopped, the microphone is gone".into(), cx);
            return false;
        }
        self.wave.push_back(high(mic.level()));
        if self.wave.len() > BARS {
            self.wave.pop_front();
        }
        cx.notify();
        if run.since.elapsed() >= LONGEST {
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
        let far = Arc::new(AtomicU32::new(0));
        let loads = cx.background_spawn({
            let far = far.clone();
            async move {
                model::get(|p| {
                    far.store(p.to_bits(), Ordering::Relaxed);
                    // nobody waits for it any more
                    Arc::strong_count(&far) > 1
                })
            }
        });
        let shows = cx.spawn(async move |this, cx| {
            let tells = async {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    let p = f32::from_bits(far.load(Ordering::Relaxed));
                    let still = this.update(cx, |e: &mut Self, cx| {
                        e.model = Model::Comes(p);
                        cx.notify()
                    });
                    if still.is_err() {
                        break;
                    }
                }
            };
            let done = futures_lite::future::or(async { Some(loads.await) }, async {
                tells.await;
                None
            })
            .await;
            this.update(cx, |e, cx| {
                e.model = match done {
                    Some(Err(why)) => Model::Failed(why),
                    _ => Model::Here,
                };
                cx.notify()
            })
            .ok();
        });
        self.loads = Some(shows);
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_whisper_is_seen() {
        assert_eq!(high(0.), 0.);
        assert!(high(0.01) > 0.09 && high(0.1) > 0.3);
        assert_eq!(high(0.9), 1.);
    }
}
