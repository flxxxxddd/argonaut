//! One page in a browser: what it shows, a hand in it, and everything it says.
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value as V, json};
use tokio::sync::mpsc;

use crate::{
    Area, At, Size, Touch,
    browser::Browser,
    face::{Face, Row},
    keys::Key,
    look::Look,
    own,
    picture::Picture,
};

const LOOK: &str = include_str!("look.js");
const PICK: &str = include_str!("pick.js");
const GONE: &str = "the page has gone";

pub struct Page {
    browser: Arc<Browser>,
    target: String,
    me: Arc<Inner>,
}
struct Inner {
    browser: Arc<Browser>,
    session: String,
    face: Arc<Face>,
    /// the frame of the page itself, and the world in it where our script lives
    frame: Mutex<String>,
    world: Mutex<Option<i64>>,
    /// it has no worlds of its own, so our script stands beside that of the page
    plain: AtomicBool,
    last: Mutex<Look>,
    /// how large the pictures are, while someone looks
    cast: Mutex<Option<(u32, u32)>>,
    /// when something was seen to move, and whether the sharp picture of it was taken
    moved: Mutex<(Instant, bool)>,
    /// A browser draws in another size while it takes a picture, and goes back to the one it had. Two at once would leave
    /// it in the size of the other one, so they come one after the other.
    still: tokio::sync::Mutex<()>,
    /// one of them is taken just now, and what moves meanwhile is not to be seen
    shoots: Mutex<Shoots>,
    /// requests that are on their way
    open: Mutex<HashMap<String, Asked>>,
    /// what the browser itself says when an address can not be opened
    started: AtomicU64,
}
struct Asked {
    method: String,
    url: String,
    at: f64,
    status: Option<u64>,
    /// a stream that stays open is waited for by nobody
    stays: bool,
    told: bool,
}

/// What someone has pointed at.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Picked {
    pub name: String,
    pub path: String,
    pub html: String,
    pub text: String,
    pub styles: serde_json::Map<String, V>,
    /// the file and the line it was written in, when the tools of the page tell it
    pub source: String,
    /// the parts of the program that it belongs to, from the inside out
    pub parts: Vec<String>,
    pub area: Area,
}

impl Page {
    pub(crate) async fn new(browser: Arc<Browser>, face: Arc<Face>) -> Result<Self, String> {
        let w = &browser.wire;
        let made = w.ask("", "Target.createTarget", json!({"url":"about:blank"}));
        let target = made.await?["targetId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let with = json!({"targetId":target,"flatten":true});
        let session = w.ask("", "Target.attachToTarget", with).await?["sessionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let news = w.listen(&session);
        let inner = Arc::new(Inner {
            browser: browser.clone(),
            session,
            face,
            frame: Default::default(),
            world: Default::default(),
            plain: AtomicBool::new(false),
            last: Default::default(),
            cast: Default::default(),
            moved: Mutex::new((Instant::now(), true)),
            still: Default::default(),
            shoots: Default::default(),
            open: Default::default(),
            started: AtomicU64::new(0),
        });
        for (name, with) in [
            ("Page.enable", json!({})),
            ("Runtime.enable", json!({})),
            ("Network.enable", json!({"maxPostDataSize":0})),
        ] {
            inner.ask(name, with).await?;
        }
        // these are missing in some, and nothing hangs on them
        inner.tell("Log.enable", json!({}));
        // it would be dark with the system, and the button that turns it says light
        inner.tell("Emulation.setEmulatedMedia", face_of(false));
        inner.tell(
            "Page.setInterceptFileChooserDialog",
            json!({"enabled":true}),
        );
        if let Ok(tree) = inner.ask("Page.getFrameTree", json!({})).await {
            let id = tree["frameTree"]["frame"]["id"].as_str();
            *inner.frame.lock().unwrap() = id.unwrap_or_default().into()
        }
        tokio::spawn(inner.clone().listen(news));
        tokio::spawn(rests(Arc::downgrade(&inner)));
        let page = Self {
            browser,
            target,
            me: inner,
        };
        page.size(Size::default()).await?;
        Ok(page)
    }
    pub fn face(&self) -> &Arc<Face> {
        &self.me.face
    }
    pub fn browser(&self) -> &str {
        &self.browser.name
    }

    // ── where it is ──
    pub async fn go(&self, address: &str) -> Result<(), String> {
        let was = self.me.started.load(Ordering::Relaxed);
        self.me.face.set(|s| {
            s.loading = true;
            s.error.clear();
            s.place = address.into()
        });
        let said = self.me.ask("Page.navigate", json!({"url":address})).await;
        let error = match &said {
            Ok(v) => v["errorText"].as_str().map(plainly),
            Err(e) => Some(plainly(e)),
        };
        if let Some(error) = error {
            self.me.face.set(|s| {
                s.loading = false;
                s.error = error.clone()
            });
            return Err(format!("{address} can not be opened: {error}"));
        }
        self.arrives(was).await;
        Ok(())
    }
    /// Until the page that was begun after `was` is here.
    async fn arrives(&self, was: u64) {
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            let begun = self.me.started.load(Ordering::Relaxed) > was;
            if begun && !self.me.face.state().loading {
                break;
            }
            tokio::time::sleep(Duration::from_millis(30)).await
        }
        self.settle().await
    }
    pub async fn reload(&self) -> Result<(), String> {
        let place = self.me.face.state().place;
        // what could not be opened is asked for anew, and not its error
        if !self.me.face.state().error.is_empty() {
            return self.go(&place).await;
        }
        let was = self.me.started.load(Ordering::Relaxed);
        let hard = json!({"ignoreCache":true});
        self.me.ask("Page.reload", hard).await?;
        self.arrives(was).await;
        Ok(())
    }
    /// One page back, or forward.
    pub async fn step(&self, by: i64) -> Result<(), String> {
        let all = self.me.ask("Page.getNavigationHistory", json!({})).await?;
        let to = all["currentIndex"].as_i64().unwrap_or(0) + by;
        let entry = usize::try_from(to).ok().and_then(|i| all["entries"].get(i));
        let Some(entry) = entry else {
            return Err("there is no page that way".into());
        };
        let with = json!({"entryId":entry["id"]});
        self.me.ask("Page.navigateToHistoryEntry", with).await?;
        tokio::time::sleep(Duration::from_millis(80)).await;
        self.settle().await;
        Ok(())
    }
    /// Until it stands still: nothing is loaded, and nothing has changed for a moment.
    pub async fn settle(&self) {
        tokio::time::sleep(Duration::from_millis(40)).await;
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end && self.me.face.state().loading {
            tokio::time::sleep(Duration::from_millis(30)).await
        }
        self.me.js("quiet", json!([120, 1500])).await.ok();
        // what was asked from a server belongs to it as well, but not for long
        let end = Instant::now() + Duration::from_millis(2500);
        while Instant::now() < end && self.me.busy() {
            tokio::time::sleep(Duration::from_millis(40)).await;
            if !self.me.busy() {
                self.me.js("quiet", json!([100, 800])).await.ok();
            }
        }
        self.me.named().await
    }

    // ── what is seen ──
    pub async fn look(&self, all: bool, from: &str) -> Result<Look, String> {
        let from = from.trim().trim_start_matches('@');
        let said = self.me.js("look", json!([{"all":all,"from":from}])).await?;
        let look: Look = serde_json::from_value(said).map_err(|e| e.to_string())?;
        *self.me.last.lock().unwrap() = look.clone();
        Ok(look)
    }
    /// What a name of the last look stands for.
    pub fn called(&self, id: &str) -> String {
        self.me.last.lock().unwrap().called(id)
    }
    /// What is other than at the last look.
    pub async fn news(&self) -> Result<String, String> {
        let was = self.me.last.lock().unwrap().clone();
        Ok(self.look(false, "").await?.since(&was))
    }
    /// What is seen now, with `dots` for a point. `whole` is all of the page, and `part` a piece of what is seen.
    pub async fn shot(
        &self,
        dots: f64,
        whole: bool,
        part: Option<Area>,
    ) -> Result<Picture, String> {
        let size = self.me.face.state().size;
        let place = self.me.js("place", json!([])).await?;
        let n = |k: &str| place[k].as_f64().unwrap_or(0.);
        let (w, h) = (size.w as f64, size.h as f64);
        let clip = match part {
            Some(a) => {
                let (x, y) = (a.x.clamp(0., w), a.y.clamp(0., h));
                let (right, low) = ((a.x + a.w).clamp(x, w), (a.y + a.h).clamp(y, h));
                if right - x < 1. || low - y < 1. {
                    return Err("there is nothing to see of it".into());
                }
                json!({"x":n("x") + x,"y":n("y") + y,"width":right - x,"height":low - y})
            }
            None if whole => {
                json!({"x":0,"y":0,"width":n("w").max(w),"height":n("h").max(h).min(12_000.)})
            }
            None => json!({"x":n("x"),"y":n("y"),"width":w,"height":h}),
        };
        let (wide, high) = (
            clip["width"].as_f64().unwrap_or(w),
            clip["height"].as_f64().unwrap_or(h),
        );
        let mut clip = clip;
        clip["scale"] = json!(dots / size.dots.max(0.1));
        let with = json!({"format":"jpeg","quality":84,"clip":clip,"captureBeyondViewport":whole});
        let said = self.me.capture(with).await?;
        let data = said["data"].as_str().unwrap_or_default();
        let data = STANDARD.decode(data).map_err(|e| e.to_string())?;
        Ok(Picture {
            kind: "image/jpeg",
            data,
            w: wide,
            h: high,
        })
    }
    /// Pictures of it come from now on, at most so large; without a size they end.
    pub async fn watch(&self, most: Option<(u32, u32)>) {
        let was = std::mem::replace(&mut *self.me.cast.lock().unwrap(), most);
        if was == most {
            return;
        }
        if was.is_some() {
            self.me.ask("Page.stopScreencast", json!({})).await.ok();
        }
        self.me.cast();
        self.me.stir()
    }
    pub async fn size(&self, size: Size) -> Result<(), String> {
        let with = json!({"width":size.w,"height":size.h,"deviceScaleFactor":size.dots,"mobile":size.hand,
            "screenWidth":size.w,"screenHeight":size.h});
        let _still = self.me.still.lock().await;
        self.me
            .ask("Emulation.setDeviceMetricsOverride", with)
            .await?;
        let fingers = json!({"enabled":size.hand,"maxTouchPoints":5});
        self.me.tell("Emulation.setTouchEmulationEnabled", fingers);
        let way = if size.hand { "mobile" } else { "desktop" };
        let with = json!({"enabled":size.hand,"configuration":way});
        self.me.tell("Emulation.setEmitTouchEventsForMouse", with);
        self.me.face.set(|s| s.size = size);
        // the pictures have the size of the time when they began
        if self.me.cast.lock().unwrap().is_some() {
            self.me.ask("Page.stopScreencast", json!({})).await.ok();
            self.me.cast()
        }
        self.me.stir();
        Ok(())
    }
    /// The page is asked for its dark face, or for its light one.
    pub async fn dark(&self, on: bool) -> Result<(), String> {
        let with = face_of(on);
        self.me.ask("Emulation.setEmulatedMedia", with).await?;
        self.me.face.set(|s| s.dark = on);
        self.me.stir();
        Ok(())
    }

    // ── a hand in it ──
    pub fn touch(&self, t: Touch) {
        self.me.tell("Input.dispatchMouseEvent", mouse(t));
        self.me.stir()
    }
    /// The same, and the page has dealt with it then. One that hangs is not waited for long.
    async fn touched(&self, t: Touch) {
        let done = self.me.ask("Input.dispatchMouseEvent", mouse(t));
        tokio::time::timeout(Duration::from_secs(3), done)
            .await
            .ok();
        self.me.stir()
    }
    /// The pointer moves while it is held down.
    pub fn drag(&self, x: f64, y: f64) {
        let with = json!({"type":"mouseMoved","x":x,"y":y,"button":"left","buttons":1});
        self.me.tell("Input.dispatchMouseEvent", with)
    }
    pub async fn pull(&self, from: At, to: At, hold: Duration) -> Result<(), String> {
        let (count, right) = (1, false);
        self.touch(Touch::Move {
            x: from.x,
            y: from.y,
        });
        self.touch(Touch::Down {
            x: from.x,
            y: from.y,
            count,
            right,
        });
        tokio::time::sleep(hold.max(Duration::from_millis(40))).await;
        for i in 1..=14 {
            let p = i as f64 / 14.;
            self.drag(from.x + (to.x - from.x) * p, from.y + (to.y - from.y) * p);
            tokio::time::sleep(Duration::from_millis(14)).await
        }
        self.touched(Touch::Up {
            x: to.x,
            y: to.y,
            count,
            right,
        })
        .await;
        let after = json!({"expression":"1"});
        self.me.ask("Runtime.evaluate", after).await.map(drop)
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        let (name, code, number) = key.web();
        let mut with = json!({"key":name,"code":code,"windowsVirtualKeyCode":number,
            "nativeVirtualKeyCode":number,"modifiers":key.held()});
        let text = key.text();
        with["type"] = json!(if text.is_some() {
            "keyDown"
        } else {
            "rawKeyDown"
        });
        if let Some(t) = text {
            with["text"] = json!(t);
            with["unmodifiedText"] = json!(t)
        }
        // what the system does with these keys on a Mac has to be named there
        let edits = match (key.name.as_str(), key.logo || key.control) {
            ("a", true) => Some("selectAll"),
            ("c", true) => Some("copy"),
            ("x", true) => Some("cut"),
            ("v", true) => Some("paste"),
            ("z", true) if key.shift => Some("redo"),
            ("z", true) => Some("undo"),
            _ => None,
        };
        if let Some(e) = edits {
            with["commands"] = json!([e])
        }
        self.me.ask("Input.dispatchKeyEvent", with.clone()).await?;
        for k in ["text", "unmodifiedText", "commands"] {
            with.as_object_mut().unwrap().remove(k);
        }
        with["type"] = json!("keyUp");
        self.me.ask("Input.dispatchKeyEvent", with).await?;
        self.me.stir();
        Ok(())
    }
    /// Words into the field that has the keyboard, any letters of any language.
    pub async fn text(&self, text: &str) -> Result<(), String> {
        let with = json!({"text":text});
        self.me.ask("Input.insertText", with).await?;
        self.me.stir();
        Ok(())
    }
    /// Where a thing is now, in sight. Whatever lies over it is told.
    pub async fn spot(&self, id: &str) -> Result<(Area, String), String> {
        let said = self.me.js("spot", json!([id])).await?;
        fails(&said)?;
        if said["off"] == true {
            return Err("it is disabled".into());
        }
        let area = serde_json::from_value(said["area"].clone()).map_err(|e| e.to_string())?;
        Ok((area, said["over"].as_str().unwrap_or_default().into()))
    }
    /// A click, as it is done by hand.
    pub async fn tap(&self, at: At, count: u32, hold: Duration) {
        let At { x, y } = at;
        let right = false;
        self.touch(Touch::Move { x, y });
        for count in 1..=count.max(1) {
            self.touch(Touch::Down { x, y, count, right });
            tokio::time::sleep(hold.max(Duration::from_millis(20))).await;
            self.touched(Touch::Up { x, y, count, right }).await;
        }
        // the next one that is asked comes after it
        self.me
            .ask("Runtime.evaluate", json!({"expression":"1"}))
            .await
            .ok();
    }
    /// The field gets the keyboard, and what it holds is marked when it has to go.
    pub async fn focus(&self, id: &str, clear: bool) -> Result<(), String> {
        fails(&self.me.js("focus", json!([id, clear])).await?)
    }
    /// One choice of a list, by its words. False: it is no such list.
    pub async fn choose(&self, id: &str, text: &str) -> Result<bool, String> {
        let said = self.me.js("choose", json!([id, text])).await?;
        fails(&said)?;
        Ok(said["other"] != true)
    }
    /// The page, or the thing with this name, is rolled; how far it is now, and how far it goes.
    pub async fn scroll(&self, id: &str, dx: f64, dy: f64) -> Result<(f64, f64), String> {
        let said = self.me.js("scroll", json!([id, dx, dy])).await?;
        self.me.stir();
        let n = |k: &str| said[k].as_f64().unwrap_or(0.);
        Ok((n("y"), n("most")))
    }
    /// Until these words, or this thing, are there or have gone.
    pub async fn waits(&self, what: &str, gone: bool, most: Duration) -> Result<bool, String> {
        let with = json!([what, gone, most.as_millis() as u64]);
        let said = self.me.js("waits", with).await?;
        Ok(said == true)
    }
    /// Runs in the page as its own code does, and what it gives.
    pub async fn eval(&self, code: &str) -> Result<String, String> {
        match self.runs(code).await {
            // not every browser takes it outside of a function
            Err(e) if e.contains("await is only valid") => {
                self.runs(&format!("(async () => ({code}))()")).await
            }
            said => said,
        }
    }
    async fn runs(&self, code: &str) -> Result<String, String> {
        let with = json!({"expression":code,"awaitPromise":true,"returnByValue":true,
            "userGesture":true,"replMode":true,"timeout":10_000});
        let said = self.me.ask("Runtime.evaluate", with).await?;
        if let Some(e) = failure(&said["exceptionDetails"]) {
            return Err(e);
        }
        self.me.stir();
        let r = &said["result"];
        Ok(match (&r["value"], r["description"].as_str()) {
            (V::String(t), _) => t.clone(),
            (V::Null, Some(d)) => d.into(),
            (V::Null, None) => r["type"].as_str().unwrap_or("null").into(),
            (v, _) => serde_json::to_string_pretty(v).unwrap_or_default(),
        })
    }
    /// The thing under the pointer, for a frame around it.
    pub async fn under(&self, at: At) -> Option<(Area, String)> {
        let said = self.me.js("under", json!([at.x, at.y])).await.ok()?;
        let area = serde_json::from_value(said["area"].clone()).ok()?;
        Some((area, said["name"].as_str()?.into()))
    }
    /// What is touched at a place, with its words: `button "Pay"`. Empty: nothing that can be.
    pub async fn named(&self, at: At) -> String {
        let said = self.me.js("named", json!([at.x, at.y])).await;
        said.ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }
    pub async fn pick(&self, at: At) -> Result<Picked, String> {
        let code = format!("{}({}, {})", PICK.trim(), at.x, at.y);
        let with = json!({"expression":code,"returnByValue":true});
        let said = self.me.ask("Runtime.evaluate", with).await?;
        let it = &said["result"]["value"];
        if it.is_null() {
            return Err("there is nothing at this place".into());
        }
        serde_json::from_value(it.clone()).map_err(|e| e.to_string())
    }
    /// The words that are marked on it, also in a field.
    pub async fn taken(&self) -> Result<String, String> {
        let code = "(() => { const a = document.activeElement; \
            if (a && typeof a.value === 'string' && a.type !== 'password') { \
            try { if (a.selectionStart !== a.selectionEnd) return a.value.slice(a.selectionStart, a.selectionEnd) } \
            catch {} } return String(getSelection()) })()";
        self.runs(code).await
    }
    /// Everything that the page has kept here: what it knows of a login, and the rest.
    pub async fn forget(&self) -> Result<(), String> {
        self.me
            .ask("Network.clearBrowserCookies", json!({}))
            .await?;
        self.me
            .ask("Network.clearBrowserCache", json!({}))
            .await
            .ok();
        let place = self.me.face.state().place;
        if let Ok(u) = url::Url::parse(&place) {
            let with = json!({"origin":u.origin().ascii_serialization(),"storageTypes":"all"});
            self.me.ask("Storage.clearDataForOrigin", with).await.ok();
        }
        Ok(())
    }
    pub async fn close(&self) {
        self.me.face.set(|s| s.gone = true);
        let w = &self.browser.wire;
        w.deaf(&self.me.session);
        let with = json!({"targetId":self.target});
        w.ask("", "Target.closeTarget", with).await.ok();
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        let w = &self.browser.wire;
        w.deaf(&self.me.session);
        w.tell("", "Target.closeTarget", json!({"targetId":self.target}))
    }
}
fn fails(said: &V) -> Result<(), String> {
    match said["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(()),
    }
}
/// An error of the page with the place it comes from.
fn failure(e: &V) -> Option<String> {
    if e.is_null() {
        return None;
    }
    let said = e["exception"]["description"]
        .as_str()
        .or(e["exception"]["value"].as_str())
        .or(e["text"].as_str())?;
    Some(said.lines().take(6).collect::<Vec<_>>().join("\n"))
}
/// `net::ERR_CONNECTION_REFUSED` in words.
fn plainly(code: &str) -> String {
    let code = code.trim_start_matches("net::");
    match code {
        c if c == "ERR_CONNECTION_REFUSED" || c.contains("Connection refused") => {
            "nobody listens there. Is the server running?".into()
        }
        "ERR_NAME_NOT_RESOLVED" => "there is no such name".into(),
        "ERR_INTERNET_DISCONNECTED" => "there is no network".into(),
        "ERR_CONNECTION_TIMED_OUT" | "ERR_TIMED_OUT" => "it does not answer".into(),
        "ERR_FILE_NOT_FOUND" => "there is no such file".into(),
        "ERR_ABORTED" => "it was stopped, or it is a file to be saved".into(),
        "ERR_TOO_MANY_REDIRECTS" => "it sends from one address to another without an end".into(),
        c if c.starts_with("ERR_CERT") || c.starts_with("ERR_SSL") => {
            "its certificate is not good".into()
        }
        c => match c.strip_prefix("ERR_") {
            Some(c) => c.to_lowercase().replace('_', " "),
            None => c.into(),
        },
    }
}
/// When a picture was taken last, in seconds. The page has the size of that picture meanwhile, and a frame of this time
/// comes after the end of it sometimes: what counts is when it was drawn.
#[derive(Default)]
struct Shoots {
    from: f64,
    to: f64,
}
impl Shoots {
    fn begins(&mut self, now: f64) {
        // one right after the other are one time
        if now - self.to > 0.2 {
            self.from = now
        }
        self.to = f64::INFINITY
    }
    fn ends(&mut self, now: f64) {
        self.to = now
    }
    fn spoils(&self, drawn: Option<f64>) -> bool {
        // the time of a frame is when it will be on a screen: up to two pictures later
        self.to.is_infinite() || drawn.is_some_and(|t| t >= self.from && t <= self.to + 0.035)
    }
}
fn now() -> f64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap_or_default().as_secs_f64()
}
fn face_of(dark: bool) -> V {
    let word = if dark { "dark" } else { "light" };
    json!({"features":[{"name":"prefers-color-scheme","value":word}]})
}

/// What a browser is told of a hand.
fn mouse(t: Touch) -> V {
    let (kind, x, y, mut with) = match t {
        Touch::Down { x, y, count, right } => {
            let b = if right { ("right", 2) } else { ("left", 1) };
            let n = count.max(1);
            (
                "mousePressed",
                x,
                y,
                json!({"button":b.0,"buttons":b.1,"clickCount":n}),
            )
        }
        Touch::Up { x, y, count, right } => {
            let b = if right { "right" } else { "left" };
            let n = count.max(1);
            (
                "mouseReleased",
                x,
                y,
                json!({"button":b,"buttons":0,"clickCount":n}),
            )
        }
        Touch::Move { x, y } => ("mouseMoved", x, y, json!({})),
        Touch::Wheel { x, y, dx, dy } => ("mouseWheel", x, y, json!({"deltaX":dx,"deltaY":dy})),
    };
    (with["type"], with["x"], with["y"]) = (json!(kind), json!(x), json!(y));
    with
}
impl Inner {
    async fn ask(&self, name: &str, with: V) -> Result<V, String> {
        self.browser.wire.ask(&self.session, name, with).await
    }
    fn tell(&self, name: &str, with: V) {
        self.browser.wire.tell(&self.session, name, with)
    }
    /// Calls one of the functions of our script in the page, which is put there when it is not.
    async fn js(&self, name: &str, args: V) -> Result<V, String> {
        for again in [true, false] {
            let world = self.world().await?;
            let args: Vec<String> = args
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| a.to_string())
                .collect();
            let call = format!("globalThis.__look.{name}({})", args.join(","));
            let mut with = json!({"expression":call,"awaitPromise":true,"returnByValue":true});
            if let Some(id) = world {
                with["contextId"] = json!(id)
            }
            let said = match self.ask("Runtime.evaluate", with).await {
                Ok(v) => v,
                // the page has just become another one
                Err(e) if again && e.contains("context") => {
                    *self.world.lock().unwrap() = None;
                    continue;
                }
                Err(e) => return Err(e),
            };
            if let Some(e) = failure(&said["exceptionDetails"]) {
                if again && (e.contains("__look") || e.contains("undefined")) {
                    *self.world.lock().unwrap() = None;
                    continue;
                }
                return Err(e);
            }
            return Ok(said["result"]["value"].clone());
        }
        Err("the page does not stand still".into())
    }
    async fn world(&self) -> Result<Option<i64>, String> {
        let known = *self.world.lock().unwrap();
        if known.is_some() {
            return Ok(known);
        }
        let mut id = None;
        if !self.plain.load(Ordering::Relaxed) {
            let frame = self.frame.lock().unwrap().clone();
            let with = json!({"frameId":frame,"worldName":"argonaut"});
            match self.ask("Page.createIsolatedWorld", with).await {
                Ok(v) => id = v["executionContextId"].as_i64(),
                Err(e) if e == GONE => return Err(e),
                Err(_) => self.plain.store(true, Ordering::Relaxed),
            }
        }
        let mut with = json!({"expression":LOOK,"returnByValue":true});
        if let Some(id) = id {
            with["contextId"] = json!(id)
        }
        self.ask("Runtime.evaluate", with).await?;
        *self.world.lock().unwrap() = id;
        Ok(id)
    }
    /// Something of it is asked from a server, and will be here soon.
    fn busy(&self) -> bool {
        self.open.lock().unwrap().values().any(|a| !a.stays)
    }
    fn cast(&self) {
        let most = *self.cast.lock().unwrap();
        if let Some((w, h)) = most {
            let with =
                json!({"format":"jpeg","quality":72,"maxWidth":w,"maxHeight":h,"everyNthFrame":1});
            self.tell("Page.startScreencast", with)
        }
    }
    async fn capture(self: &Arc<Self>, with: V) -> Result<V, String> {
        let me = self.clone();
        // it goes on to its end, also when nobody waits for it any more
        let shot = tokio::spawn(async move {
            let _still = me.still.lock().await;
            me.shoots.lock().unwrap().begins(now());
            let said = me.ask("Page.captureScreenshot", with).await;
            me.shoots.lock().unwrap().ends(now());
            said
        });
        shot.await.map_err(|_| GONE.to_owned())?
    }
    /// It may look different now, so there will be a sharp picture when it rests again.
    fn stir(&self) {
        *self.moved.lock().unwrap() = (Instant::now(), false)
    }
    async fn named(&self) {
        if let Ok(p) = self.js("place", json!([])).await {
            let title = p["title"].as_str().unwrap_or_default().to_owned();
            self.face.set(|s| s.title = title)
        }
        if let Ok(all) = self.ask("Page.getNavigationHistory", json!({})).await {
            let at = all["currentIndex"].as_u64().unwrap_or(0);
            let n = all["entries"].as_array().map_or(0, |e| e.len() as u64);
            // the first one is the empty page that it has begun with
            self.face
                .set(|s| (s.back, s.forward) = (at > 1, at + 1 < n))
        }
    }
    async fn listen(self: Arc<Self>, mut news: mpsc::UnboundedReceiver<(String, V)>) {
        while let Some((name, v)) = news.recv().await {
            self.heard(&name, &v)
        }
        self.face.set(|s| {
            s.gone = true;
            s.loading = false
        })
    }
    fn heard(self: &Arc<Self>, name: &str, v: &V) {
        let main = |v: &V| {
            let f = self.frame.lock().unwrap();
            v["frameId"].as_str().is_none_or(|id| id == *f)
        };
        match name {
            "Page.screencastFrame" => {
                let drawn = v["metadata"]["timestamp"].as_f64();
                if !self.shoots.lock().unwrap().spoils(drawn) {
                    let data = v["data"].as_str().unwrap_or_default();
                    self.face.show("image/jpeg", data.into(), false);
                }
                self.stir();
                // the next one comes when this one was taken: not more than a screen shows
                let (me, id) = (self.clone(), v["sessionId"].clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(14)).await;
                    me.tell("Page.screencastFrameAck", json!({"sessionId":id}))
                });
            }
            "Page.frameNavigated" if v["frame"]["parentId"].is_null() => {
                let f = &v["frame"];
                let url = f["url"].as_str().unwrap_or_default();
                *self.frame.lock().unwrap() = f["id"].as_str().unwrap_or_default().into();
                *self.world.lock().unwrap() = None;
                // what the old page has asked for is waited for no more, but this one is still on its way
                let own = f["loaderId"].as_str().unwrap_or_default();
                self.open.lock().unwrap().retain(|id, _| id == own);
                let broken = f["unreachableUrl"].as_str();
                self.face.set(|s| {
                    s.place = broken.unwrap_or(url).into();
                    s.title.clear();
                    if broken.is_none() {
                        s.error.clear()
                    }
                });
                self.started.fetch_add(1, Ordering::Relaxed);
            }
            "Page.navigatedWithinDocument" if main(v) => {
                let url = v["url"].as_str().unwrap_or_default().to_owned();
                self.face.set(|s| s.place = url);
                let me = self.clone();
                tokio::spawn(async move { me.named().await });
            }
            "Page.frameStartedLoading" if main(v) => self.face.set(|s| s.loading = true),
            "Page.frameStoppedLoading" if main(v) => {
                self.face.set(|s| s.loading = false);
                self.stir();
                let me = self.clone();
                tokio::spawn(async move { me.named().await });
            }
            "Runtime.executionContextsCleared" => *self.world.lock().unwrap() = None,
            "Runtime.consoleAPICalled" => self.console(v),
            "Runtime.exceptionThrown" => {
                let e = &v["exceptionDetails"];
                self.face.say(Row {
                    kind: "error",
                    text: failure(e).unwrap_or_else(|| "an error without words".into()),
                    from: place(&e["url"], &e["lineNumber"], &e["columnNumber"]),
                    ..Default::default()
                })
            }
            "Log.entryAdded" => {
                let e = &v["entry"];
                // what a server says is told with its request
                if e["source"] != "network" {
                    self.face.say(Row {
                        kind: level(&e["level"]),
                        text: e["text"].as_str().unwrap_or_default().into(),
                        from: place(&e["url"], &e["lineNumber"], &V::Null),
                        ..Default::default()
                    })
                }
            }
            "Network.requestWillBeSent" => self.asks(v),
            "Network.responseReceived" => {
                let id = v["requestId"].as_str().unwrap_or_default();
                if let Some(a) = self.open.lock().unwrap().get_mut(id) {
                    a.status = v["response"]["status"].as_u64();
                    a.stays |= v["response"]["mimeType"] == "text/event-stream"
                }
                // code that does not read the answer to its end leaves it open for ever
                let (me, id, at) = (self.clone(), id.to_owned(), v["timestamp"].as_f64());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    let mut row = None;
                    if let Some(a) = me.open.lock().unwrap().get_mut(&id)
                        && !a.told
                    {
                        (a.told, a.stays) = (true, true);
                        row = Some(Row {
                            kind: "net",
                            text: a.method.clone(),
                            from: a.url.clone(),
                            status: a.status,
                            ms: at.map(|at| ((at - a.at) * 1000.).max(0.) as u64),
                            ..Default::default()
                        })
                    }
                    if let Some(row) = row {
                        me.face.say(row)
                    }
                });
            }
            "Network.loadingFinished" | "Network.loadingFailed" => self.asked(name, v),
            "Page.javascriptDialogOpening" => {
                let kind = v["type"].as_str().unwrap_or("alert");
                let text = v["message"].as_str().unwrap_or_default();
                self.face.say(Row {
                    kind: "warn",
                    text: format!("{kind}: {text} (answered with yes)"),
                    ..Default::default()
                });
                let with = json!({"accept":true,"promptText":v["defaultPrompt"]});
                self.tell("Page.handleJavaScriptDialog", with)
            }
            "Page.windowOpen" => {
                // one window is enough: what wants another one is opened here
                let url = v["url"].as_str().unwrap_or_default().to_owned();
                if url.starts_with("http") {
                    self.tell("Page.navigate", json!({"url":url}))
                }
            }
            "Page.fileChooserOpened" => self.face.say(Row {
                kind: "warn",
                text: "the page wants a file to be chosen. That is not done here".into(),
                ..Default::default()
            }),
            "Inspector.targetCrashed" => self.face.set(|s| {
                s.loading = false;
                s.error = "the page has crashed. Load it again".into()
            }),
            _ => {}
        }
    }
    fn console(&self, v: &V) {
        let words: Vec<String> = v["args"]
            .as_array()
            .into_iter()
            .flatten()
            .map(said)
            .collect();
        // the colours that some write into their lines are not for reading
        let words = match words.split_first() {
            Some((first, rest)) if first.contains("%c") => {
                let styles = first.matches("%c").count();
                let mut out = vec![first.replace("%c", "")];
                out.extend(rest.iter().skip(styles).cloned());
                out
            }
            _ => words,
        };
        let top = &v["stackTrace"]["callFrames"][0];
        self.face.say(Row {
            kind: level(&v["type"]),
            text: words.join(" "),
            from: place(&top["url"], &top["lineNumber"], &top["columnNumber"]),
            ..Default::default()
        })
    }
    fn asks(&self, v: &V) {
        let url = v["request"]["url"].as_str().unwrap_or_default();
        // a browser looks for this one by itself, and most pages that are being built have none
        let own =
            v["type"] == "Other" && url::Url::parse(url).is_ok_and(|u| u.path() == "/favicon.ico");
        if url.starts_with("data:") || url.starts_with("blob:") || own {
            return;
        }
        let id = v["requestId"].as_str().unwrap_or_default().to_owned();
        let asked = Asked {
            method: v["request"]["method"].as_str().unwrap_or("GET").into(),
            url: url.into(),
            at: v["timestamp"].as_f64().unwrap_or(0.),
            status: None,
            stays: matches!(
                v["type"].as_str(),
                Some("WebSocket" | "EventSource" | "Media" | "Ping")
            ),
            told: false,
        };
        let was = self.open.lock().unwrap().insert(id, asked);
        // it was sent on from another address
        if let (Some(was), Some(status)) = (was, v["redirectResponse"]["status"].as_u64()) {
            self.face.say(Row {
                kind: "net",
                text: was.method,
                from: was.url,
                status: Some(status),
                ..Default::default()
            })
        }
    }
    fn asked(&self, name: &str, v: &V) {
        let id = v["requestId"].as_str().unwrap_or_default();
        let Some(a) = self.open.lock().unwrap().remove(id) else {
            return;
        };
        let failed = name.ends_with("Failed");
        if a.told || failed && v["canceled"] == true {
            return;
        }
        let took = v["timestamp"].as_f64().unwrap_or(a.at) - a.at;
        let text = match v["errorText"].as_str().filter(|_| failed) {
            Some(e) => format!("{} · {}", a.method, plainly(e)),
            None => a.method,
        };
        // whoever has no answer at all has failed as well
        let status = if failed {
            a.status.or(Some(599))
        } else {
            a.status
        };
        self.face.say(Row {
            kind: "net",
            text,
            from: a.url,
            status,
            ms: Some((took * 1000.).max(0.) as u64),
            bytes: v["encodedDataLength"].as_f64().map(|n| n.max(0.) as u64),
            ..Default::default()
        })
    }
}
fn level(v: &V) -> &'static str {
    match v.as_str() {
        Some("error" | "assert") => "error",
        Some("warning") => "warn",
        _ => "log",
    }
}
fn place(url: &V, line: &V, column: &V) -> String {
    let url = url.as_str().unwrap_or_default();
    match (line.as_u64(), column.as_u64()) {
        _ if url.is_empty() => String::new(),
        (Some(l), Some(c)) => format!("{url}:{}:{}", l + 1, c + 1),
        (Some(l), None) => format!("{url}:{}", l + 1),
        _ => url.into(),
    }
}
/// A value of a page in a line.
fn said(v: &V) -> String {
    if let Some(t) = v["value"].as_str() {
        return t.into();
    }
    if !v["value"].is_null() {
        return v["value"].to_string();
    }
    let preview = &v["preview"];
    if let Some(all) = preview["properties"].as_array() {
        let list = preview["subtype"] == "array";
        let inner: Vec<String> = all
            .iter()
            .take(12)
            .map(|p| {
                let value = p["value"].as_str().unwrap_or("…");
                match list {
                    true => value.to_owned(),
                    false => format!("{}: {value}", p["name"].as_str().unwrap_or_default()),
                }
            })
            .collect();
        let inner = inner.join(", ");
        return match (list, v["className"].as_str()) {
            (true, _) => format!("[{inner}]"),
            (_, Some(c)) if c != "Object" && preview["subtype"] != "error" => {
                format!("{c} {{{inner}}}")
            }
            (_, Some(c)) if c != "Object" => v["description"].as_str().unwrap_or(c).to_owned(),
            _ => format!("{{{inner}}}"),
        };
    }
    match v["description"].as_str() {
        Some(d) => d.into(),
        None => v["type"].as_str().unwrap_or("undefined").into(),
    }
}
/// When nothing has moved for a moment, the picture that moved is followed by one with every dot.
async fn rests(me: std::sync::Weak<Inner>) {
    loop {
        tokio::time::sleep(Duration::from_millis(60)).await;
        let Some(me) = me.upgrade() else { return };
        if me.face.state().gone {
            return;
        }
        let (at, done) = *me.moved.lock().unwrap();
        let looks = me.cast.lock().unwrap().is_some();
        if done || !looks || at.elapsed() < Duration::from_millis(160) {
            continue;
        }
        me.moved.lock().unwrap().1 = true;
        let with = json!({"format":"jpeg","quality":90});
        if let Ok(v) = me.capture(with).await
            && let Some(data) = v["data"].as_str()
        {
            // it has moved again while this one was taken
            if me.moved.lock().unwrap().1 {
                me.face.show("image/jpeg", data.into(), true)
            }
        }
    }
}
/// What the address of a page means for who may touch it.
pub fn foreign(place: &str) -> Option<String> {
    (!own(place)).then(|| crate::host(place))
}
