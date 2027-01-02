//! What a chat looks at: pages in the browser, phones, and programs of the desktop. The agent and the windows use the
//! same ones. Here is who has opened them, who looks, and what was done to them; how they are spoken with is in a
//! crate of its own.
mod film;
mod get;
mod open;

use crate::{protocol, storage::Paths, *};
use argonaut_screens::{
    Area, At, Size, Touch,
    browser::{self, Browser},
    face::{Face, Row},
    keys::Key,
    phone::{Device, Tools},
    picture::Picture,
    screen::Screen,
    serve::Server,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};

pub use film::{Done, Film};
pub use get::{Got, Part};
pub use open::{Way, command};

/// So many screens are open at once, in all chats.
const MOST: usize = 12;
/// Nobody has looked at it or used it for so long, so it goes.
const IDLE: Duration = Duration::from_secs(40 * 60);

#[derive(Clone)]
pub struct Screens(Arc<Inner>);
struct Inner {
    /// for the folder of the browser, for what was loaded, and for pictures
    paths: Paths,
    browser: tokio::sync::Mutex<Option<(String, Arc<Browser>)>>,
    all: Mutex<Vec<Arc<Open>>>,
    n: AtomicU64,
    /// chats, and the places of others that the agent may use in them
    allowed: Mutex<HashSet<(String, String)>>,
}
/// What the settings say.
#[derive(Clone, Default)]
pub struct Wish {
    /// `auto`, the name of one that is here, `obscura`, or `address`
    pub browser: String,
    pub address: String,
    /// the agent looks at its work before it says that it is done
    pub look: bool,
}
impl Wish {
    pub fn of(cfg: &V) -> Self {
        let w = &cfg["agent"]["screens"];
        Self {
            browser: s(&w["browser"]).into(),
            address: s(&w["address"]).into(),
            look: w["look"] != false,
        }
    }
}

pub struct Open {
    pub id: String,
    /// one that is not written yet has a name that its window gave it
    chat: Mutex<String>,
    pub kind: &'static str,
    pub face: Arc<Face>,
    /// what was asked for, to find it again
    pub what: String,
    /// what runs it, when it is a phone
    phone: V,
    screen: OnceLock<Screen>,
    /// the server that shows its page, and ends with it
    server: Mutex<Option<Server>>,
    /// plain files: nobody tells the page that they have changed
    pub plain: bool,
    /// what the agent does on it right now
    does: watch::Sender<String>,
    eyes: Mutex<HashMap<u64, Eye>>,
    used: Mutex<Instant>,
    /// the last line of its console that the agent has read
    pub read: AtomicU64,
    film: Mutex<Option<Film>>,
    /// what the windows do with it, one after the other
    line: tokio::sync::mpsc::UnboundedSender<Job>,
}
type Job = std::pin::Pin<Box<dyn Future<Output = ()> + Send>>;
/// A window that looks.
struct Eye {
    wide: u32,
    high: u32,
    /// it has drawn the last picture, and can take another one
    drawn: Arc<Notify>,
    tasks: [tokio::task::JoinHandle<()>; 2],
}
impl Drop for Eye {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort()
        }
    }
}

impl Screens {
    pub fn new(paths: &Paths) -> Self {
        Self(Arc::new(Inner {
            paths: paths.clone(),
            browser: Default::default(),
            all: Default::default(),
            n: Default::default(),
            allowed: Default::default(),
        }))
    }
    fn own(&self) -> PathBuf {
        self.0.paths.state.join("screens")
    }
    pub fn tools(&self) -> Tools {
        Tools::find(&self.own())
    }
    pub fn get(&self, id: &str) -> Option<Arc<Open>> {
        let all = self.0.all.lock().unwrap();
        all.iter().find(|o| o.id == id).cloned()
    }
    /// The screens of a chat, the last one that was opened at the end.
    pub fn of(&self, chat: &str) -> Vec<Arc<Open>> {
        let all = self.0.all.lock().unwrap();
        all.iter()
            .filter(|o| *o.chat.lock().unwrap() == chat)
            .cloned()
            .collect()
    }
    /// The one that is meant: by its name, or the last one.
    pub fn meant(&self, chat: &str, id: &str) -> Result<Arc<Open>, String> {
        let all = self.of(chat);
        if id.is_empty() {
            return all
                .last()
                .cloned()
                .ok_or_else(|| "No screen is open. Use action open first.".into());
        }
        let found = all.iter().find(|o| o.id == id).cloned();
        found.ok_or_else(|| {
            let open: Vec<&str> = all.iter().map(|o| o.id.as_str()).collect();
            format!("There is no screen {id}. Open are: {}", open.join(", "))
        })
    }
    /// The agent may use this place of someone else, in this chat.
    pub fn allow(&self, chat: &str, host: &str) {
        let mut all = self.0.allowed.lock().unwrap();
        all.insert((chat.into(), host.into()));
    }
    pub fn allowed(&self, chat: &str, host: &str) -> bool {
        let all = self.0.allowed.lock().unwrap();
        all.contains(&(chat.to_owned(), host.to_owned()))
    }
    /// A chat is for another window now, or for nobody.
    pub fn left(&self, window: u64) {
        let all = self.0.all.lock().unwrap().clone();
        for o in all {
            o.unwatch(window)
        }
    }
    /// What can be opened on this computer. Phones are asked about apart, since that takes long.
    pub fn can(&self) -> V {
        let here = browser::all(&self.own());
        let t = self.tools();
        json!({
            "browsers":here.iter().map(|b| json!({"id":b.id,"name":b.name})).collect::<Vec<_>>(),
            "obscura":browser::obscura().map(|o| json!({"bytes":o.1,"version":browser::OBSCURA})),
            "desktop":argonaut_screens::no_desktop(),
            "x86sim":t.x86sim.is_some(),
            "xcode":t.xcrun.is_some(),
            "axe":t.axe.is_some(),
            "adb":t.adb.is_some(),
            "mac":cfg!(target_os = "macos"),
            "ffmpeg":argonaut_platform::which("ffmpeg").is_some(),
        })
    }
    /// What the model can count on, in a line that stays the same.
    pub fn note(&self) -> String {
        let t = self.tools();
        let mut all = vec![];
        if !browser::all(&self.own()).is_empty() {
            all.push("pages in a browser")
        }
        if t.xcrun.is_some() && t.axe.is_some() || t.x86sim.is_some() {
            all.push("iPhone and iPad simulators")
        }
        if t.adb.is_some() {
            all.push("Android")
        }
        if argonaut_screens::no_desktop().is_none() {
            all.push("programs of the desktop")
        }
        match all.is_empty() {
            true => String::new(),
            false => format!(
                "\n\nThe screen tool can show here: {}. Look at your own work with it: after a change that can be seen, open it or look again, try it, and put right what is wrong before you say that it is done.",
                all.join(", ")
            ),
        }
    }
    pub async fn devices(&self) -> Vec<Device> {
        self.tools().devices().await
    }
    /// Closes one, and the browser with the last page in it.
    pub async fn close(&self, id: &str) {
        let gone = {
            let mut all = self.0.all.lock().unwrap();
            let i = all.iter().position(|o| o.id == id);
            i.map(|i| all.remove(i))
        };
        let Some(o) = gone else { return };
        o.end().await;
        let pages = self.0.all.lock().unwrap().iter().any(|o| o.kind == "page");
        if !pages {
            let b = self.0.browser.lock().await.take();
            if let Some((_, b)) = b {
                b.close().await
            }
        }
    }
    pub async fn close_of(&self, chat: &str) {
        for o in self.of(chat) {
            self.close(&o.id).await
        }
        self.0.allowed.lock().unwrap().retain(|a| a.0 != chat);
        std::fs::remove_file(self.steps(chat)).ok();
    }
    /// What was opened before the first question belongs to the chat that begins with it.
    pub fn adopt(&self, from: &str, chat: &str) {
        for o in self.of(from) {
            *o.chat.lock().unwrap() = chat.into();
            o.tell()
        }
        let mut all = self.0.allowed.lock().unwrap();
        let hosts: Vec<String> = all
            .iter()
            .filter(|a| a.0 == from)
            .map(|a| a.1.clone())
            .collect();
        all.extend(hosts.into_iter().map(|h| (chat.to_owned(), h)));
    }
    pub async fn close_all(&self) {
        let all: Vec<_> = self
            .0
            .all
            .lock()
            .unwrap()
            .iter()
            .map(|o| o.id.clone())
            .collect();
        for id in all {
            self.close(&id).await
        }
    }
    /// What has gone by itself, and what nobody needs any more.
    pub async fn sweep(&self, busy: impl Fn(&str) -> bool) {
        let all = self.0.all.lock().unwrap().clone();
        for o in all {
            let old = o.used.lock().unwrap().elapsed() > IDLE;
            let eyes = !o.eyes.lock().unwrap().is_empty();
            if old && !eyes && !busy(&o.chat()) {
                self.close(&o.id).await
            }
        }
    }
    /// Files were changed: a page that is only files is loaded anew. True: a page of this chat shows the project.
    pub async fn changed(&self, chat: &str) -> bool {
        let mut shows = false;
        for o in self.of(chat) {
            let Ok(p) = o.screen().and_then(|s| s.page()) else {
                continue;
            };
            let place = o.face.state().place;
            if !argonaut_screens::own(&place) {
                continue;
            }
            shows = true;
            if o.plain || place.starts_with("file:") {
                p.reload().await.ok();
            }
        }
        shows
    }
    /// A picture for a question that is being written. It goes when the question is sent.
    pub fn made(&self, data: &[u8], name: &str) -> Result<PathBuf, String> {
        let dir = self.0.paths.state.join("made");
        storage::private(&dir).map_err(|e| e.to_string())?;
        let at = dir.join(format!(
            "{}-{name}",
            token().chars().take(12).collect::<String>()
        ));
        std::fs::write(&at, data).map_err(|e| e.to_string())?;
        Ok(at)
    }
    /// What is open beside a chat, for the one who answers in it.
    pub fn words(&self, chat: &str) -> Option<String> {
        let all = self.of(chat);
        let row = |o: &Arc<Open>| {
            let st = o.face.state();
            let what = match o.kind {
                "page" => format!("the page {}", st.place),
                "phone" => format!("the phone {} with {}", st.title, st.place),
                _ => format!("the program {}", st.title),
            };
            format!("{}, {what}", o.id)
        };
        let rows: Vec<String> = all.iter().map(row).collect();
        (!rows.is_empty()).then(|| {
            format!(
                "[from argonaut: open beside the chat, for the screen tool: {}.]",
                rows.join("; ")
            )
        })
    }
    /// A new file beside the others of the chat. It goes with the chat.
    pub fn file(&self, chat: &str, name: &str) -> Result<PathBuf, String> {
        let dir = self.0.paths.state.join("files").join(chat);
        storage::private(&dir).map_err(|e| e.to_string())?;
        Ok(dir.join(format!("{}-{name}", token())))
    }
    pub fn keep(&self, chat: &str, data: &[u8], name: &str) -> Result<PathBuf, String> {
        let at = self.file(chat, name)?;
        std::fs::write(&at, data).map_err(|e| e.to_string())?;
        Ok(at)
    }
}

impl Open {
    pub fn chat(&self) -> String {
        self.chat.lock().unwrap().clone()
    }
    pub fn screen(&self) -> Result<&Screen, String> {
        let gone = || {
            let s = self.face.state();
            match (s.error.is_empty(), s.wait.is_empty()) {
                (false, _) => s.error,
                (_, false) => format!("it is not ready: {}", s.wait),
                _ => "it is not ready yet".into(),
            }
        };
        self.screen.get().ok_or_else(gone)
    }
    /// After all that was wanted before it.
    pub fn queue(&self, job: impl Future<Output = ()> + Send + 'static) {
        self.line.send(Box::pin(job)).ok();
    }
    pub fn touched(&self) {
        *self.used.lock().unwrap() = Instant::now()
    }
    /// What the agent does on it, for the eyes of the person. Empty: nothing any more.
    pub fn does(&self, what: &str) {
        self.touched();
        self.does.send_if_modified(|d| {
            let new = d != what;
            if new {
                *d = what.into()
            }
            new
        });
    }
    pub fn show(&self) -> V {
        let st = self.face.state();
        let server = self
            .server
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| json!({"name":s.name,"runs":s.runs()}));
        let mut v = json!({"id":self.id,"chat":self.chat(),"kind":self.kind,"what":self.what,"phone":self.phone,"does":*self.does.borrow(),
            "server":server,"film":self.film.lock().unwrap().is_some()});
        let st = serde_json::to_value(st).unwrap_or_default();
        for (k, x) in st.as_object().into_iter().flatten() {
            v[k] = x.clone()
        }
        v
    }
    fn tell(&self) {
        protocol::emit(json!({"screen":self.show()})).ok();
    }
    /// A window looks from now on, at pictures that are not larger than it can show.
    pub async fn watch(self: &Arc<Self>, window: u64, wide: u32, high: u32) {
        self.touched();
        let drawn = Arc::new(Notify::new());
        let eye = Eye {
            wide,
            high,
            drawn: drawn.clone(),
            tasks: [
                tokio::spawn(pictures(Arc::downgrade(self), window, drawn)),
                tokio::spawn(lines(Arc::downgrade(self), window)),
            ],
        };
        self.eyes.lock().unwrap().insert(window, eye);
        self.looks().await
    }
    pub fn unwatch(self: &Arc<Self>, window: u64) {
        if self.eyes.lock().unwrap().remove(&window).is_some() {
            let me = self.clone();
            tokio::spawn(async move { me.looks().await });
        }
    }
    /// The largest window decides how large the pictures are.
    async fn looks(&self) {
        let most = {
            let eyes = self.eyes.lock().unwrap();
            let film = self.film.lock().unwrap().is_some().then_some((1600, 1600));
            let all = eyes.values().map(|e| (e.wide, e.high)).chain(film);
            all.reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
        };
        if let Ok(s) = self.screen() {
            s.watch(most).await
        }
    }
    pub fn drawn(&self, window: u64) {
        if let Some(e) = self.eyes.lock().unwrap().get(&window) {
            e.drawn.notify_one()
        }
    }
    /// The bad lines that came since the agent has read the last time.
    pub fn troubles(&self) -> Vec<Row> {
        let from = self.read.swap(self.face.last(), Ordering::Relaxed);
        let rows = self.face.rows(from);
        rows.into_iter().filter(|r| r.bad()).collect()
    }
    async fn end(&self) {
        self.eyes.lock().unwrap().clear();
        if let Some(f) = self.film.lock().unwrap().take() {
            drop(f)
        }
        if let Ok(s) = self.screen() {
            s.close(true).await
        }
        self.face.set(|s| s.gone = true);
        drop(self.server.lock().unwrap().take());
        self.tell()
    }

    // ── what is done to it, by whoever ──
    /// A finger of a person.
    pub fn touch(self: &Arc<Self>, t: Touch) -> Result<(), String> {
        self.touched();
        if !matches!(t, Touch::Move { .. }) {
            self.noted(Done::Touch(t))
        }
        if let Touch::Down { x, y, .. } = t {
            self.names(At { x, y })
        }
        self.screen()?.touch(t);
        Ok(())
    }
    /// A place says nothing to those who read what was done, so a page is asked what is there.
    fn names(self: &Arc<Self>, at: At) {
        let film = self.film.lock().unwrap();
        let Some((began, nth)) = film.as_ref().map(Film::last) else {
            return;
        };
        let me = self.clone();
        tokio::spawn(async move {
            let Ok(page) = me.screen().and_then(|s| s.page()) else {
                return;
            };
            let name = page.named(at).await;
            if let Some(f) = me.film.lock().unwrap().as_mut() {
                f.name(began, nth, name)
            }
        });
    }
    pub async fn key(&self, key: &str) -> Result<(), String> {
        let k = Key::read(key)?;
        self.noted(Done::Key(key.into()));
        self.screen()?.key(&k).await
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        self.noted(Done::Text(text.into()));
        self.screen()?.text(text).await
    }
    pub async fn tap(&self, name: &str, at: At, count: u32, hold: f64) -> Result<(), String> {
        self.noted(Done::Tap {
            name: name.into(),
            at,
            count,
            hold,
        });
        let hold = Duration::from_secs_f64(hold.clamp(0., 10.));
        self.screen()?.tap(at, count, hold).await
    }
    pub async fn focus(&self, id: &str, clear: bool) -> Result<(), String> {
        let screen = self.screen()?;
        let name = screen.called(id);
        self.noted(Done::Focus { name, clear });
        screen.focus(id, clear).await
    }
    /// False: it is no list to choose from.
    pub async fn choose(&self, id: &str, text: &str) -> Result<bool, String> {
        let screen = self.screen()?;
        let chosen = screen.page()?.choose(id, text).await?;
        if chosen {
            let name = screen.called(id);
            self.noted(Done::Choose {
                name,
                text: text.into(),
            })
        }
        Ok(chosen)
    }
    pub async fn drag(&self, from: At, to: At, hold: f64) -> Result<(), String> {
        self.noted(Done::Drag { from, to, hold });
        let hold = Duration::from_secs_f64(hold.clamp(0., 10.));
        self.screen()?.drag(from, to, hold).await
    }
    pub async fn scroll(&self, id: &str, dx: f64, dy: f64) -> Result<Option<(f64, f64)>, String> {
        let screen = self.screen()?;
        let name = screen.called(id);
        self.noted(Done::Scroll { name, dx, dy });
        screen.scroll(id, dx, dy).await
    }
    pub async fn go(&self, to: &str) -> Result<(), String> {
        self.touched();
        self.noted(Done::Go(to.into()));
        self.screen()?.go(to).await
    }
    fn noted(&self, d: Done) {
        if let Some(f) = self.film.lock().unwrap().as_mut() {
            f.note(d)
        }
    }
}

/// Each picture goes when the last one was drawn, so a window that is slow gets fewer of them and is never behind.
async fn pictures(me: Weak<Open>, window: u64, drawn: Arc<Notify>) {
    let Some(mut frames) = me.upgrade().map(|o| o.face.frames()) else {
        return;
    };
    // the one that is there is the first
    frames.mark_changed();
    while frames.changed().await.is_ok() {
        let Some(f) = frames.borrow_and_update().clone() else {
            continue;
        };
        let Some(o) = me.upgrade() else { return };
        let v = json!({"frame":{"id":o.id,"n":f.n,"kind":f.kind,"data":f.data,"sharp":f.sharp}});
        protocol::hand(&[window], v);
        drop(o);
        tokio::time::timeout(Duration::from_millis(900), drawn.notified())
            .await
            .ok();
    }
}
/// What it says goes to the windows in bundles.
async fn lines(me: Weak<Open>, window: u64) {
    let Some(mut said) = me.upgrade().map(|o| o.face.said()) else {
        return;
    };
    said.mark_changed();
    let mut from = 0;
    while said.changed().await.is_ok() {
        said.borrow_and_update();
        let Some(o) = me.upgrade() else { return };
        let rows = o.face.rows(from);
        from = o.face.last();
        protocol::hand(&[window], json!({"screen-log":{"id":o.id,"rows":rows}}));
        drop(o);
        tokio::time::sleep(Duration::from_millis(120)).await
    }
}
/// Everyone hears what state it is in, and not more often than one can see.
async fn states(me: Weak<Open>) {
    let Some((mut state, mut does)) = me.upgrade().map(|o| (o.face.states(), o.does.subscribe()))
    else {
        return;
    };
    loop {
        let gone = state.borrow_and_update().gone;
        does.borrow_and_update();
        match me.upgrade() {
            Some(o) => o.tell(),
            None => return,
        }
        if gone {
            return;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
        let more = tokio::select! {
            r = state.changed() => r.is_ok(),
            r = does.changed() => r.is_ok(),
        };
        if !more {
            return;
        }
    }
}

/// How the same screen looks at several sizes, or with other colours and letters.
pub struct Cell {
    pub name: &'static str,
    pub shot: Picture,
}
impl Open {
    /// One after the other, and then it is as it was.
    pub async fn cells(&self) -> Result<Vec<Cell>, String> {
        let screen = self.screen()?;
        let was = self.face.state();
        let mut out = vec![];
        if let Ok(p) = screen.page() {
            for (name, size, dark) in [
                ("phone", argonaut_screens::PHONE, false),
                ("phone, dark", argonaut_screens::PHONE, true),
                ("tablet", argonaut_screens::TABLET, false),
                ("computer", argonaut_screens::LAPTOP, false),
                ("computer, dark", argonaut_screens::LAPTOP, true),
            ] {
                p.size(size).await?;
                p.dark(dark).await?;
                p.settle().await;
                out.push(Cell {
                    name,
                    shot: p.shot(1., false, None).await?,
                })
            }
            p.size(was.size).await?;
            p.dark(was.dark).await?;
        } else {
            let p = screen.phone()?;
            let letters = p.scaled().await;
            for (name, dark, letters) in [
                ("light", false, "normal"),
                ("dark", true, "normal"),
                ("huge letters", false, "huge"),
            ] {
                p.dark(dark).await?;
                p.letters(letters).await?;
                p.settle().await;
                // a phone turns dark slowly, and rests for a moment while it does
                tokio::time::sleep(Duration::from_millis(600)).await;
                p.settle().await;
                out.push(Cell {
                    name,
                    shot: p.shot(1., None).await?,
                })
            }
            match letters {
                Some(l) => p.scale(&l).await?,
                None => p.letters("normal").await?,
            }
            p.dark(was.dark).await?
        }
        screen.settle().await;
        Ok(out)
    }
}
/// Where the middle of a thing is, or the place that was named.
pub fn place(text: &str) -> Option<At> {
    let (x, y) = text.split_once(',')?;
    Some(At {
        x: x.trim().parse().ok()?,
        y: y.trim().parse().ok()?,
    })
}
/// A piece of the screen around a thing, with some of what is beside it.
pub fn around(a: Area, size: Size) -> Area {
    let (x, y) = ((a.x - 24.).max(0.), (a.y - 24.).max(0.));
    Area {
        x,
        y,
        w: (a.x + a.w + 24.).min(size.w as f64) - x,
        h: (a.y + a.h + 24.).min(size.h as f64) - y,
    }
}
