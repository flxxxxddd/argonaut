//! x86sim (GPL-3.0), which runs the simulator of Apple on Linux. It is a program of its own, and nothing of it is here.
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde_json::Value as V;

use super::{
    Device, Kind, Node, SOON, Tools,
    apple::{letters, user_apps},
    run, tempdir, words,
};
use crate::{Area, At, keys::Key, picture::Picture};

pub(super) struct X86 {
    program: PathBuf,
    root: Option<PathBuf>,
    name: String,
    dots: f64,
    front: Mutex<String>,
    started: bool,
}
async fn ask(t: &Tools, args: &[&str], most: Duration) -> Result<Vec<u8>, String> {
    let program = t.x86sim.as_ref().ok_or("x86sim is not here")?;
    let root = t.x86root.as_ref().map(|r| ("X86SIM_ROOT", r.as_os_str()));
    run(program, args, root.as_slice(), most).await
}
pub(super) async fn list(t: &Tools) -> Vec<Device> {
    if t.x86sim.is_none() {
        return vec![];
    }
    let said = ask(t, &["device", "list", "--json"], SOON).await;
    let v: V = serde_json::from_slice(&said.unwrap_or_default()).unwrap_or_default();
    phones(&v)
}
fn phones(v: &V) -> Vec<Device> {
    let text = |d: &V, k: &str| d[k].as_str().unwrap_or_default().to_owned();
    let all = v["phones"].as_array();
    all.into_iter()
        .flatten()
        .filter(|d| d["installed"] != false)
        .map(|d| {
            let (model, os) = (text(d, "model"), text(d, "os"));
            let own = text(d, "name");
            Device {
                kind: Kind::X86sim,
                // the name is what it is asked for with
                name: match own.eq_ignore_ascii_case(&model) || model.is_empty() {
                    true => own.clone(),
                    false => format!("{own} · {model}"),
                },
                id: own,
                on: d["state"].as_str().is_some_and(|s| s != "off"),
                real: false,
                shape: match () {
                    _ if model.contains("iPad") => "tablet",
                    _ if model.contains("Watch") => "watch",
                    _ if model.contains("TV") => "tv",
                    _ => "phone",
                },
                os,
            }
        })
        .collect()
}

impl X86 {
    pub async fn open(d: &Device, t: &Tools) -> Result<Self, String> {
        if !d.on {
            ask(t, &["start", &d.id, "--wait", "60"], SOON * 4).await?;
            ask(t, &["--phone", &d.id, "wait", "home", "200"], SOON * 11).await?;
        }
        let mut me = Self {
            program: t.x86sim.clone().ok_or("x86sim is not here")?,
            root: t.x86root.clone(),
            name: d.id.clone(),
            dots: 3.,
            front: Default::default(),
            started: !d.on,
        };
        let (tree, shot) = (me.tree().await?, me.raw("1").await?);
        let wide = tree["screen"][0].as_f64().filter(|w| *w > 0.);
        let image = Picture::read(&shot)?;
        if let Some(w) = wide {
            me.dots = (image.width() as f64 / w).round().max(1.)
        }
        Ok(me)
    }
    async fn ask<S: AsRef<OsStr>>(&self, args: &[S], most: Duration) -> Result<Vec<u8>, String> {
        let root = self.root.as_ref().map(|r| ("X86SIM_ROOT", r.as_os_str()));
        let first = [OsStr::new("--phone"), OsStr::new(&self.name)];
        let args = first.into_iter().chain(args.iter().map(|a| a.as_ref()));
        run(&self.program, args, root.as_slice(), most).await
    }
    async fn tree(&self) -> Result<V, String> {
        let said = self.ask(&["snapshot", "--compact"], SOON).await?;
        serde_json::from_slice(&said).map_err(|_| "x86sim has told no screen".into())
    }
    /// `less` is how many times smaller.
    async fn raw(&self, less: &str) -> Result<Vec<u8>, String> {
        let dir = tempdir()?;
        let file = dir.0.join("screen.png");
        let at = file.display().to_string();
        self.ask(&["screenshot", &at, "--scale", less], SOON)
            .await?;
        tokio::fs::read(&file).await.map_err(|e| e.to_string())
    }
    pub async fn see(&self) -> Result<Picture, String> {
        // two dots for a point are enough for any window, and come twice as fast
        let less = if self.dots >= 2. { "2" } else { "1" };
        let dots = if self.dots >= 2. {
            self.dots / 2.
        } else {
            self.dots
        };
        super::light(self.raw(less).await?, dots).await
    }
    pub async fn nodes(&self) -> Result<Vec<Node>, String> {
        // it is asked again for as long as something is on its way from one place to another
        let mut v = self.tree().await?;
        let end = Instant::now() + Duration::from_secs(2);
        while v["animating"] == true && Instant::now() < end {
            tokio::time::sleep(Duration::from_millis(120)).await;
            v = self.tree().await?
        }
        *self.front.lock().unwrap() = v["app"].as_str().unwrap_or_default().into();
        Ok(nodes(&v))
    }
    pub async fn front(&self) -> String {
        self.front.lock().unwrap().clone()
    }
    pub async fn tap(&self, at: At, hold: Duration) -> Result<(), String> {
        let at = place(at);
        let long = hold > Duration::from_millis(350);
        let ms = hold.as_millis().min(10_000).to_string();
        let args = match long {
            true => vec!["long-press", &at, "--ms", &ms, "--after", "none"],
            false => vec!["tap", &at, "--after", "none"],
        };
        self.ask(&args, SOON).await.map(drop)
    }
    pub async fn drag(&self, a: At, b: At, took: Duration, hold: Duration) -> Result<(), String> {
        let (from, to) = (place(a), place(b));
        let (hold, ms) = (hold.as_millis().to_string(), took.as_millis().to_string());
        let args = [
            "drag", &from, &to, "--hold", &hold, "--ms", &ms, "--after", "none",
        ];
        self.ask(&args, SOON).await.map(drop)
    }
    pub async fn key(&self, key: &Key) -> Result<(), String> {
        let mut name = match key.name.as_str() {
            "enter" => "return".to_owned(),
            "backspace" => "delete".into(),
            "delete" => "forward_delete".into(),
            n => n.into(),
        };
        for (is, held) in [
            (key.logo, "cmd"),
            (key.shift, "shift"),
            (key.alt, "alt"),
            (key.control, "ctrl"),
        ] {
            if is {
                name = format!("{held}+{name}")
            }
        }
        self.ask(&["key", &name, "--after", "none"], SOON)
            .await
            .map(drop)
    }
    pub async fn text(&self, text: &str) -> Result<(), String> {
        self.ask(&["type", "--after", "none", "--", text], SOON)
            .await
            .map(drop)
    }
    pub async fn clear(&self) -> Result<(), String> {
        for (name, logo) in [("a", true), ("backspace", false)] {
            let k = Key {
                name: name.into(),
                logo,
                ..Default::default()
            };
            self.key(&k).await?
        }
        Ok(())
    }
    pub async fn button(&self, name: &str) -> Result<(), String> {
        let args = match name {
            "home" | "lock" | "siri" | "action" => ["button", name],
            "volume-up" => ["button", "volup"],
            "volume-down" => ["button", "voldown"],
            "left" | "right" => ["rotate", name],
            _ => {
                return Err(format!(
                    "this phone has no button {name}. There are home, lock, siri, action, volume-up and volume-down"
                ));
            }
        };
        self.ask(&args, SOON).await.map(drop)
    }
    pub async fn visit(&self, url: &str) -> Result<(), String> {
        self.ask(&["openurl", url], SOON).await.map(drop)
    }
    pub async fn launch(&self, app: &str) -> Result<(), String> {
        let args = ["launch", "--terminate-running-process", app];
        self.ask(&args, SOON * 3).await?;
        // it has begun, and is not in front yet
        let end = Instant::now() + SOON;
        while Instant::now() < end && self.tree().await?["app"] != app {
            tokio::time::sleep(Duration::from_millis(120)).await
        }
        Ok(())
    }
    pub async fn stop(&self, app: &str) -> Result<(), String> {
        self.ask(&["terminate", app], SOON).await.map(drop)
    }
    pub async fn install(&self, file: &Path) -> Result<String, String> {
        let was = self.apps().await.unwrap_or_default();
        let args = [OsStr::new("install"), file.as_os_str()];
        let said = words(self.ask(&args, Duration::from_secs(300)).await?);
        let new = self.apps().await.unwrap_or_default();
        let found = new.into_iter().find(|a| !was.contains(a)).map(|a| a.0);
        // one that was there already is told in its words
        Ok(found.unwrap_or_else(|| said.trim().to_owned()))
    }
    pub async fn apps(&self) -> Result<Vec<(String, String)>, String> {
        let said = self.ask(&["listapps", "--json"], SOON).await?;
        let v: V = serde_json::from_slice(&said).map_err(|e| e.to_string())?;
        Ok(user_apps(&v["apps"]))
    }
    pub async fn dark(&self, on: bool) -> Result<(), String> {
        let to = if on { "dark" } else { "light" };
        self.ask(&["ui", "appearance", to], SOON).await.map(drop)
    }
    pub async fn is_dark(&self) -> bool {
        let is = self.ask(&["ui", "appearance"], SOON).await;
        words(is.unwrap_or_default()).trim() == "dark"
    }
    pub async fn letters(&self, size: &str) -> Result<(), String> {
        self.scale(letters(size)?).await
    }
    pub async fn scale(&self, to: &str) -> Result<(), String> {
        self.ask(&["ui", "content_size", to], SOON).await.map(drop)
    }
    pub async fn scaled(&self) -> Option<String> {
        let is = words(self.ask(&["ui", "content_size"], SOON).await.ok()?);
        Some(is.trim().to_owned()).filter(|t| !t.is_empty())
    }
    pub async fn logs(&self, app: &str, _seconds: u64) -> Result<String, String> {
        let args = ["logs", app, "--lines", "120", "--translator", "0"];
        self.ask(&args, SOON * 2).await.map(words)
    }
    pub async fn alive(&self) -> bool {
        self.ask(&["orientation"], SOON).await.is_ok()
    }
    pub async fn off(&self) {
        if self.started {
            let root = self.root.as_ref().map(|r| ("X86SIM_ROOT", r.as_os_str()));
            run(&self.program, ["stop", &self.name], root.as_slice(), SOON)
                .await
                .ok();
        }
    }
}
fn place(at: At) -> String {
    format!("{},{}", at.x.round(), at.y.round())
}
fn nodes(v: &V) -> Vec<Node> {
    let mut out = vec![];
    for e in v["elements"].as_array().into_iter().flatten() {
        // the clock and the battery say nothing of the program
        if e["layer"] == "status" || v["layer"] == "status" && e["layer"].is_null() {
            continue;
        }
        let text = |k: &str| e[k].as_str().unwrap_or_default().to_owned();
        let f = |i: usize| e["frame"][i].as_f64().unwrap_or(0.);
        let role = match text("role").as_str() {
            "field" | "textfield" | "text field" | "textview" | "search" | "searchfield" => {
                "textbox".to_owned()
            }
            "element" => "text".into(),
            "adjustable" => "slider".into(),
            r => r.into(),
        };
        let mut value = text("value");
        let mut states = vec![];
        if e["enabled"] == false || e["disabled"] == true {
            states.push("disabled")
        }
        for (k, word) in [
            ("selected", "selected"),
            ("focused", "focused"),
            ("covered", "covered"),
        ] {
            if e[k] == true {
                states.push(word)
            }
        }
        if role == "switch" && matches!(value.as_str(), "1" | "0" | "on" | "off") {
            states.push(if matches!(value.as_str(), "1" | "on") {
                "on"
            } else {
                "off"
            });
            value.clear()
        }
        out.push(Node {
            role,
            name: text("label"),
            value,
            id: text("id"),
            area: Area {
                x: f(0),
                y: f(1),
                w: f(2),
                h: f(3),
            },
            states,
            deep: 0,
        })
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_x86sim_tells() {
        let v = serde_json::json!({"app":"com.example.shop","compact":true,"elements":[
            {"app":"com.apple.springboard","frame":[285,19,19,13],"label":"Cellular","layer":"status","ref":"e12","role":"element"},
            {"frame":[16,118,358,53],"id":"MOTION","label":"Motion","ref":"e38","role":"button"},
            {"frame":[16,171,358,53],"label":"Sounds","ref":"e39","role":"switch","value":"1","enabled":false}],"screen":[390.0,844.0]});
        let all = nodes(&v);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].name.as_str(), all[0].id.as_str()),
            ("Motion", "MOTION")
        );
        assert_eq!(all[1].states, ["disabled", "on"]);
        let v = serde_json::json!({"phones":[{"id":"device-a64-one","name":"one","model":"iPhone 17e","os":"iOS 27.2","installed":true,"state":"off"}]});
        let d = &phones(&v)[0];
        assert_eq!(
            (d.id.as_str(), d.name.as_str(), d.on),
            ("one", "one · iPhone 17e", false)
        );
    }
}
