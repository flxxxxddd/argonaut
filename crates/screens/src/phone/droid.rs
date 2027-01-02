//! Android: an emulator, or a phone that lies on the desk, through `adb`.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Notify, watch},
};

use super::{Device, Kind, Node, SOON, Tools, run, words};
use crate::{Area, At, face::Face, keys::Key, picture::Picture};

pub(super) struct Droid {
    adb: PathBuf,
    id: String,
    dots: f64,
    started: bool,
    /// it can take its pictures as jpeg, which needs a fifth of the time
    quick: AtomicBool,
}
/// The emulators that are off have a name only; once they run they have a door.
const OFF: &str = "avd:";

pub(super) async fn list(t: &Tools) -> Vec<Device> {
    let mut out = vec![];
    let mut named = vec![];
    if let Some(adb) = &t.adb {
        let said = run(adb, ["devices", "-l"], &[], SOON).await;
        for (id, model) in ready(&words(said.unwrap_or_default())) {
            let ask = async |what: &str| {
                let said = run(adb, ["-s", &id, "shell", "getprop", what], &[], SOON).await;
                words(said.unwrap_or_default()).trim().to_owned()
            };
            let real = !id.starts_with("emulator-");
            let avd = if real {
                String::new()
            } else {
                ask("ro.boot.qemu.avd_name").await
            };
            let os = ask("ro.build.version.release").await;
            let kind = ask("ro.build.characteristics").await;
            out.push(Device {
                kind: Kind::Android,
                name: if avd.is_empty() {
                    model.replace('_', " ")
                } else {
                    avd.replace('_', " ")
                },
                id,
                os: format!("Android {os}"),
                on: true,
                real,
                shape: if kind.contains("tablet") {
                    "tablet"
                } else {
                    "phone"
                },
            });
            named.push(avd)
        }
    }
    if let Some(e) = &t.emulator {
        let said = run(e, ["-list-avds"], &[], SOON).await;
        for avd in words(said.unwrap_or_default()).lines().map(str::trim) {
            // it prints other things between the names
            let fine = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
            if avd.is_empty() || !avd.chars().all(fine) || named.iter().any(|n| n == avd) {
                continue;
            }
            out.push(Device {
                kind: Kind::Android,
                id: format!("{OFF}{avd}"),
                name: avd.replace('_', " "),
                os: "Android".into(),
                on: false,
                real: false,
                shape: if avd.to_lowercase().contains("tablet") {
                    "tablet"
                } else {
                    "phone"
                },
            })
        }
    }
    out
}
/// `emulator-5554 device product:sdk model:Pixel_9`, and not those that do not trust us.
fn ready(said: &str) -> Vec<(String, String)> {
    let line = |l: &str| {
        let mut w = l.split_whitespace();
        let id = w.next()?;
        (w.next()? == "device").then_some(())?;
        let model = l
            .split("model:")
            .nth(1)
            .and_then(|m| m.split_whitespace().next());
        Some((id.to_owned(), model.unwrap_or(id).to_owned()))
    };
    said.lines().skip(1).filter_map(line).collect()
}

impl Droid {
    pub async fn open(d: &Device, t: &Tools) -> Result<Self, String> {
        let adb = t
            .adb
            .clone()
            .ok_or("adb is not here. It comes with the tools of Android")?;
        let mut id = d.id.clone();
        if let Some(avd) = d.id.strip_prefix(OFF) {
            let e = t
                .emulator
                .as_ref()
                .ok_or("the emulator of Android is not here")?;
            let was = ready(&words(run(&adb, ["devices", "-l"], &[], SOON).await?));
            // it stays when we go: its start takes long, and its window is the one of the person
            Command::new(e)
                .args(["-avd", avd, "-no-window", "-no-audio", "-no-boot-anim"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()
                .map_err(|e| e.to_string())?;
            let end = Instant::now() + Duration::from_secs(240);
            id = loop {
                let now = run(&adb, ["devices", "-l"], &[], SOON).await;
                let now = ready(&words(now.unwrap_or_default()));
                if let Some(new) = now.into_iter().find(|n| !was.contains(n)) {
                    break new.0;
                }
                if Instant::now() > end {
                    return Err("the emulator has not started in four minutes".into());
                }
                tokio::time::sleep(Duration::from_millis(700)).await
            };
            while Instant::now() < end {
                let args = ["-s", &id, "shell", "getprop", "sys.boot_completed"];
                let up = run(&adb, args, &[], SOON).await.unwrap_or_default();
                if words(up).trim() == "1" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(700)).await
            }
        }
        let mut me = Self {
            adb,
            id,
            dots: 1.,
            started: !d.on,
            quick: AtomicBool::new(true),
        };
        // `Physical density: 420`, and the one a person has chosen comes after it
        let said = words(me.shell("wm density").await?);
        let n = said
            .split(|c: char| !c.is_ascii_digit())
            .rfind(|n| !n.is_empty());
        me.dots = n
            .and_then(|n| n.parse::<f64>().ok())
            .map_or(1., |n| (n / 160.).max(0.5));
        Ok(me)
    }
    async fn ask(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let first = ["-s", &self.id];
        run(&self.adb, first.iter().chain(args), &[], SOON).await
    }
    async fn shell(&self, line: &str) -> Result<Vec<u8>, String> {
        self.ask(&["shell", line]).await
    }
    /// Our places are in points, and its are in dots.
    fn dot(&self, n: f64) -> i64 {
        (n * self.dots).round() as i64
    }
    pub async fn see(&self) -> Result<Picture, String> {
        if self.quick.load(Relaxed) {
            let raw = self.ask(&["exec-out", "screencap", "-j"]).await;
            match raw.ok().filter(|r| r.starts_with(JPEG)) {
                Some(raw) => return super::light(raw, self.dots).await,
                None => self.quick.store(false, Relaxed),
            }
        }
        let raw = self.ask(&["exec-out", "screencap", "-p"]).await?;
        super::light(raw, self.dots).await
    }
    /// Its pictures, until nobody looks: many while something moves there, few when it rests. False: it can not.
    pub async fn stream(
        &self,
        face: &Face,
        eyes: &mut watch::Receiver<bool>,
        stirred: &Notify,
    ) -> bool {
        if !self.quick.load(Relaxed) {
            return false;
        }
        let film = Film {
            face,
            stirred,
            turn: AtomicU64::new(0),
            last: Mutex::default(),
            still: watch::channel(0).0,
        };
        // when one of them ends the phone is gone, or it can not take such pictures
        let left = tokio::select! {
            _ = self.films(&film, 0) => false,
            _ = self.films(&film, 1) => false,
            _ = self.films(&film, 2) => false,
            _ = eyes.changed() => true,
        };
        let shown = film.last.into_inner().unwrap().turn > 0;
        if !shown && !left {
            self.quick.store(false, Relaxed)
        }
        shown || left
    }
    /// One of those that take the pictures. Only the first goes on when nothing moves.
    async fn films(&self, film: &Film<'_>, nth: usize) {
        let Some(mut camera) = Camera::new(&self.adb, &self.id) else {
            return;
        };
        let mut still = film.still.subscribe();
        loop {
            if nth > 0 {
                if still.wait_for(|n| *n < 6).await.is_err() {
                    return;
                }
            } else {
                let n = *still.borrow_and_update();
                if n >= 6 {
                    let pause = Duration::from_millis(if n < 30 { 150 } else { 450 });
                    tokio::select! {
                        _ = tokio::time::sleep(pause) => {}
                        _ = film.stirred.notified() => { film.still.send_replace(0); }
                    }
                }
            }
            let turn = 1 + film.turn.fetch_add(1, Relaxed);
            let Some(raw) = camera.shoot().await else {
                return;
            };
            let Ok(p) = super::light(raw, self.dots).await else {
                return;
            };
            let now = p.print();
            let mut last = film.last.lock().unwrap();
            // one that was begun later has come first
            if turn < last.turn {
                continue;
            }
            last.turn = turn;
            if last.print == now {
                film.still.send_modify(|n| *n += 1);
                continue;
            }
            last.print = now;
            film.still.send_replace(0);
            film.face.show(p.kind, STANDARD.encode(&p.data), true)
        }
    }
    pub async fn nodes(&self) -> Result<Vec<Node>, String> {
        // some can not write to where it is read from, and need a file between
        let said = words(
            self.ask(&["exec-out", "uiautomator", "dump", "/dev/tty"])
                .await?,
        );
        let said = if said.contains("<hierarchy") {
            said
        } else {
            let at = "/data/local/tmp/argonaut.xml";
            let line = format!("uiautomator dump {at} >/dev/null && cat {at} && rm {at}");
            words(self.shell(&line).await?)
        };
        if !said.contains("<hierarchy") {
            return Err("the phone does not stand still long enough to be read".into());
        }
        Ok(nodes(&said, self.dots))
    }
    pub async fn front(&self) -> String {
        let said = self
            .shell(
                "dumpsys activity activities | grep -m1 -E 'topResumedActivity|mResumedActivity'",
            )
            .await;
        // `topResumedActivity=ActivityRecord{… u0 com.example.shop/.Main t12}`
        let said = words(said.unwrap_or_default());
        let app = said.split_whitespace().find(|w| w.contains('/'));
        app.and_then(|a| a.split('/').next())
            .unwrap_or_default()
            .into()
    }
    pub async fn tap(&self, at: At, hold: Duration) -> Result<(), String> {
        let (x, y) = (self.dot(at.x), self.dot(at.y));
        let line = match hold > Duration::from_millis(350) {
            true => format!(
                "input swipe {x} {y} {x} {y} {}",
                hold.as_millis().min(10_000)
            ),
            false => format!("input tap {x} {y}"),
        };
        self.shell(&line).await.map(drop)
    }
    pub async fn drag(&self, a: At, b: At, took: Duration, hold: Duration) -> Result<(), String> {
        let how = if hold.is_zero() {
            "swipe"
        } else {
            "draganddrop"
        };
        let ms = (took + hold).as_millis();
        let p = [a.x, a.y, b.x, b.y]
            .map(|n| self.dot(n).to_string())
            .join(" ");
        self.shell(&format!("input {how} {p} {ms}")).await.map(drop)
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        let name = match key.name.as_str() {
            "enter" => "ENTER".to_owned(),
            "escape" => "ESCAPE".into(),
            "tab" => "TAB".into(),
            "space" => "SPACE".into(),
            "backspace" => "DEL".into(),
            "delete" => "FORWARD_DEL".into(),
            "left" | "right" | "up" | "down" => format!("DPAD_{}", key.name.to_uppercase()),
            "home" => "MOVE_HOME".into(),
            "end" => "MOVE_END".into(),
            "pageup" => "PAGE_UP".into(),
            "pagedown" => "PAGE_DOWN".into(),
            n if n.len() == 1 && n.as_bytes()[0].is_ascii_alphanumeric() => n.to_uppercase(),
            n => return Err(format!("a phone has no key {n}")),
        };
        let mut held = vec![];
        for (is, n) in [
            (key.control || key.logo, "CTRL_LEFT"),
            (key.shift, "SHIFT_LEFT"),
            (key.alt, "ALT_LEFT"),
        ] {
            if is {
                held.push(format!("KEYCODE_{n}"))
            }
        }
        let line = match held.is_empty() {
            true => format!("input keyevent KEYCODE_{name}"),
            false => format!("input keycombination {} KEYCODE_{name}", held.join(" ")),
        };
        self.shell(&line).await.map(drop)
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        if !text.is_ascii() {
            return Err("Android takes only latin letters this way. Put the rest into the clipboard of the phone by hand, \
                or type it with its own keys".into());
        }
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.shell("input keyevent KEYCODE_ENTER").await?;
            }
            if !line.is_empty() {
                self.shell(&format!("input text {}", quoted(&line.replace(' ', "%s"))))
                    .await?;
            }
        }
        Ok(())
    }
    pub async fn clear(&self) -> Result<(), String> {
        self.shell("input keyevent KEYCODE_MOVE_END; input keycombination KEYCODE_CTRL_LEFT KEYCODE_A; input keyevent KEYCODE_DEL").await.map(drop)
    }
    pub async fn button(&self, name: &str) -> Result<(), String> {
        let name = match name {
            "home" => "HOME",
            "back" => "BACK",
            "apps" => "APP_SWITCH",
            "lock" => "POWER",
            "volume-up" => "VOLUME_UP",
            "volume-down" => "VOLUME_DOWN",
            "left" | "right" => {
                let said = words(self.shell("settings get system user_rotation").await?);
                let now = said.trim().parse::<i32>().unwrap_or(0);
                let to = (now + if name == "left" { 1 } else { 3 }) % 4;
                let line = format!(
                    "settings put system accelerometer_rotation 0; settings put system user_rotation {to}"
                );
                return self.shell(&line).await.map(drop);
            }
            _ => {
                return Err(format!(
                    "this phone has no button {name}. There are home, back, apps, lock, volume-up and volume-down"
                ));
            }
        };
        self.shell(&format!("input keyevent KEYCODE_{name}"))
            .await
            .map(drop)
    }
    pub async fn visit(&self, url: &str) -> Result<(), String> {
        let line = format!("am start -a android.intent.action.VIEW -d {}", quoted(url));
        self.started(&line).await
    }
    /// `am` says what is wrong, and ends well all the same.
    async fn started(&self, line: &str) -> Result<(), String> {
        let said = words(self.shell(&format!("{line} 2>&1")).await?);
        match said
            .lines()
            .find(|l| l.contains("Error") || l.contains("No activities"))
        {
            Some(e) => Err(e.trim().into()),
            None => Ok(()),
        }
    }
    pub async fn launch(&self, app: &str) -> Result<(), String> {
        let app = quoted(app);
        if app.contains('/') {
            return self.started(&format!("am start -n {app}")).await;
        }
        // `monkey`, which one reads of everywhere, fails on a phone that has no keys
        self.started(&format!(
            "a=$(cmd package resolve-activity --brief -a android.intent.action.MAIN \
             -c android.intent.category.LAUNCHER {app} | tail -n 1); \
             case \"$a\" in */*) am force-stop {app}; am start -W -n \"$a\";; \
             *) echo Error: {app} is no program that can be started;; esac"
        ))
        .await
    }
    pub async fn stop(&self, app: &str) -> Result<(), String> {
        self.shell(&format!("am force-stop {}", quoted(app)))
            .await
            .map(drop)
    }
    pub async fn install(&self, file: &Path) -> Result<String, String> {
        let was = self.apps().await.unwrap_or_default();
        let at = file.display().to_string();
        let args = ["-s", &self.id, "install", "-r", "-t", &at];
        let said = run(&self.adb, args, &[], Duration::from_secs(300)).await?;
        let new = self.apps().await.unwrap_or_default();
        let found = new.into_iter().find(|a| !was.contains(a)).map(|a| a.0);
        Ok(found.unwrap_or_else(|| words(said).trim().to_owned()))
    }
    pub async fn apps(&self) -> Result<Vec<(String, String)>, String> {
        let said = words(self.shell("pm list packages -3").await?);
        let names = said
            .lines()
            .filter_map(|l| l.trim().strip_prefix("package:"));
        let mut all: Vec<_> = names.map(|n| (n.to_owned(), n.to_owned())).collect();
        all.sort();
        Ok(all)
    }
    pub async fn dark(&self, on: bool) -> Result<(), String> {
        let to = if on { "yes" } else { "no" };
        self.shell(&format!("cmd uimode night {to}"))
            .await
            .map(drop)
    }
    pub async fn is_dark(&self) -> bool {
        let is = self.shell("cmd uimode night").await;
        words(is.unwrap_or_default()).trim().ends_with("yes")
    }
    pub async fn letters(&self, size: &str) -> Result<(), String> {
        let to = match size {
            "small" => "0.85",
            "normal" => "1.0",
            "large" => "1.3",
            "huge" => "2.0",
            _ => return Err("letters are small, normal, large or huge".into()),
        };
        self.scale(to).await
    }
    pub async fn scale(&self, to: &str) -> Result<(), String> {
        self.shell(&format!("settings put system font_scale {}", quoted(to)))
            .await
            .map(drop)
    }
    pub async fn scaled(&self) -> Option<String> {
        let is = words(self.shell("settings get system font_scale").await.ok()?);
        // one that was never changed has none
        let is = is.trim().parse::<f32>().unwrap_or(1.);
        Some(is.to_string())
    }
    pub async fn logs(&self, app: &str, _seconds: u64) -> Result<String, String> {
        let pid = words(
            self.shell(&format!("pidof {}", quoted(app)))
                .await
                .unwrap_or_default(),
        );
        let line = match pid.split_whitespace().next() {
            Some(p) => format!("logcat -d -t 150 --pid={p}"),
            // it has ended, so what is asked for is why
            None => "logcat -d -t 150 -b crash".into(),
        };
        self.shell(&line).await.map(words)
    }
    pub async fn alive(&self) -> bool {
        self.ask(&["get-state"]).await.is_ok()
    }
    pub async fn off(&self) {
        if self.started {
            self.ask(&["emu", "kill"]).await.ok();
        }
    }
}
const JPEG: &[u8] = &[0xff, 0xd8];
/// What those that take the pictures know of each other.
struct Film<'a> {
    face: &'a Face,
    stirred: &'a Notify,
    /// how many were begun
    turn: AtomicU64,
    last: Mutex<Last>,
    /// how many were the same as the one before
    still: watch::Sender<u32>,
}
#[derive(Default)]
struct Last {
    turn: u64,
    print: u64,
}
/// A shell on the phone that stays open and takes a picture for every line it reads: to begin a new one for each takes as
/// long as the picture.
struct Camera {
    _shell: Child,
    ask: ChildStdin,
    says: BufReader<ChildStdout>,
}
impl Camera {
    fn new(adb: &Path, id: &str) -> Option<Self> {
        let line = "while read x; do screencap -j 2>/dev/null | base64 -w0; echo; done";
        let mut shell = Command::new(adb)
            .args(["-s", id, "shell", "-T", line])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        Some(Self {
            ask: shell.stdin.take()?,
            says: BufReader::with_capacity(1 << 18, shell.stdout.take()?),
            _shell: shell,
        })
    }
    async fn shoot(&mut self) -> Option<Vec<u8>> {
        self.ask.write_all(b"\n").await.ok()?;
        let mut line = String::new();
        let read = self.says.read_line(&mut line);
        tokio::time::timeout(SOON, read).await.ok()?.ok()?;
        let raw = STANDARD.decode(line.trim()).ok()?;
        raw.starts_with(JPEG).then_some(raw)
    }
}
/// For the shell of the phone.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

fn nodes(xml: &str, dots: f64) -> Vec<Node> {
    let mut out = vec![];
    let mut deep = 0usize;
    let mut rest = &xml[xml.find("<hierarchy").unwrap_or(0)..];
    // how deep each open one stands, when it was told
    let mut open: Vec<bool> = vec![];
    while let Some(i) = rest.find('<') {
        rest = &rest[i..];
        // a `>` inside of a value is written in another way
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..=end];
        rest = &rest[end + 1..];
        if tag.starts_with("</node") {
            deep -= open.pop().unwrap_or(false) as usize;
            continue;
        }
        if !tag.starts_with("<node") {
            continue;
        }
        let n = node(tag, dots, deep);
        let told = n.is_some();
        out.extend(n);
        if !tag.ends_with("/>") {
            open.push(told);
            deep += told as usize
        }
    }
    rows(out)
}
/// What can be tapped has no words here, they stand in it. So it takes them over, and so does a switch those of its row.
fn rows(mut all: Vec<Node>) -> Vec<Node> {
    let mut gone = vec![false; all.len()];
    for i in 0..all.len() {
        if !all[i].name.is_empty() || !all[i].acts() || all[i].role == "textbox" {
            continue;
        }
        let deep = all[i].deep;
        let end = (i + 1..all.len())
            .find(|&k| all[k].deep <= deep)
            .unwrap_or(all.len());
        let mut words = vec![];
        let mut inner = usize::MAX;
        for k in i + 1..end {
            if all[k].deep <= inner {
                inner = usize::MAX
            }
            if inner != usize::MAX {
                continue;
            }
            if all[k].acts() {
                inner = all[k].deep;
                continue;
            }
            if !all[k].name.is_empty() && words.len() < 4 {
                words.push(all[k].name.clone());
                gone[k] = true
            }
        }
        for n in &mut all[i + 1..end] {
            if n.name.is_empty() && n.role == "switch" && !words.is_empty() {
                n.name = words[0].clone()
            }
        }
        gone[i] = words.is_empty() && all[i].id.is_empty() && all[i].states.is_empty();
        all[i].name = words.join(" · ")
    }
    let mut gone = gone.into_iter();
    all.retain(|_| !gone.next().unwrap_or_default());
    all
}
fn node(tag: &str, dots: f64, deep: usize) -> Option<Node> {
    let get = |k: &str| {
        let from = tag.find(&format!(" {k}=\""))? + k.len() + 3;
        let long = tag[from..].find('"')?;
        Some(plain(&tag[from..from + long]))
    };
    let is = |k: &str| get(k).is_some_and(|v| v == "true");
    let class = get("class").unwrap_or_default();
    let class = class.rsplit('.').next().unwrap_or_default();
    let (text, said) = (
        get("text").unwrap_or_default(),
        get("content-desc").unwrap_or_default(),
    );
    let role = match class {
        "EditText" | "AutoCompleteTextView" => "textbox",
        "Button" | "ImageButton" | "MaterialButton" | "FloatingActionButton" => "button",
        "Switch" | "SwitchCompat" | "ToggleButton" | "MaterialSwitch" => "switch",
        "CheckBox" => "checkbox",
        "RadioButton" => "radio",
        "SeekBar" | "Slider" => "slider",
        _ if is("clickable") => "clickable",
        "ImageView" | "Image" => "image",
        _ => "text",
    };
    let id = get("resource-id").unwrap_or_default();
    let id = id.rsplit('/').next().unwrap_or_default().to_owned();
    if text.is_empty() && said.is_empty() && matches!(role, "text" | "image") {
        return None;
    }
    let mut states = vec![];
    for (k, word) in [("selected", "selected"), ("focused", "focused")] {
        if is(k) {
            states.push(word)
        }
    }
    if is("checkable") {
        states.push(if is("checked") { "on" } else { "off" })
    }
    if !is("enabled") {
        states.push("disabled")
    }
    // `[0,210][1080,2274]`
    let b = get("bounds")?;
    let mut n = b
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|n| !n.is_empty())
        .map(|n| n.parse::<f64>().unwrap_or(0.) / dots);
    let (x, y, right, low) = (n.next()?, n.next()?, n.next()?, n.next()?);
    let (name, value) = match said.is_empty() {
        true => (text, String::new()),
        false => (said, text),
    };
    Some(Node {
        role: role.into(),
        name,
        value,
        id,
        area: Area {
            x,
            y,
            w: right - x,
            h: low - y,
        },
        states,
        deep,
    })
}
fn plain(text: &str) -> String {
    if !text.contains('&') {
        return text.into();
    }
    let mut out = text.replace("&quot;", "\"").replace("&apos;", "'");
    out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#10;", " ");
    out.replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;
    const XML: &str = r#"UI hierchary dumped to: /dev/tty
<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focused="false" selected="false" bounds="[0,0][1080,2400]"><node index="0" text="Basket &amp; &quot;more&quot;" resource-id="com.example:id/title" class="android.widget.TextView" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focused="false" selected="false" bounds="[42,105][540,210]" /><node index="1" text="" resource-id="com.example:id/row" class="android.widget.LinearLayout" content-desc="Order" checkable="false" checked="false" clickable="true" enabled="true" focused="false" selected="false" bounds="[0,210][1080,420]"><node index="0" text="As a gift" resource-id="com.example:id/gift" class="android.widget.Switch" content-desc="" checkable="true" checked="true" clickable="true" enabled="false" focused="false" selected="false" bounds="[800,210][1080,420]" /></node></node></hierarchy>"#;
    #[test]
    fn a_screen_of_android() {
        let all = nodes(XML, 2.625);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].name, "Basket & \"more\"");
        assert_eq!((all[0].area.x, all[0].area.y), (16., 40.));
        assert_eq!(
            (all[1].role.as_str(), all[1].name.as_str()),
            ("clickable", "Order")
        );
        assert_eq!(
            (all[2].deep, all[2].states.as_slice()),
            (1, &["on", "disabled"][..])
        );
    }
    #[test]
    fn a_row_takes_its_words() {
        let n = |role: &str, name: &str, deep| Node {
            role: role.into(),
            name: name.into(),
            deep,
            ..Default::default()
        };
        let all = rows(vec![
            n("clickable", "", 0),
            n("text", "Wi-Fi", 1),
            n("text", "Off", 1),
            Node {
                states: vec!["off"],
                ..n("switch", "", 1)
            },
            n("clickable", "", 0),
            n("button", "Pay", 1),
            n("text", "All", 2),
            n("textbox", "", 0),
        ]);
        let told: Vec<_> = all
            .iter()
            .map(|n| (n.role.as_str(), n.name.as_str()))
            .collect();
        assert_eq!(
            told,
            [
                ("clickable", "Wi-Fi · Off"),
                ("switch", "Wi-Fi"),
                ("button", "Pay"),
                ("text", "All"),
                ("textbox", "")
            ]
        );
    }
    #[test]
    fn only_phones_that_answer() {
        let said = "List of devices attached\nemulator-5554          device product:sdk model:Pixel_9 device:emu\nABC123 unauthorized usb:1-1\n\n";
        assert_eq!(
            ready(said),
            [("emulator-5554".to_owned(), "Pixel_9".to_owned())]
        );
        assert_eq!(quoted("it's"), r"'it'\''s'");
    }
}
