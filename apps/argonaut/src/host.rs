//! The one who has everything: the chats, the way to the engine, what the window remembers. Views read from here, and
//! all that they change goes through here, so nothing that the engine has to know is forgotten.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use argonaut_client::{
    Desk, News, Said, Shared, Talk, TalkId, Wire,
    protocol::{Line, Text},
};
use gpui::{App, AppContext, Context, Entity, EventEmitter, Task};

use crate::prefs::{Kept, Prefs};

pub struct Host {
    pub desk: Desk,
    wire: Option<Wire>,
    kept: Kept,
    /// the engine has answered at least once
    pub met: bool,
    due: Option<(Instant, Task<()>)>,
    saves: Option<Task<()>>,
    _hears: Option<Task<()>>,
}
impl EventEmitter<Said> for Host {}

impl Host {
    /// Without an engine: lines are fed by hand.
    pub fn alone(cx: &mut App) -> Entity<Host> {
        cx.new(|_| Host::with(Kept::default()))
    }
    fn with(kept: Kept) -> Self {
        // a command is never done twice under one name
        let client = format!(
            "window-{}-{}-",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis())
        );
        let mut desk = Desk::new(client);
        desk.quiet = kept.now.quiet;
        Host {
            desk,
            wire: None,
            kept,
            met: false,
            due: None,
            saves: None,
            _hears: None,
        }
    }
    /// `path` is the `PATH` for all that the engine starts, when ours is not the one of a terminal.
    pub fn start(kept: Kept, engine: PathBuf, path: Option<String>, cx: &mut App) -> Entity<Host> {
        cx.new(|cx| {
            let mut host = Host::with(kept);
            let (wire, news) = Wire::start(engine, path);
            host.wire = Some(wire);
            host._hears = Some(cx.spawn(async move |this, cx| {
                while let Ok(first) = news.recv().await {
                    let mut all = vec![first];
                    // what has come meanwhile is drawn at once
                    while let Ok(more) = news.try_recv() {
                        all.push(more)
                    }
                    if this.update(cx, |h: &mut Host, cx| h.hear(all, cx)).is_err() {
                        break;
                    }
                }
            }));
            host
        })
    }
    fn hear(&mut self, all: Vec<News>, cx: &mut Context<Self>) {
        for n in all {
            match n {
                News::Up => {
                    self.desk.up();
                    if !self.met {
                        let was = self.kept.now.opened.clone();
                        self.desk.reopen(&was)
                    }
                }
                News::Line(line) => {
                    self.met = true;
                    self.desk.take(line)
                }
                News::Down(why) => self.desk.down(why),
            }
        }
        self.after(cx)
    }
    /// One line of the engine, for pictures and tests.
    pub fn feed(&mut self, line: &str, cx: &mut Context<Self>) {
        self.desk.up = true;
        self.met = true;
        let line = Line::read(line);
        debug_assert!(line.faults.is_empty(), "{:?}", line.faults);
        self.desk.take(line);
        self.after(cx)
    }

    // ── changes ──
    /// Something with one chat.
    pub fn with_talk<R>(
        &mut self,
        id: TalkId,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Talk, &mut Shared, Instant) -> R,
    ) -> Option<R> {
        let out = self.desk.with(id, f);
        self.after(cx);
        out
    }
    /// Something with all of them.
    pub fn with_desk<R>(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Desk) -> R) -> R {
        let out = f(&mut self.desk);
        self.after(cx);
        out
    }
    fn after(&mut self, cx: &mut Context<Self>) {
        for line in self.desk.lines() {
            if let Some(w) = &self.wire {
                w.say(line)
            }
        }
        for said in std::mem::take(&mut self.desk.said) {
            cx.emit(said)
        }
        if self.met {
            self.kept.now.opened = self.desk.opened();
            self.save_soon(cx)
        }
        self.arm(cx);
        cx.notify()
    }
    /// Wakes up when something is due.
    fn arm(&mut self, cx: &mut Context<Self>) {
        let due = self.desk.due();
        if due == self.due.as_ref().map(|d| d.0) {
            return;
        }
        self.due = due.map(|at| {
            let wait = at.saturating_duration_since(Instant::now());
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(wait + Duration::from_millis(1))
                    .await;
                this.update(cx, |h, cx| {
                    let task = h.due.take();
                    h.desk.tick(Instant::now());
                    h.after(cx);
                    // it is this very task that runs
                    if let Some((_, t)) = task {
                        t.detach()
                    }
                })
                .ok();
            });
            (at, task)
        })
    }

    // ── what the window remembers ──
    pub fn prefs(&self) -> &Prefs {
        &self.kept.now
    }
    pub fn set(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Prefs)) {
        f(&mut self.kept.now);
        self.desk.quiet = self.kept.now.quiet;
        self.save_soon(cx);
        cx.notify()
    }
    fn save_soon(&mut self, cx: &mut Context<Self>) {
        if self.saves.is_some() {
            return;
        }
        self.saves = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            this.update(cx, |h, _| {
                h.save();
                if let Some(t) = h.saves.take() {
                    t.detach()
                }
            })
            .ok();
        }))
    }
    /// Now, because the window goes.
    pub fn save(&mut self) {
        // a full disk must not take the window with it
        if let Err(e) = self.kept.save() {
            eprintln!("argonaut: the settings of the window are not saved: {e}")
        }
    }
    pub fn beside(&mut self, chat: &str, cx: &mut Context<Self>) -> TalkId {
        self.with_desk(cx, |d| d.beside(chat))
    }
    pub fn tell(&mut self, c: argonaut_client::protocol::Command, cx: &mut Context<Self>) {
        self.with_desk(cx, |d| d.tell(c))
    }
    /// A word under the title of the chat in front.
    pub fn hint(&mut self, text: impl Into<Text>, cx: &mut Context<Self>) {
        let front = self.desk.front;
        self.with_talk(front, cx, |t, _, now| t.hint(text, now));
    }
}
