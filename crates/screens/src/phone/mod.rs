//! A phone on this computer: the simulator of Xcode, x86sim where there is no Xcode, and the emulator of Android. All
//! three are programs of others, and are asked through their commands; what differs is in a file of its own for each.
mod apple;
mod droid;
mod x86;

use std::{
    collections::{HashMap, HashSet},
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;
use tokio::{process::Command, sync::Notify};

use crate::{
    Area, At, Size, Touch,
    face::{Face, Row},
    keys::Key,
    look::{Look, Mark},
    picture::Picture,
};
pub use apple::AXE;

/// Which program a phone belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Xcode,
    X86sim,
    Android,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Device {
    pub kind: Kind,
    pub id: String,
    pub name: String,
    /// `iOS 27.2`
    pub os: String,
    pub on: bool,
    /// it lies on the desk, and is no simulator
    pub real: bool,
    /// `phone`, `tablet`, `watch`, `tv`
    pub shape: &'static str,
}
/// The programs that were found.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    pub x86sim: Option<PathBuf>,
    /// where x86sim keeps its phones, when that is not for itself to find
    pub x86root: Option<PathBuf>,
    pub xcrun: Option<PathBuf>,
    pub axe: Option<PathBuf>,
    pub adb: Option<PathBuf>,
    pub emulator: Option<PathBuf>,
}
impl Tools {
    /// `own` is the folder that our own programs are loaded into.
    pub fn find(own: &Path) -> Self {
        use argonaut_platform::which;
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        let is = |p: PathBuf| Some(p).filter(|p| p.is_file());
        let mac = cfg!(target_os = "macos");
        let root = std::env::var_os("X86SIM_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/share/x86sim"));
        let x86sim = is(root.join("cli/x86sim"));
        let sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
            .iter()
            .find_map(|n| std::env::var_os(n).map(PathBuf::from))
            .unwrap_or_else(|| match mac {
                true => home.join("Library/Android/sdk"),
                false => home.join("Android/Sdk"),
            });
        Self {
            x86root: x86sim.is_some().then(|| root.clone()),
            x86sim: x86sim.or_else(|| which("x86sim")).filter(|_| !mac),
            xcrun: which("xcrun").filter(|_| mac),
            axe: is(own.join("axe/axe"))
                .or_else(|| which("axe"))
                .filter(|_| mac),
            adb: is(sdk.join("platform-tools/adb")).or_else(|| which("adb")),
            emulator: is(sdk.join("emulator/emulator")).or_else(|| which("emulator")),
        }
    }
    /// Every phone that could be looked at.
    pub async fn devices(&self) -> Vec<Device> {
        let (a, b, c) = tokio::join!(apple::list(self), x86::list(self), droid::list(self));
        let mut all = [a, b, c].concat();
        all.sort_by_key(|d| !d.on);
        all
    }
}

/// One thing on the screen, as any of the three tells it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Node {
    pub role: String,
    pub name: String,
    pub value: String,
    /// the name that the code has given it
    pub id: String,
    pub area: Area,
    pub states: Vec<&'static str>,
    pub deep: usize,
}
impl Node {
    fn acts(&self) -> bool {
        matches!(
            self.role.as_str(),
            "button"
                | "link"
                | "textbox"
                | "switch"
                | "checkbox"
                | "radio"
                | "slider"
                | "tab"
                | "cell"
                | "icon"
                | "key"
                | "stepper"
                | "picker"
                | "menuitem"
                | "clickable"
        )
    }
}

enum Kit {
    Apple(apple::Apple),
    X86(x86::X86),
    Droid(droid::Droid),
}
/// The same question to whichever it is.
macro_rules! each {
    ($me:expr, $k:ident => $do:expr) => {
        match &$me {
            Kit::Apple($k) => $do,
            Kit::X86($k) => $do,
            Kit::Droid($k) => $do,
        }
    };
}

/// How long what was seen on it holds good for a pointer.
const NEAR: Duration = Duration::from_secs(3);

pub struct Phone {
    pub device: Device,
    me: Arc<Inner>,
}
struct Inner {
    kit: Kit,
    face: Arc<Face>,
    /// the names that were given to what is on the screen: by role, words and which of them
    names: Mutex<(u64, HashMap<String, String>)>,
    last: Mutex<Look>,
    /// what was on it a moment ago, for someone who points
    near: tokio::sync::Mutex<Option<(Instant, Vec<Node>)>>,
    /// someone looks
    eyes: tokio::sync::watch::Sender<bool>,
    /// something was done, so it looks different soon
    stirred: Notify,
    /// where a finger went down, and how far a wheel was turned
    finger: Mutex<Option<(At, Instant)>>,
    wheel: Mutex<Option<(At, f64, f64)>>,
}

impl Phone {
    /// Starts it when it is off. That can take minutes, and its face says how far it is.
    pub async fn open(device: Device, tools: &Tools, face: Arc<Face>) -> Result<Self, String> {
        face.set(|s| {
            s.title = device.name.clone();
            s.loading = true;
            if !device.on {
                s.wait = format!("{} starts", device.name)
            }
        });
        let kit = match device.kind {
            Kind::Xcode => Kit::Apple(apple::Apple::open(&device, tools).await?),
            Kind::X86sim => Kit::X86(x86::X86::open(&device, tools).await?),
            Kind::Android => Kit::Droid(droid::Droid::open(&device, tools).await?),
        };
        let me = Arc::new(Inner {
            kit,
            face,
            names: Default::default(),
            last: Default::default(),
            near: Default::default(),
            eyes: tokio::sync::watch::channel(false).0,
            stirred: Notify::new(),
            finger: Default::default(),
            wheel: Default::default(),
        });
        let (first, dark) = tokio::join!(me.see(), async { each!(me.kit, k => k.is_dark().await) });
        let first = first?;
        me.face.set(|s| {
            s.dark = dark;
            s.size = Size {
                w: first.w.round() as u32,
                h: first.h.round() as u32,
                dots: 2.,
                hand: true,
            };
            s.loading = false;
            s.wait.clear()
        });
        me.show(&first);
        tokio::spawn(frames(Arc::downgrade(&me), me.eyes.subscribe()));
        tokio::spawn(wheel(Arc::downgrade(&me)));
        Ok(Self { device, me })
    }
    pub fn face(&self) -> &Arc<Face> {
        &self.me.face
    }
    pub async fn look(&self, all: bool, _from: &str) -> Result<Look, String> {
        let nodes = each!(self.me.kit, k => k.nodes().await)?;
        let size = self.me.face.state().size;
        let front = each!(self.me.kit, k => k.front().await);
        let look = self.me.told(nodes, size, all, front);
        self.me.face.set(|s| s.place = look.place.clone());
        *self.me.last.lock().unwrap() = look.clone();
        Ok(look)
    }
    pub fn called(&self, id: &str) -> String {
        self.me.last.lock().unwrap().called(id)
    }
    pub async fn news(&self) -> Result<String, String> {
        let was = self.me.last.lock().unwrap().clone();
        Ok(self.look(false, "").await?.since(&was))
    }
    pub async fn shot(&self, dots: f64, part: Option<Area>) -> Result<Picture, String> {
        let p = self.me.see().await?;
        self.me.show(&p);
        p.cut(dots, part)
    }
    pub fn watch(&self, on: bool) {
        self.me.eyes.send_replace(on);
    }
    /// Until the picture is the same twice in a row.
    pub async fn settle(&self) {
        let end = Instant::now() + Duration::from_secs(6);
        tokio::time::sleep(Duration::from_millis(250)).await;
        let mut was = None;
        while Instant::now() < end {
            let Ok(p) = self.me.see().await else { return };
            let now = p.print();
            self.me.show(&p);
            if was == Some(now) {
                return;
            }
            was = Some(now);
            tokio::time::sleep(Duration::from_millis(120)).await
        }
    }

    // ── a hand on it ──
    /// A finger of a person. A phone that is asked through commands hears of it when the finger is up again.
    pub fn touch(&self, t: Touch) {
        let me = self.me.clone();
        match t {
            Touch::Down { x, y, .. } => {
                *me.finger.lock().unwrap() = Some((At { x, y }, Instant::now()))
            }
            Touch::Up { x, y, .. } => {
                let Some((from, when)) = me.finger.lock().unwrap().take() else {
                    return;
                };
                let (to, took) = (At { x, y }, when.elapsed());
                let far = (to.x - from.x).hypot(to.y - from.y);
                tokio::spawn(async move {
                    let done = if far < 7. {
                        each!(me.kit, k => k.tap(from, took).await)
                    } else {
                        let took = took.clamp(Duration::from_millis(80), Duration::from_secs(2));
                        each!(me.kit, k => k.drag(from, to, took, Duration::ZERO).await)
                    };
                    me.after(done)
                });
            }
            Touch::Move { .. } => {}
            Touch::Wheel { x, y, dx, dy } => {
                let mut w = me.wheel.lock().unwrap();
                let (_, a, b) = w.unwrap_or((At { x, y }, 0., 0.));
                *w = Some((At { x, y }, a + dx, b + dy))
            }
        }
    }
    pub async fn tap(&self, at: At, count: u32, hold: Duration) -> Result<(), String> {
        for _ in 0..count.max(1) {
            each!(self.me.kit, k => k.tap(at, hold).await)?
        }
        self.me.stirred.notify_one();
        Ok(())
    }
    pub async fn drag(&self, from: At, to: At, hold: Duration) -> Result<(), String> {
        let took = Duration::from_millis(350);
        each!(self.me.kit, k => k.drag(from, to, took, hold).await)?;
        self.me.stirred.notify_one();
        Ok(())
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        each!(self.me.kit, k => k.key(key).await)?;
        self.me.stirred.notify_one();
        Ok(())
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        each!(self.me.kit, k => k.text(text).await)?;
        self.me.stirred.notify_one();
        Ok(())
    }
    /// `home`, `lock`, `back`, `volume-up`, `volume-down`, `left` and `right` for a turn.
    pub async fn button(&self, name: &str) -> Result<(), String> {
        let name = name.trim_start_matches("rotate-");
        each!(self.me.kit, k => k.button(name).await)?;
        if matches!(name, "left" | "right") {
            self.turned().await
        }
        self.me.stirred.notify_one();
        Ok(())
    }
    async fn turned(&self) {
        tokio::time::sleep(Duration::from_millis(700)).await;
        if let Ok(p) = self.me.see().await {
            self.me
                .face
                .set(|s| (s.size.w, s.size.h) = (p.w.round() as u32, p.h.round() as u32))
        }
    }
    /// Where a thing is, by its name from the last look. It is looked for anew, since it may have moved.
    pub async fn spot(&self, id: &str) -> Result<Area, String> {
        let look = self.look(true, "").await?;
        match look.mark(id) {
            Some(m) => Ok(m.area),
            None => Err(format!("{id} is not there any more. Look again")),
        }
    }
    /// The field gets the keyboard, and is emptied when that is wanted.
    pub async fn focus(&self, id: &str, clear: bool) -> Result<(), String> {
        let area = self.spot(id).await?;
        self.tap(area.middle(), 1, Duration::ZERO).await?;
        tokio::time::sleep(Duration::from_millis(350)).await;
        if clear {
            each!(self.me.kit, k => k.clear().await)?
        }
        Ok(())
    }
    /// Its content moves by so many points.
    pub async fn scroll(&self, at: Option<At>, dx: f64, dy: f64) -> Result<(), String> {
        self.me.rolls(at, dx, dy).await?;
        self.me.stirred.notify_one();
        Ok(())
    }
    pub async fn waits(&self, what: &str, gone: bool, most: Duration) -> Result<bool, String> {
        let end = Instant::now() + most;
        loop {
            let look = self.look(false, "").await?;
            let what = what.trim();
            let there = look.mark(what).is_some()
                || look
                    .lines
                    .iter()
                    .any(|l| l.to_lowercase().contains(&what.to_lowercase()));
            if there != gone {
                return Ok(true);
            }
            if Instant::now() > end {
                return Ok(false);
            }
            tokio::time::sleep(Duration::from_millis(200)).await
        }
    }
    /// An address, or the name of a program on it.
    pub async fn go(&self, what: &str) -> Result<(), String> {
        let what = what.trim();
        if what.contains("://") || what.starts_with("mailto:") || what.starts_with("tel:") {
            each!(self.me.kit, k => k.visit(what).await)?
        } else {
            each!(self.me.kit, k => k.launch(what).await)?
        }
        self.me.stirred.notify_one();
        Ok(())
    }
    /// Puts a program on it, and tells its name there.
    pub async fn install(&self, file: &Path) -> Result<String, String> {
        if !file.exists() {
            return Err(format!("there is no {}", file.display()));
        }
        each!(self.me.kit, k => k.install(file).await)
    }
    pub async fn stop(&self, app: &str) -> Result<(), String> {
        each!(self.me.kit, k => k.stop(app).await)
    }
    /// The programs that were put on it: their name there, and the one people see.
    pub async fn apps(&self) -> Result<Vec<(String, String)>, String> {
        each!(self.me.kit, k => k.apps().await)
    }
    pub async fn dark(&self, on: bool) -> Result<(), String> {
        each!(self.me.kit, k => k.dark(on).await)?;
        self.me.face.set(|s| s.dark = on);
        self.me.stirred.notify_one();
        Ok(())
    }
    /// How large the letters are: `small`, `normal`, `large`, `huge`.
    pub async fn letters(&self, size: &str) -> Result<(), String> {
        each!(self.me.kit, k => k.letters(size).await)?;
        self.me.stirred.notify_one();
        Ok(())
    }
    /// The size of the letters in its own words, to put them back as they were.
    pub async fn scaled(&self) -> Option<String> {
        each!(self.me.kit, k => k.scaled().await)
    }
    pub async fn scale(&self, to: &str) -> Result<(), String> {
        each!(self.me.kit, k => k.scale(to).await)?;
        self.me.stirred.notify_one();
        Ok(())
    }
    /// What a program has written since `seconds`, and how it has ended when it has.
    pub async fn logs(&self, app: &str, seconds: u64) -> Result<String, String> {
        each!(self.me.kit, k => k.logs(app, seconds).await)
    }
    pub async fn under(&self, at: At) -> Option<(Area, String)> {
        // a phone takes its time to tell this, and a pointer asks often
        let mut near = self.me.near.lock().await;
        if near.as_ref().is_none_or(|n| n.0.elapsed() > NEAR) {
            let nodes = each!(self.me.kit, k => k.nodes().await).ok()?;
            *near = Some((Instant::now(), nodes));
        }
        let n = smallest(&near.as_ref()?.1, at)?;
        Some((n.area, format!("{} {}", n.role, n.name).trim().to_owned()))
    }
    /// The smallest thing at a place, with what is told of it.
    pub async fn pick(&self, at: At) -> Result<crate::page::Picked, String> {
        let nodes = each!(self.me.kit, k => k.nodes().await)?;
        let n = smallest(&nodes, at).ok_or("there is nothing at this place")?;
        let mut styles = serde_json::Map::new();
        for (k, v) in [("identifier", &n.id), ("value", &n.value)] {
            if !v.is_empty() {
                styles.insert(k.into(), v.clone().into());
            }
        }
        if !n.states.is_empty() {
            styles.insert("state".into(), n.states.join(", ").into());
        }
        let size = format!("{}×{} at {},{}", n.area.w, n.area.h, n.area.x, n.area.y);
        styles.insert("frame".into(), size.into());
        Ok(crate::page::Picked {
            name: n.role.clone(),
            text: n.name.clone(),
            styles,
            area: n.area,
            ..Default::default()
        })
    }
    pub async fn close(&self, off: bool) {
        self.watch(false);
        self.me.face.set(|s| s.gone = true);
        if off {
            each!(self.me.kit, k => k.off().await)
        }
    }
}
/// A list tells its rows a second time, and a row is a button with a button of the same words in it, with a text of the
/// same words in that. Each is told once, and the arrow at the end of a row not at all.
fn once(nodes: Vec<Node>) -> Vec<Node> {
    let mut seen = HashSet::new();
    let mut out: Vec<Node> = vec![];
    // what stands around: how deep it was, and which one of those that are told it is
    let mut around: Vec<(usize, Option<usize>)> = vec![];
    for mut n in nodes {
        while around.last().is_some_and(|a| a.0 >= n.deep) {
            around.pop();
        }
        let over = around.last().and_then(|a| a.1);
        let a = n.area;
        let at = [a.x, a.y, a.w, a.h].map(|v| v.round() as i64);
        let again = !seen.insert((
            n.role.clone(),
            n.name.clone(),
            n.value.clone(),
            n.id.clone(),
            at,
        ));
        let echo = over.map(|i| &out[i]).is_some_and(|o| {
            let same = !n.name.is_empty() && n.name == o.name && n.value.is_empty();
            let arrow = [&n.name, &n.id].iter().any(|t| t.starts_with("chevron"));
            o.acts() && (same && n.states == o.states || same && !n.acts() || arrow)
        });
        let deep = n.deep;
        if again || echo {
            around.push((deep, over));
            continue;
        }
        n.deep = over.map_or(0, |i| out[i].deep + 1);
        around.push((deep, Some(out.len())));
        out.push(n)
    }
    out
}
fn smallest(nodes: &[Node], at: At) -> Option<&Node> {
    nodes
        .iter()
        .filter(|n| {
            let a = n.area;
            let inside = at.x >= a.x && at.y >= a.y && at.x <= a.x + a.w && at.y <= a.y + a.h;
            inside && a.w * a.h > 0.
        })
        .min_by(|a, b| (a.area.w * a.area.h).total_cmp(&(b.area.w * b.area.h)))
}

impl Inner {
    async fn see(&self) -> Result<Picture, String> {
        each!(self.kit, k => k.see().await)
    }
    fn show(&self, p: &Picture) {
        self.face.show(p.kind, STANDARD.encode(&p.data), true)
    }
    /// What a person has done has come to nothing: they are told, since nobody waits for the answer.
    fn after(&self, done: Result<(), String>) {
        if let Err(e) = done {
            self.face.say(Row {
                kind: "warn",
                text: e,
                ..Default::default()
            })
        }
        self.stirred.notify_one()
    }
    async fn rolls(&self, at: Option<At>, dx: f64, dy: f64) -> Result<(), String> {
        let size = self.face.state().size;
        let (w, h) = (size.w as f64, size.h as f64);
        let from = at.unwrap_or(At {
            x: w / 2.,
            y: h / 2.,
        });
        // the finger goes against what moves, and stays away from the edges, where it would mean something else
        let (low, high) = (h * 0.14, h * 0.86);
        let dy = dy.clamp(-(high - low), high - low);
        let y = from.y.clamp(low + dy.max(0.), high + dy.min(0.));
        let dx = dx.clamp(-w * 0.8, w * 0.8);
        let x = from.x.clamp(w * 0.1 + dx.max(0.), w * 0.9 + dx.min(0.));
        let to = At {
            x: x - dx,
            y: y - dy,
        };
        let took = Duration::from_millis(260);
        each!(self.kit, k => k.drag(At { x, y }, to, took, Duration::ZERO).await)
    }
    fn told(&self, nodes: Vec<Node>, size: Size, all: bool, front: String) -> Look {
        let (w, h) = (size.w as f64, size.h as f64);
        let mut look = Look {
            title: front,
            ..Default::default()
        };
        let (mut above, mut below) = (0, 0);
        let mut names = self.names.lock().unwrap();
        let mut count: HashMap<String, usize> = HashMap::new();
        for n in once(nodes) {
            let a = n.area;
            let acts = n.acts();
            // a name belongs to a thing wherever it stands now
            let key = format!(
                "{}\u{1}{}",
                n.role,
                if n.id.is_empty() { &n.name } else { &n.id }
            );
            let nth = count.entry(key.clone()).or_default();
            *nth += 1;
            let key = format!("{key}\u{1}{nth}");
            if !all && (a.y + a.h <= 0. || a.y >= h || a.x + a.w <= 0. || a.x >= w) {
                if acts {
                    *(if a.y >= h { &mut below } else { &mut above }) += 1
                }
                continue;
            }
            if n.name.is_empty() && n.value.is_empty() && n.id.is_empty() {
                continue;
            }
            let mut line = "  ".repeat(n.deep.min(5));
            if acts {
                let id = match names.1.get(&key) {
                    Some(id) => id.clone(),
                    None => {
                        names.0 += 1;
                        let id = format!("e{}", names.0);
                        names.1.insert(key, id.clone());
                        id
                    }
                };
                line += &format!("@{id} ");
                look.marks.push(Mark {
                    id,
                    role: n.role.clone(),
                    name: n.name.clone(),
                    area: a,
                });
            }
            if n.role != "text" {
                line += &n.role;
                line.push(' ')
            }
            if !n.name.is_empty() {
                line += &format!("{:?} ", short(&n.name))
            }
            let mut states: Vec<String> = n.states.iter().map(|s| s.to_string()).collect();
            if !n.value.is_empty() && n.value != n.name {
                states.insert(0, format!("= {:?}", short(&n.value)))
            }
            if !states.is_empty() {
                line += &format!("[{}] ", states.join(", "))
            }
            if !n.id.is_empty() && n.id != n.name {
                line += &format!("id={} ", n.id)
            }
            if acts {
                let m = a.middle();
                line += &format!("({},{})", m.x.round(), m.y.round())
            }
            look.lines.push(line.trim_end().into());
        }
        let more: Vec<String> = [(above, "above"), (below, "below")]
            .iter()
            .filter(|m| m.0 > 0)
            .map(|(n, w)| format!("{n} things {w}"))
            .collect();
        if !more.is_empty() {
            look.more = format!("{}: scroll to see them", more.join(", "))
        }
        look
    }
}
fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}
/// Pictures come for as long as someone looks: one after the other while it moves, and few when it rests.
async fn frames(me: std::sync::Weak<Inner>, mut eyes: tokio::sync::watch::Receiver<bool>) {
    let mut was = 0;
    let mut still = 0u32;
    loop {
        if !*eyes.borrow_and_update() {
            if eyes.changed().await.is_err() {
                return;
            }
            still = 0;
            continue;
        }
        let Some(me) = me.upgrade() else { return };
        // one that sends its pictures by itself is listened to until nobody looks any more
        let came = match &me.kit {
            Kit::Apple(k) => k.stream(&me.face, &mut eyes).await,
            Kit::Droid(k) => k.stream(&me.face, &mut eyes, &me.stirred).await,
            Kit::X86(_) => false,
        };
        if came {
            continue;
        }
        match me.see().await {
            Ok(p) => {
                let now = p.print();
                if now != was {
                    was = now;
                    still = 0;
                    me.show(&p)
                } else {
                    still += 1
                }
            }
            Err(e) => {
                let on = each!(me.kit, k => k.alive().await);
                if !on {
                    me.face.set(|s| (s.gone, s.error) = (true, e));
                    return;
                }
                tokio::time::sleep(Duration::from_millis(600)).await
            }
        }
        let pause = match still {
            0..6 => 15,
            6..30 => 150,
            _ => 450,
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(pause)) => {}
            _ = me.stirred.notified() => still = 0,
            _ = eyes.changed() => {}
        }
    }
}
/// A wheel turns in many small steps, and a phone wants one stroke.
async fn wheel(me: std::sync::Weak<Inner>) {
    loop {
        tokio::time::sleep(Duration::from_millis(110)).await;
        let Some(me) = me.upgrade() else { return };
        if me.face.state().gone {
            return;
        }
        let turned = me.wheel.lock().unwrap().take();
        if let Some((at, dx, dy)) = turned.filter(|t| t.1.abs() + t.2.abs() > 2.) {
            let done = me.rolls(Some(at), dx, dy).await;
            me.after(done)
        }
    }
}

/// Runs a program to its end, and gives what it has printed. What it says of an error is the error.
pub(crate) async fn run<S: AsRef<OsStr>>(
    program: &Path,
    args: impl IntoIterator<Item = S>,
    with: &[(&str, &OsStr)],
    most: Duration,
) -> Result<Vec<u8>, String> {
    let name = program.file_name().unwrap_or_default().to_string_lossy();
    let mut c = Command::new(program);
    c.args(args)
        .envs(with.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::time::timeout(most, c.output())
        .await
        .map_err(|_| format!("{name} has not answered in {} seconds", most.as_secs()))?
        .map_err(|e| format!("{name} does not start: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = |b: &[u8]| {
        let t = crate::serve::colorless(&String::from_utf8_lossy(b));
        t.lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n")
    };
    let (e, o) = (said(&out.stderr), said(&out.stdout));
    Err(match (e.trim(), o.trim()) {
        ("", "") => format!("{name} has failed"),
        ("", o) => o.into(),
        (e, _) => e.into(),
    })
}
/// A picture as it goes to the windows: two dots for a point at most, and not as large as a png.
pub(crate) async fn light(raw: Vec<u8>, dots: f64) -> Result<Picture, String> {
    let made = tokio::task::spawn_blocking(move || {
        let image = Picture::read(&raw)?;
        let (w, h) = (image.width() as f64 / dots, image.height() as f64 / dots);
        Picture::of(&smaller(image, dots, 2.), w, h)
    });
    made.await.map_err(|e| e.to_string())?
}
fn smaller(image: image::DynamicImage, dots: f64, most: f64) -> image::DynamicImage {
    if dots <= most + 0.1 {
        return image;
    }
    let less = |n: u32| (n as f64 * most / dots).round() as u32;
    image.thumbnail_exact(less(image.width()), less(image.height()))
}
pub(crate) fn words(b: Vec<u8>) -> String {
    String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}
const SOON: Duration = Duration::from_secs(20);
/// A folder for a moment.
pub(crate) struct Dir(pub PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}
pub(crate) fn tempdir() -> Result<Dir, String> {
    use std::{
        os::unix::fs::DirBuilderExt,
        sync::atomic::{AtomicU64, Ordering},
    };
    static N: AtomicU64 = AtomicU64::new(0);
    let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let base = base
        .filter(|b| b.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let at = base.join(format!("argonaut-screen-{}-{n}", std::process::id()));
    let made = std::fs::DirBuilder::new().mode(0o700).create(&at);
    made.map(|_| Dir(at)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_row_is_told_once() {
        let row = |role: &str, name: &str, x: f64, w: f64, deep| Node {
            role: role.into(),
            name: name.into(),
            area: Area {
                x,
                y: 9.,
                w,
                h: 50.,
            },
            deep,
            ..Default::default()
        };
        let list = [
            row("button", "Fonts", 16., 358., 0),
            row("button", "Fonts", 30., 85., 1),
            row("text", "Fonts", 30., 85., 2),
            row("text", "Three of them", 120., 85., 2),
            row("button", "chevron", 348., 10., 1),
        ];
        // and all of it a second time
        let told = once([list.clone(), list].concat());
        let told: Vec<_> = told.iter().map(|n| (n.name.as_str(), n.deep)).collect();
        assert_eq!(told, [("Fonts", 0), ("Three of them", 1)]);
        // two that only look alike are two
        let two = vec![
            row("button", "Delete", 16., 50., 0),
            row("button", "Delete", 90., 50., 0),
        ];
        assert_eq!(once(two.clone()), two);
    }
}
