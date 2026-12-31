//! New versions of this program: they are looked for and loaded while one works, and put in its place when it ends.
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use argonaut_update::{FEED, KEY, Place, Ready, Why, look};
use gpui::{AppContext, Context, Task, WeakEntity};

use crate::host::Host;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Not right at the start, there is enough to do then.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    /// nobody has looked yet
    #[default]
    Quiet,
    Looks,
    Newest,
    /// so much of it is here, from 0 to 1
    Comes(String, f32),
    Ready(String),
    Failed(String),
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Waits(String),
    Here,
}
pub struct Renew {
    place: Result<Place, Why>,
    pub stage: Stage,
    /// this one is new here: it can be said once
    pub fresh: bool,
    /// what was said was put away
    pub hidden: bool,
    ready: Option<Ready>,
    work: Task<()>,
    _clock: Task<()>,
}
impl Default for Renew {
    fn default() -> Self {
        Self {
            place: Err(Why::Others),
            stage: Stage::Quiet,
            fresh: false,
            hidden: false,
            ready: None,
            work: Task::ready(()),
            _clock: Task::ready(()),
        }
    }
}
fn place() -> Result<Place, Why> {
    std::env::current_exe()
        .map_err(|_| Why::Others)
        .and_then(|p| Place::of(&p))
}
/// The engine under a name that is still right when the next version is here. `now` is the one we have.
pub fn engine(now: &Path) -> PathBuf {
    let name = now.file_name().unwrap_or(now.as_os_str());
    let beside = place().ok().map(|p| p.programs().join(name));
    beside
        .filter(|b| {
            std::fs::canonicalize(b).is_ok_and(|b| Some(b) == std::fs::canonicalize(now).ok())
        })
        .unwrap_or(now.into())
}
/// Who hands the files out in another place says so in `ARGONAUT_FEED`. They are signed all the same.
fn feed() -> String {
    std::env::var("ARGONAUT_FEED").unwrap_or(FEED.into())
}
/// Where one reads what is new in a version.
pub fn page(version: &str) -> String {
    format!("{}/releases/tag/v{version}", env!("CARGO_PKG_REPOSITORY"))
}

impl Renew {
    /// `was` is the version that was here the last time.
    pub fn start(&mut self, was: &str, host: WeakEntity<Host>, cx: &mut Context<Self>) {
        self.place = place();
        self.fresh = !was.is_empty() && argonaut_update::newer(VERSION, was);
        if self.place.is_err() {
            return;
        }
        self._clock = cx.spawn(async move |this, cx| {
            let mut wait = FIRST;
            loop {
                cx.background_executor().timer(wait).await;
                wait = EVERY;
                let Ok(on) = host.read_with(cx, |h, _| h.prefs().updates) else {
                    break;
                };
                if on && this.update(cx, |r, cx| r.look(cx)).is_err() {
                    break;
                }
            }
        })
    }
    /// What there is to say in passing: the version that waits, or that this one is new.
    pub fn news(&self) -> Option<News> {
        match &self.stage {
            Stage::Ready(v) => Some(News::Waits(v.clone())),
            _ => self.fresh.then_some(News::Here),
        }
    }
    /// Why it does not renew itself.
    pub fn why(&self) -> Option<Why> {
        self.place.as_ref().err().copied()
    }
    /// Whether there is something newer. It is loaded at once.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let Ok(place) = self.place.clone() else {
            return;
        };
        if matches!(
            self.stage,
            Stage::Looks | Stage::Comes(..) | Stage::Ready(_)
        ) {
            return;
        }
        self.stage = Stage::Looks;
        self.work = cx.spawn(async move |this, cx| {
            let looks = cx.background_spawn(async { look(&feed(), &KEY, VERSION) });
            let new = match looks.await {
                Ok(Some(new)) => new,
                Ok(None) => return Self::to(&this, cx, Stage::Newest),
                Err(why) => return Self::to(&this, cx, Stage::Failed(why)),
            };
            let version = new.version.clone();
            let far = Arc::new(AtomicU32::new(0));
            let loads = cx.background_spawn({
                let far = far.clone();
                async move {
                    place.bring(&new, |p| {
                        far.store(p.to_bits(), Ordering::Relaxed);
                        // nobody waits for it any more
                        Arc::strong_count(&far) > 1
                    })
                }
            });
            let tells = async {
                loop {
                    let p = f32::from_bits(far.load(Ordering::Relaxed));
                    Self::to(&this, cx, Stage::Comes(version.clone(), p));
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await
                }
            };
            let done = futures_lite::future::or(loads, tells).await;
            this.update(cx, |r, cx| {
                r.hidden = false;
                r.stage = match done {
                    Ok(ready) => {
                        r.ready = Some(ready);
                        Stage::Ready(version)
                    }
                    Err(why) => Stage::Failed(why),
                };
                cx.notify()
            })
            .ok();
        });
        cx.notify()
    }
    fn to(this: &WeakEntity<Self>, cx: &mut gpui::AsyncApp, stage: Stage) {
        this.update(cx, |r, cx| {
            r.stage = stage;
            cx.notify()
        })
        .ok();
    }
    /// The next start is the new one.
    pub fn put(&mut self) -> Result<(), String> {
        match self.ready.take() {
            Some(ready) => ready.put().map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }
    /// Now, and not when the window is closed.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if let Err(why) = self.put() {
            self.stage = Stage::Failed(why);
            return cx.notify();
        }
        if let Ok(place) = &self.place {
            cx.set_restart_path(place.start());
            // what it was started with belongs to that start
            cx.set_restart_arguments(vec![]);
            cx.defer(|cx| cx.restart())
        }
    }
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.hidden = true;
        cx.notify()
    }
    /// As if it had been installed by itself, for pictures.
    #[cfg(feature = "shots")]
    pub fn pretend(&mut self, stage: Stage, fresh: bool, cx: &mut Context<Self>) {
        self.place = Ok(Place::Versions("/nowhere".into()));
        (self.stage, self.fresh, self.hidden) = (stage, fresh, false);
        cx.notify()
    }
}
