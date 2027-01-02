//! The simulator of Xcode. `simctl` starts it and puts programs on it, and AXe (GPL-3.0, a program of its own that is
//! loaded only when someone wants it) sees what is on the screen and touches it.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::Value as V;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
};

use super::{Device, Kind, Node, SOON, Tools, run, tempdir, words};
use crate::{Area, At, face::Face, keys::Key, picture::Picture};

/// What is loaded when someone wants it: its address, how large it is, and its sha256.
pub const AXE: (&str, u64, &str) = (
    "https://github.com/cameroncooke/AXe/releases/download/v2.4.1/AXe-macOS-v2.4.1-universal.tar.gz",
    36_171_336,
    "8863d3a5dea5d03347dcea593591556b71dec601b307135e659ac1848eb951bb",
);
const MISSING: &str = "AXe is not here, and without it a simulator can be seen but not touched. It can be loaded in \
    the settings under Screens";

pub(super) struct Apple {
    id: String,
    xcrun: PathBuf,
    axe: Option<PathBuf>,
    /// dots for one point
    dots: f64,
    size: Mutex<(f64, f64)>,
    /// it was off, so it goes off again when nobody needs it
    started: bool,
    /// one finger at a time
    turn: tokio::sync::Mutex<()>,
}

pub(super) async fn list(t: &Tools) -> Vec<Device> {
    let Some(x) = &t.xcrun else { return vec![] };
    let args = ["simctl", "list", "devices", "available", "--json"];
    let said = run(x, args, &[], SOON).await.unwrap_or_default();
    let v: V = serde_json::from_slice(&said).unwrap_or_default();
    let mut out = vec![];
    for (runtime, all) in v["devices"].as_object().into_iter().flatten() {
        // com.apple.CoreSimulator.SimRuntime.iOS-27-2
        let os = runtime.rsplit('.').next().unwrap_or_default();
        let (os, version) = os.split_once('-').unwrap_or((os, ""));
        for d in all.as_array().into_iter().flatten() {
            let kind = d["deviceTypeIdentifier"].as_str().unwrap_or_default();
            out.push(Device {
                kind: Kind::Xcode,
                id: d["udid"].as_str().unwrap_or_default().into(),
                name: d["name"].as_str().unwrap_or_default().into(),
                os: format!("{os} {}", version.replace('-', ".")),
                on: d["state"] == "Booted",
                real: false,
                shape: match () {
                    _ if kind.contains("iPad") => "tablet",
                    _ if kind.contains("Watch") => "watch",
                    _ if kind.contains("TV") => "tv",
                    _ => "phone",
                },
            })
        }
    }
    // the newest system first
    out.sort_by(|a, b| b.os.cmp(&a.os));
    out
}

impl Apple {
    pub async fn open(d: &Device, t: &Tools) -> Result<Self, String> {
        let xcrun = t.xcrun.clone().ok_or("Xcode is not here")?;
        if !d.on {
            let args = ["simctl", "bootstatus", &d.id, "-b"];
            run(&xcrun, args, &[], Duration::from_secs(240)).await?;
        }
        let mut me = Self {
            id: d.id.clone(),
            xcrun,
            axe: t.axe.clone(),
            dots: 3.,
            size: Mutex::new((390., 844.)),
            started: !d.on,
            turn: Default::default(),
        };
        // the tree says how large the screen is in points, and the picture how many dots it has
        let shot = me.raw().await?;
        let image = Picture::read(&shot)?;
        let (w, h) = (image.width() as f64, image.height() as f64);
        let tree = me.tree().await.ok();
        let wide = tree.as_ref().and_then(|t| t[0]["frame"]["width"].as_f64());
        me.dots = match wide.filter(|w| *w > 0.) {
            Some(points) => (w.min(h) / points.min(h)).round().max(1.),
            None if d.shape == "phone" => 3.,
            None => 2.,
        };
        *me.size.lock().unwrap() = (w / me.dots, h / me.dots);
        Ok(me)
    }
    fn axe(&self) -> Result<&PathBuf, String> {
        self.axe.as_ref().ok_or_else(|| MISSING.to_owned())
    }
    async fn hand(&self, args: &[String]) -> Result<Vec<u8>, String> {
        let id = ["--udid".to_owned(), self.id.clone()];
        run(self.axe()?, args.iter().chain(&id), &[], SOON).await
    }
    /// AXe does one thing at a time to a phone and refuses the next: a person scrolls while the agent taps, or another chat
    /// has the same phone. So each waits for its turn.
    async fn touch(&self, args: &[String], typed: &str) -> Result<(), String> {
        let id = ["--udid".to_owned(), self.id.clone()];
        let args: Vec<&str> = args.iter().chain(&id).map(String::as_str).collect();
        let _turn = self.turn.lock().await;
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            match feed(self.axe()?, &args, typed).await {
                Err(e) if e.contains("Another AXe command") && Instant::now() < end => {
                    tokio::time::sleep(Duration::from_millis(60)).await
                }
                done => return done,
            }
        }
    }
    async fn simctl(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        let first = ["simctl", args[0], &self.id];
        run(&self.xcrun, first.iter().chain(&args[1..]), &[], SOON * 3).await
    }
    async fn tree(&self) -> Result<V, String> {
        let said = self.hand(&["describe-ui".to_owned()]).await?;
        serde_json::from_slice(&said).map_err(|_| "AXe has told no tree".into())
    }
    async fn raw(&self) -> Result<Vec<u8>, String> {
        let dir = tempdir()?;
        let file = dir.0.join("screen.png");
        let at = file.display().to_string();
        match &self.axe {
            Some(_) => {
                self.hand(&["screenshot".into(), "--output".into(), at])
                    .await?;
            }
            None => {
                self.simctl(&["io", "screenshot", "--type=png", &at])
                    .await?;
            }
        }
        tokio::fs::read(&file).await.map_err(|e| e.to_string())
    }
    pub async fn see(&self) -> Result<Picture, String> {
        let p = super::light(self.raw().await?, self.dots).await?;
        *self.size.lock().unwrap() = (p.w, p.h);
        Ok(p)
    }
    /// Its pictures come by themselves, until nobody looks. False: they do not.
    pub async fn stream(&self, face: &Face, eyes: &mut tokio::sync::watch::Receiver<bool>) -> bool {
        let Some(axe) = &self.axe else { return false };
        let scale = format!("{:.3}", (2. / self.dots).min(1.));
        let started = Command::new(axe)
            .args(["stream-video", "--format", "mjpeg", "--fps", "30"])
            .args(["--quality", "75", "--scale", &scale, "--udid", &self.id])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let Ok(mut child) = started else { return false };
        let mut from = BufReader::with_capacity(1 << 18, child.stdout.take().expect("a pipe"));
        let mut seen = 0;
        loop {
            let next = tokio::select! {
                f = frame(&mut from) => f,
                _ = eyes.changed() => break,
            };
            match next {
                Some(f) => {
                    seen += 1;
                    face.show("image/jpeg", STANDARD.encode(&f), true)
                }
                None => break,
            }
        }
        child.start_kill().ok();
        seen > 0
    }
    pub async fn nodes(&self) -> Result<Vec<Node>, String> {
        let tree = self.tree().await?;
        let mut out = vec![];
        for n in tree.as_array().into_iter().flatten() {
            walk(n, 0, &mut out)
        }
        Ok(out)
    }
    pub async fn front(&self) -> String {
        String::new()
    }
    pub async fn tap(&self, at: At, hold: Duration) -> Result<(), String> {
        let mut args = vec!["tap".into(), format!("-x={}", at.x), format!("-y={}", at.y)];
        if hold > Duration::from_millis(350) {
            args.extend([
                "--hold".into(),
                format!("{:.2}", hold.as_secs_f64().min(10.)),
            ])
        }
        self.touch(&args, "").await
    }
    pub async fn drag(&self, a: At, b: At, took: Duration, _hold: Duration) -> Result<(), String> {
        let mut args = vec!["swipe".to_owned()];
        for (k, v) in [
            ("--start-x", a.x),
            ("--start-y", a.y),
            ("--end-x", b.x),
            ("--end-y", b.y),
            ("--duration", took.as_secs_f64().max(0.1)),
        ] {
            args.push(format!("{k}={v:.2}"))
        }
        self.touch(&args, "").await
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        let code = key
            .usb()
            .ok_or_else(|| format!("a phone has no key {}", key.name))?;
        let mut held = vec![];
        for (is, code) in [
            (key.control, 224),
            (key.shift, 225),
            (key.alt, 226),
            (key.logo, 227),
        ] {
            if is {
                held.push(code.to_string())
            }
        }
        let args = match held.is_empty() {
            true => vec!["key".to_owned(), code.to_string()],
            false => vec![
                "key-combo".into(),
                "--modifiers".into(),
                held.join(","),
                "--key".into(),
                code.to_string(),
            ],
        };
        self.touch(&args, "").await
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        let typed = text.bytes().all(|b| (32..127).contains(&b) || b == b'\n');
        if typed && text.len() < 200 {
            return self.touch(&["type".into(), "--stdin".into()], text).await;
        }
        // letters that the keys of its board do not have
        feed(&self.xcrun, &["simctl", "pbcopy", &self.id], text).await?;
        self.key(&Key {
            name: "v".into(),
            logo: true,
            ..Default::default()
        })
        .await
    }
    pub async fn clear(&self) -> Result<(), String> {
        self.key(&Key {
            name: "a".into(),
            logo: true,
            ..Default::default()
        })
        .await?;
        self.key(&Key {
            name: "backspace".into(),
            ..Default::default()
        })
        .await
    }
    pub async fn button(&self, name: &str) -> Result<(), String> {
        let name = match name {
            "home" => "home",
            "lock" => "lock",
            "siri" => "siri",
            "left" | "right" => {
                return self.touch(&["rotate".into(), name.into()], "").await;
            }
            _ => {
                return Err(format!(
                    "this phone has no button {name}. There are home, lock and siri"
                ));
            }
        };
        self.touch(&["button".into(), name.into()], "").await
    }
    pub async fn visit(&self, url: &str) -> Result<(), String> {
        self.simctl(&["openurl", url]).await.map(drop)
    }
    pub async fn launch(&self, app: &str) -> Result<(), String> {
        let args = ["launch", "--terminate-running-process", &self.id, app];
        let args = ["simctl"].iter().chain(&args);
        run(&self.xcrun, args, &[], SOON * 3).await.map(drop)
    }
    pub async fn stop(&self, app: &str) -> Result<(), String> {
        self.simctl(&["terminate", app]).await.map(drop)
    }
    pub async fn install(&self, file: &Path) -> Result<String, String> {
        self.simctl(&["install", &file.display().to_string()])
            .await?;
        let plist = file.join("Info.plist");
        let args = ["plutil", "-extract", "CFBundleIdentifier", "raw", "-o", "-"];
        let at = plist.as_os_str();
        let args = args.iter().map(std::ffi::OsStr::new).chain([at]);
        let id = run(&self.xcrun, args, &[], SOON).await;
        Ok(words(id.unwrap_or_default()).trim().into())
    }
    pub async fn apps(&self) -> Result<Vec<(String, String)>, String> {
        // it is told in the old form of a property list, and plutil knows both
        let said = self.simctl(&["listapps"]).await?;
        let dir = tempdir()?;
        let file = dir.0.join("apps.plist");
        tokio::fs::write(&file, said)
            .await
            .map_err(|e| e.to_string())?;
        let at = file.display().to_string();
        let args = ["plutil", "-convert", "json", "-o", "-", &at];
        let v: V = serde_json::from_slice(&run(&self.xcrun, args, &[], SOON).await?)
            .map_err(|e| e.to_string())?;
        Ok(user_apps(&v))
    }
    pub async fn dark(&self, on: bool) -> Result<(), String> {
        let to = if on { "dark" } else { "light" };
        self.simctl(&["ui", "appearance", to]).await.map(drop)
    }
    pub async fn is_dark(&self) -> bool {
        let is = self.simctl(&["ui", "appearance"]).await;
        words(is.unwrap_or_default()).trim() == "dark"
    }
    pub async fn letters(&self, size: &str) -> Result<(), String> {
        self.scale(letters(size)?).await
    }
    /// The same in the words of the phone, and what it is now.
    pub async fn scale(&self, to: &str) -> Result<(), String> {
        self.simctl(&["ui", "content_size", to]).await.map(drop)
    }
    pub async fn scaled(&self) -> Option<String> {
        let is = words(self.simctl(&["ui", "content_size"]).await.ok()?);
        Some(is.trim().to_owned()).filter(|t| !t.is_empty())
    }
    pub async fn logs(&self, app: &str, seconds: u64) -> Result<String, String> {
        let app = app
            .rsplit('.')
            .next()
            .unwrap_or(app)
            .replace(['"', '\\'], "");
        let only = format!("process CONTAINS[c] \"{app}\" OR subsystem CONTAINS[c] \"{app}\"");
        let last = format!("{}s", seconds.clamp(1, 3600));
        let args = [
            "spawn",
            "log",
            "show",
            "--style",
            "compact",
            "--last",
            &last,
            "--predicate",
            &only,
        ];
        self.simctl(&args).await.map(words)
    }
    pub async fn alive(&self) -> bool {
        self.simctl(&["getenv", "HOME"]).await.is_ok()
    }
    pub async fn off(&self) {
        if self.started {
            self.simctl(&["shutdown"]).await.ok();
        }
    }
}
/// The names of the sizes that Apple has, for ours.
pub(super) fn letters(size: &str) -> Result<&'static str, String> {
    Ok(match size {
        "small" => "extra-small",
        "normal" => "large",
        "large" => "extra-extra-extra-large",
        "huge" => "accessibility-extra-large",
        _ => return Err("letters are small, normal, large or huge".into()),
    })
}
/// The programs that are not of the system.
pub(super) fn user_apps(v: &V) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = v
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, a)| a["ApplicationType"] == "User")
        .map(|(id, a)| {
            let name = a["CFBundleDisplayName"]
                .as_str()
                .or(a["CFBundleName"].as_str());
            (id.clone(), name.unwrap_or(id).to_owned())
        })
        .collect();
    out.sort();
    out
}
/// One picture of `--mjpegstream\r\nContent-Length: N\r\n\r\n…`.
async fn frame(from: &mut (impl AsyncBufReadExt + Unpin)) -> Option<Vec<u8>> {
    let mut long = None;
    loop {
        let mut line = vec![];
        if from.read_until(b'\n', &mut line).await.ok()? == 0 || line.len() > 4096 {
            return None;
        }
        let line = String::from_utf8_lossy(&line);
        let line = line.trim();
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            long = v.trim().parse::<usize>().ok()
        }
        if line.is_empty()
            && let Some(n) = long
        {
            let mut out = vec![0; (n <= 64 << 20).then_some(n)?];
            from.read_exact(&mut out).await.ok()?;
            return Some(out);
        }
    }
}
fn walk(n: &V, deep: usize, out: &mut Vec<Node>) {
    let text = |k: &str| n[k].as_str().unwrap_or_default().trim().to_owned();
    let f = |k: &str| n["frame"][k].as_f64().unwrap_or(0.);
    let kind = text("type");
    let role = match kind.as_str() {
        "StaticText" | "Text" => "text",
        "TextField" | "TextArea" | "SecureTextField" | "SearchField" | "ComboBox" => "textbox",
        "Button" | "PopUpButton" | "MenuButton" => "button",
        "CheckBox" | "Switch" | "Toggle" => "switch",
        "RadioButton" | "Tab" => "tab",
        "Slider" => "slider",
        "Link" => "link",
        "Heading" => "heading",
        "Cell" | "Row" => "cell",
        "Image" => "image",
        "Icon" => "icon",
        "Key" => "key",
        "Stepper" | "Incrementor" => "stepper",
        "MenuItem" => "menuitem",
        "TabGroup" => "tabs",
        "Alert" | "Sheet" => "dialog",
        "Application" | "Group" | "Window" | "ScrollArea" | "GenericElement" | "Other" | "" => "",
        other => other,
    };
    let mut states = vec![];
    if n["enabled"] == false {
        states.push("disabled")
    }
    for t in n["traits"].as_array().into_iter().flatten() {
        match t.as_str().unwrap_or_default().to_lowercase().as_str() {
            "selected" => states.push("selected"),
            "notenabled" if !states.contains(&"disabled") => states.push("disabled"),
            _ => {}
        }
    }
    let (name, mut value, id) = (text("AXLabel"), text("AXValue"), text("AXUniqueId"));
    if role == "switch" {
        match value.as_str() {
            "1" => (states.push("on"), value.clear()).0,
            "0" => (states.push("off"), value.clear()).0,
            _ => {}
        }
    }
    let app = kind == "Application";
    let told = !app
        && (!role.is_empty() && !(name.is_empty() && value.is_empty() && id.is_empty())
            || !name.is_empty());
    if told {
        out.push(Node {
            role: if role.is_empty() {
                "text".into()
            } else {
                role.to_lowercase()
            },
            name,
            value,
            id,
            area: Area {
                x: f("x"),
                y: f("y"),
                w: f("width"),
                h: f("height"),
            },
            states,
            deep,
        })
    }
    let deep = deep + told as usize;
    for c in n["children"].as_array().into_iter().flatten() {
        walk(c, deep, out)
    }
}
/// Gives a program its words the way a pipe does.
pub(super) async fn feed(program: &Path, args: &[&str], text: &str) -> Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut to = child.stdin.take().expect("a pipe");
    to.write_all(text.as_bytes()).await.ok();
    drop(to);
    let out = tokio::time::timeout(SOON, child.wait_with_output()).await;
    let out = out
        .map_err(|_| "it does not answer")?
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    Err(words(out.stderr).trim().to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn pictures_out_of_a_stream() {
        let all = b"HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=mjpegstream\r\n\r\n--mjpegstream\r\nContent-Type: image/jpeg\r\nContent-Length: 3\r\n\r\nabc\r\n--mjpegstream\r\nContent-Type: image/jpeg\r\nContent-Length: 2\r\n\r\nde\r\n";
        let mut from = BufReader::new(&all[..]);
        assert_eq!(frame(&mut from).await.unwrap(), b"abc");
        assert_eq!(frame(&mut from).await.unwrap(), b"de");
        assert!(frame(&mut from).await.is_none());
    }
    #[test]
    fn a_tree_of_axe() {
        let tree = serde_json::json!({"type":"Application","AXLabel":"Shop","frame":{"x":0,"y":0,"width":390,"height":844},"children":[
            {"type":"Group","children":[
                {"type":"Heading","AXLabel":"Basket","frame":{"x":16,"y":60,"width":200,"height":40},"enabled":true},
                {"type":"CheckBox","AXLabel":"As a gift","AXValue":"1","AXUniqueId":"gift","frame":{"x":16,"y":120,"width":358,"height":44},"enabled":true},
                {"type":"Button","AXLabel":"Pay","AXUniqueId":"pay","frame":{"x":16,"y":700,"width":358,"height":50},"enabled":false}]}]});
        let mut out = vec![];
        walk(&tree, 0, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(
            (out[1].role.as_str(), out[1].states.as_slice()),
            ("switch", &["on"][..])
        );
        assert_eq!(
            (out[2].id.as_str(), out[2].states.as_slice()),
            ("pay", &["disabled"][..])
        );
        assert_eq!(out[2].area.middle(), At { x: 195., y: 725. });
    }
    #[test]
    fn only_programs_that_were_put_there() {
        let v = serde_json::json!({"com.apple.news":{"ApplicationType":"System","CFBundleName":"News"},"com.example.shop":{"ApplicationType":"User","CFBundleDisplayName":"Shop"}});
        assert_eq!(
            user_apps(&v),
            [("com.example.shop".to_owned(), "Shop".to_owned())]
        );
    }
}
