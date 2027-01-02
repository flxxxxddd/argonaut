//! The one who has everything: the chats, the way to the engine, what the window remembers. Views read from here, and
//! all that they change goes through here, so nothing that the engine has to know is forgotten.
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use argonaut_client::{
    Desk, News, Said, Shared, Talk, TalkId, Wire,
    keys::Keys,
    protocol::{Event, Line, SceneAct, Text},
};
use argonaut_platform::service;
use gpui::{App, AppContext, Context, Entity, EventEmitter, Task};

use crate::{
    clip::{self, Clip},
    menus,
    prefs::{Kept, Prefs},
    renew::{self, Renew},
    stage::Frames,
    voice::{How, Mouth},
};

/// Whose the engine is that we talk to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Home {
    /// it ends with this program
    Window,
    /// our service
    Service,
    /// a service of a desktop shell that has the same chats
    Others,
    /// it goes from one to the other
    Moves,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    IntoService,
    Back,
    /// into a newer version of the service
    Anew,
}
/// The engine is heard this often, which nobody sees.
const GATHER: Duration = Duration::from_millis(12);

pub struct Host {
    pub desk: Desk,
    engine: PathBuf,
    wire: Option<Wire>,
    /// our service is set up
    service: bool,
    moves: bool,
    /// a service that stays old after it was started anew is let be
    renewed: bool,
    /// why the engine is not where it should be
    pub stuck: String,
    pub renew: Entity<Renew>,
    /// one voice for all windows
    pub mouth: Entity<Mouth>,
    /// what the screens beside the chats show
    pub frames: Entity<Frames>,
    kept: Kept,
    /// a question that is to be kept, until the page for that takes it
    pub keeps: Option<Text>,
    /// which keys do what
    pub keys: Keys,
    /// why the key of the small window is not heard in other programs
    pub deaf: String,
    /// the engine has answered at least once
    pub met: bool,
    due: Option<(Instant, Task<()>)>,
    saves: Option<Task<()>>,
    hears: Option<Task<()>>,
}
impl EventEmitter<Said> for Host {}

impl Host {
    /// Without an engine: lines are fed by hand.
    pub fn alone(cx: &mut App) -> Entity<Host> {
        cx.new(|cx| Host::with(Kept::default(), "".into(), cx))
    }
    fn with(kept: Kept, engine: PathBuf, cx: &mut Context<Self>) -> Self {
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
        let keys = Keys::new(&kept.now.keys, cfg!(target_os = "macos"));
        menus::show(&keys, cx);
        Host {
            desk,
            engine,
            wire: None,
            service: false,
            moves: false,
            renewed: false,
            stuck: String::new(),
            renew: cx.new(|_| Renew::default()),
            mouth: cx.new(|_| Mouth::default()),
            frames: cx.new(|_| Frames::default()),
            kept,
            keys,
            deaf: String::new(),
            keeps: None,
            met: false,
            due: None,
            saves: None,
            hears: None,
        }
    }
    pub fn start(kept: Kept, engine: PathBuf, cx: &mut App) -> Entity<Host> {
        cx.new(|cx| {
            let mut host = Host::with(kept, engine, cx);
            host.service = service::here();
            host.plug(cx);
            let was = std::mem::replace(&mut host.kept.now.version, renew::VERSION.into());
            let of = cx.weak_entity();
            host.renew.update(cx, |r, cx| r.start(&was, of, cx));
            host
        })
    }
    /// Talks to an engine from now on.
    fn plug(&mut self, cx: &mut Context<Self>) {
        let (wire, news) = Wire::start(self.engine.clone(), argonaut_platform::user::path);
        self.wire = Some(wire);
        self.hears = Some(cx.spawn(async move |this, cx| {
            while let Ok(first) = news.recv().await {
                let mut all = vec![first];
                // what has come meanwhile is drawn at once
                while let Ok(more) = news.try_recv() {
                    all.push(more)
                }
                if this.update(cx, |h: &mut Host, cx| h.hear(all, cx)).is_err() {
                    break;
                }
                // several programs that print a lot would have the window drawn for every line
                cx.background_executor().timer(GATHER).await
            }
        }))
    }

    // ── where the engine runs ──
    pub fn home(&self) -> Home {
        match (self.moves, self.desk.detached, self.service) {
            (true, ..) => Home::Moves,
            (_, true, false) => Home::Others,
            (_, _, true) => Home::Service,
            _ => Home::Window,
        }
    }
    pub fn move_engine(&mut self, to: Move, cx: &mut Context<Self>) {
        if self.moves {
            return;
        }
        if self.desk.chats.iter().any(|c| c.busy) {
            self.stuck = "an answer is on its way, try it again after that".into();
            return cx.notify();
        }
        self.stuck.clear();
        self.moves = true;
        // ours has the chats, and no other one gets them before it has ended
        self.wire = None;
        let hears = self.hears.take();
        self.desk.down("the engine moves".into());
        let engine = renew::engine(&self.engine);
        cx.spawn(async move |this, cx| {
            if let Some(end) = hears {
                end.await
            }
            let work = cx.background_spawn(async move {
                match to {
                    Move::IntoService => {
                        service::on(&engine, argonaut_platform::user::path().as_deref())
                    }
                    Move::Back => service::off(),
                    Move::Anew => service::again(),
                }
            });
            let done = work.await;
            this.update(cx, |h, cx| {
                h.moves = false;
                h.service = service::here();
                h.stuck = done.err().unwrap_or_default();
                h.plug(cx);
                cx.notify()
            })
            .ok();
        })
        .detach();
        cx.notify()
    }
    /// The service is older than this window, because a new version has come. It is changed when nobody works there.
    fn keep_up(&mut self, cx: &mut Context<Self>) {
        let old = argonaut_update::newer(renew::VERSION, &self.desk.release);
        let free = !self.desk.chats.iter().any(|c| c.busy);
        if self.desk.detached && self.service && old && free && !self.renewed {
            self.renewed = true;
            self.move_engine(Move::Anew, cx)
        }
    }

    /// A picture of a screen, or what is under the hand there: nothing else in the window has changed. What is left is
    /// for the desk.
    fn aside(&mut self, line: Line, cx: &mut Context<Self>) -> Option<Line> {
        let quick = |e: &Event| matches!(e, Event::SceneFrame(_) | Event::SceneUnder(_));
        if line.events.is_empty() || !line.events.iter().all(quick) {
            return Some(line);
        }
        for e in line.events {
            match e {
                Event::SceneFrame(f) => self.pictured(f, cx),
                Event::SceneUnder(u) => self.frames.update(cx, |f, cx| f.lies(u, cx)),
                _ => {}
            }
        }
        None
    }
    /// What a hand does on a screen. It is so much that nothing is looked at anew because of it.
    pub fn scene(&mut self, act: SceneAct) {
        self.desk.scene(act);
        self.flush()
    }
    fn flush(&mut self) {
        for line in self.desk.lines() {
            if let Some(w) = &self.wire {
                w.say(line)
            }
        }
    }
    fn hear(&mut self, all: Vec<News>, cx: &mut Context<Self>) {
        let mut some = false;
        for n in all {
            let n = match n {
                News::Line(line) => match self.aside(line, cx) {
                    Some(line) => News::Line(line),
                    None => continue,
                },
                n => n,
            };
            some = true;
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
        if !some {
            return;
        }
        self.after(cx);
        self.keep_up(cx)
    }
    /// One line of the engine, for pictures and tests.
    pub fn feed(&mut self, line: &str, cx: &mut Context<Self>) {
        self.desk.up = true;
        self.met = true;
        let line = Line::read(line);
        debug_assert!(line.faults.is_empty(), "{:?}", line.faults);
        let Some(line) = self.aside(line, cx) else {
            return;
        };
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
        for send in self.desk.clipped() {
            match clip::read(cx) {
                Clip::Words(text) => send.clip = Some(text),
                Clip::Files(files) => {
                    send.with.retain(|w| &**w != "clipboard");
                    send.files.extend(files)
                }
                // the engine may know more
                Clip::Names | Clip::Nothing => {}
            }
        }
        self.flush();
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
    /// How answers are read aloud.
    pub fn how(&self) -> How {
        let p = self.prefs();
        How {
            voice: p.voice.clone(),
            speed: p.pace,
            lang: p.speech.clone(),
        }
    }
    pub fn prefs(&self) -> &Prefs {
        &self.kept.now
    }
    pub fn set(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Prefs)) {
        f(&mut self.kept.now);
        self.desk.quiet = self.kept.now.quiet;
        let keys = Keys::new(&self.kept.now.keys, self.keys.mac());
        if keys != self.keys {
            menus::show(&keys, cx);
            self.keys = keys
        }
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
