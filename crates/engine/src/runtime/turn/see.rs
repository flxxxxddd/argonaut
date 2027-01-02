//! The tool `screen`: the agent looks at what it builds, and uses it like a person does.
use super::*;
use crate::{
    context::Shot,
    screens::{self, Open, Screens, Way, Wish},
};
use argonaut_screens::{
    Area, At, Size,
    keys::Key,
    phone::{Device, Kind},
    picture::Picture,
    serve,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

/// What only looks, and is there in every mode that has tools.
const LOOKS: [&str; 6] = ["look", "logs", "wait", "devices", "compare", "matrix"];
const ACTS: [&str; 17] = [
    "open", "tap", "type", "key", "scroll", "drag", "hover", "go", "back", "reload", "eval",
    "size", "button", "record", "stop", "replay", "close",
];
/// So many pictures of one answer stay before the eyes of the model. Then the oldest go, all but so many.
const SHOWN: (usize, usize) = (12, 4);

/// What one answer knows of the screens of its chat.
pub(super) struct Eyes {
    pub screens: Screens,
    pub wish: Wish,
    /// the model takes pictures
    pub sees: bool,
    /// those of the calls that were just done
    shots: Vec<Shot>,
    /// files have changed since it has looked
    wrote: bool,
    told: bool,
    /// how it was before the first change
    first: Option<(Arc<Open>, Picture)>,
    began: bool,
}
impl Eyes {
    pub fn of(screens: &Screens, cfg: &V) -> Self {
        Self {
            screens: screens.clone(),
            wish: Wish::of(cfg),
            sees: false,
            shots: vec![],
            wrote: false,
            told: false,
            first: None,
            began: false,
        }
    }
}
/// Why someone has to say yes first.
enum Ask {
    Host(String),
    /// A command. It goes by itself where commands do.
    Command(bool),
    Device(String),
    /// Something that would get out past a closed network.
    Out,
}
enum Todo {
    Open(Box<(Way, After)>),
    On(Arc<Open>),
    Devices,
}
/// What comes onto a phone once it is open.
#[derive(Default)]
struct After {
    file: Option<PathBuf>,
    app: String,
}
struct Plan {
    /// in a line, for the eyes of the person
    words: String,
    why: &'static str,
    ask: Option<Ask>,
    todo: Todo,
}
/// What came of it.
#[derive(Default)]
struct Seen {
    text: String,
    shots: Vec<(String, Picture)>,
}
impl From<String> for Seen {
    fn from(text: String) -> Self {
        Self {
            text,
            shots: vec![],
        }
    }
}
/// The eyes of the person see what it does, for as long as it does it.
struct Busy(Arc<Open>);
impl Busy {
    fn new(o: &Arc<Open>, what: &str) -> Self {
        o.does(what);
        Self(o.clone())
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.does("")
    }
}

/// As large as it is worth it: no model looks at more dots, and all of them are paid.
async fn fit(p: Picture) -> Picture {
    let (w, h) = (p.w.max(1.), p.h.max(1.));
    let most = (1568. / w.max(h)).min((1_180_000. / (w * h)).sqrt());
    // letters are sharp only with whole dots
    let most = if (1. ..1.35).contains(&most) {
        1.
    } else {
        most.clamp(0.1, 2.)
    };
    let was = p.clone();
    let cut = tokio::task::spawn_blocking(move || {
        let now = Picture::size(&p.data).map_or(1., |s| s.0 as f64 / p.w.max(1.));
        if now <= most * 1.02 && p.kind == "image/jpeg" {
            Ok(p)
        } else {
            p.cut(most, None)
        }
    });
    cut.await.ok().and_then(Result::ok).unwrap_or(was)
}
fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() > most {
        true => line.chars().take(most).collect::<String>() + "…",
        false => line,
    }
}
pub(in crate::runtime) fn listed(all: &[Device]) -> String {
    if all.is_empty() {
        return "There is no phone here: no simulator of Xcode or x86sim, and no Android phone or emulator.".into();
    }
    let row = |d: &Device| {
        let how = match (d.real, d.on) {
            (true, _) => "a real one, connected",
            (_, true) => "on",
            _ => "off",
        };
        format!("{} ({}, {}, {how})", d.name, d.os, d.shape)
    };
    all.iter().map(row).collect::<Vec<_>>().join("\n")
}
/// The phone that is meant by a few words: its name, its number, or only its kind. One that is on comes first.
fn meant(all: &[Device], words: &str) -> Option<Device> {
    let w = words.trim().to_lowercase();
    let is = |d: &&Device| -> bool {
        let name = d.name.to_lowercase();
        match w.as_str() {
            "ios" | "iphone" | "phone" | "simulator" => {
                d.kind != Kind::Android && d.shape == "phone"
            }
            "ipad" | "tablet" => d.shape == "tablet" && (w == "tablet" || d.kind != Kind::Android),
            "android" | "emulator" => d.kind == Kind::Android,
            _ => name.contains(&w) || d.id.to_lowercase() == w,
        }
    };
    let exact = all
        .iter()
        .find(|d| d.name.to_lowercase() == w || d.id.to_lowercase() == w);
    let found = exact.or_else(|| all.iter().filter(is).find(|d| d.on && !d.real));
    let found = found.or_else(|| all.iter().filter(is).find(|d| !d.real));
    found.or_else(|| all.iter().find(is)).cloned()
}

impl Turn {
    /// Whose it is, when it is neither of this computer nor of the project.
    fn strange(&self, place: &str) -> Option<String> {
        if let Some(path) = place.strip_prefix("file://") {
            let path = percent(path);
            let own = self
                .scope
                .place(&path)
                .is_ok_and(|p| p.inside && !policy::sensitive(&p.path));
            return (!own && !self.eyes.screens.allowed(&self.chat, &path)).then_some(path);
        }
        let host = argonaut_screens::page::foreign(place)?;
        (!place.is_empty() && !self.eyes.screens.allowed(&self.chat, &host)).then_some(host)
    }
    async fn screen_plan(&self, paths: &Paths, act: &str, a: &V) -> Result<Plan, String> {
        match act {
            "open" => return self.opens(paths, a).await,
            "devices" => {
                return Ok(Plan {
                    words: "devices".into(),
                    why: "which phones there are",
                    ask: None,
                    todo: Todo::Devices,
                });
            }
            _ => {}
        }
        let o = self.eyes.screens.meant(&self.chat, s(&a["screen"]))?;
        o.screen()?;
        let named = |id: &str| {
            let name = o.screen().map(|s| s.called(id)).unwrap_or_default();
            if name.is_empty() { id.to_owned() } else { name }
        };
        let what = match (s(&a["ref"]), a["x"].as_f64(), a["y"].as_f64()) {
            ("", Some(x), Some(y)) => format!("{x:.0},{y:.0}"),
            ("", ..) => String::new(),
            (id, ..) => named(id),
        };
        let more = match act {
            "type" => format!(
                "{:?}{}",
                short(s(&a["text"]), 60),
                match what.as_str() {
                    "" => String::new(),
                    w => format!(" into {w}"),
                }
            ),
            "key" => s(&a["key"]).into(),
            "scroll" => format!("{what} by {}", a["by"].as_f64().unwrap_or(400.))
                .trim()
                .into(),
            "drag" => format!("{what} to {}", s(&a["to"])),
            "wait" => match s(&a["text"]) {
                "" => format!("{} s", a["seconds"].as_f64().unwrap_or(1.)),
                t => format!(
                    "{}{:?}",
                    if a["gone"] == true {
                        "until gone "
                    } else {
                        "for "
                    },
                    short(t, 60)
                ),
            },
            "go" => [s(&a["address"]), s(&a["app"])].join(" ").trim().into(),
            "eval" => short(s(&a["script"]), 100),
            "size" => ["size", "letters"]
                .iter()
                .map(|k| s(&a[*k]).to_owned())
                .chain(
                    a["dark"]
                        .as_bool()
                        .map(|d| if d { "dark" } else { "light" }.into()),
                )
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" "),
            "button" => s(&a["button"]).into(),
            "compare" => format!("with {}", s(&a["file"])),
            _ => what,
        };
        // what is there now belongs to someone, and so does where it goes
        let mut ask = self.strange(&o.face.state().place).map(Ask::Host);
        if act == "go" && o.kind == "page" {
            let to = argonaut_screens::address(s(&a["address"]), self.scope.root.as_deref())?;
            ask = self.strange(&to).map(Ask::Host)
        }
        if act == "eval" && ask.is_none() && !self.fence.open() {
            ask = Some(Ask::Out)
        }
        if matches!(act, "close" | "back" | "stop") {
            ask = None
        }
        Ok(Plan {
            words: format!("{act} {more}").trim().into(),
            why: match act {
                "look" | "matrix" => "look at the screen",
                "compare" => "compare the screen with the design",
                "logs" => "read what it has said",
                "eval" => "run a script in the page",
                _ => "use what it has built",
            },
            ask,
            todo: Todo::On(o),
        })
    }
    async fn opens(&self, paths: &Paths, a: &V) -> Result<Plan, String> {
        let root = self.scope.root.as_deref();
        let size = match s(&a["size"]) {
            "" => Size::default(),
            t => Size::read(t).ok_or("a size is phone, tablet, computer, or like 1024x768")?,
        };
        let plan = |words: String, why, ask, todo| Plan {
            words,
            why,
            ask,
            todo,
        };
        let room = || self.fence.room(root, paths);
        let command = s(&a["command"]).trim();
        if !s(&a["program"]).trim().is_empty() {
            if let Some(why) = argonaut_screens::no_desktop() {
                return Err(why.into());
            }
            let line = s(&a["program"]).trim().to_owned();
            let name = line
                .split_whitespace()
                .find(|w| !w.contains('='))
                .unwrap_or(&line);
            let name = name.rsplit('/').next().unwrap_or(name).to_owned();
            let at = root.unwrap_or(&paths.home).to_owned();
            let room = room();
            let within = room.is_some();
            let run = line.clone();
            let make = move |door: &std::path::Path, env: &[(String, String)]| {
                // the way to the hidden screen leads through these two folders
                let room = room.map(|r| r.with(door, false).with("/tmp/.X11-unix".as_ref(), false));
                screens::command(&run, &at, room.as_ref(), env)
            };
            let way = Way::App(name, Box::new(make), size);
            return Ok(plan(
                line,
                "start a program on a hidden screen",
                Some(Ask::Command(within)),
                Todo::Open(Box::new((way, After::default()))),
            ));
        }
        let (device, app) = (s(&a["device"]).trim(), s(&a["app"]).trim());
        if !device.is_empty() || !app.is_empty() {
            let all = self.eyes.screens.devices().await;
            let found = meant(&all, if device.is_empty() { "phone" } else { device });
            let d = found
                .ok_or_else(|| format!("There is no such phone. Here are:\n{}", listed(&all)))?;
            let ask = (d.real && !self.eyes.screens.allowed(&self.chat, &d.id))
                .then(|| Ask::Device(d.id.clone()));
            let words = format!("open {} {app}", d.name).trim().to_owned();
            let after = self.brings(app)?;
            return Ok(plan(
                words,
                "open a phone",
                ask,
                Todo::Open(Box::new((Way::Phone(d), after))),
            ));
        }
        if a["serve"] == true || !command.is_empty() {
            let root =
                root.ok_or("This chat has no project yet. Call work_in with its folder first")?;
            let mut way = match command {
                "" => serve::ways(root).into_iter().next().ok_or(
                    "There is no dev server to be found in this project. Give its command, or an address",
                )?,
                line => serve::Way {
                    command: line.into(),
                    name: short(line, 30),
                    at: root.into(),
                },
            };
            // a server of this project that runs already is shown, and not started twice
            if way.command.is_empty() {
                let words = format!("open {}", way.name);
                return Ok(plan(
                    words,
                    "show the page",
                    None,
                    Todo::Open(Box::new((Way::Serve(way, None, size), After::default()))),
                ));
            }
            let room = room().map(|r| r.reachable());
            let within = room.is_some() && self.fence.open();
            let c = screens::command(&way.command, &way.at, room.as_ref(), &[])?;
            if way.at != root {
                way.name = format!(
                    "{} in {}",
                    way.name,
                    way.at.strip_prefix(root).unwrap_or(&way.at).display()
                )
            }
            let words = way.command.clone();
            return Ok(plan(
                words,
                "start the dev server",
                Some(Ask::Command(within)),
                Todo::Open(Box::new((
                    Way::Serve(way, Some(Box::new(c)), size),
                    After::default(),
                ))),
            ));
        }
        let at = match s(&a["address"]).trim() {
            "" => return Err("open needs address, serve, command, device or program".into()),
            t => argonaut_screens::address(t, root)?,
        };
        let ask = self.strange(&at).map(Ask::Host);
        Ok(plan(
            format!("open {at}"),
            "open a page",
            ask,
            Todo::Open(Box::new((Way::Page(at, size), After::default()))),
        ))
    }
    /// A program for a phone: a file that is put on it, or the name of one that is there.
    fn brings(&self, app: &str) -> Result<After, String> {
        let file = [".app", ".ipa", ".apk"]
            .iter()
            .any(|e| app.trim_end_matches('/').ends_with(e));
        if !file {
            return Ok(After {
                file: None,
                app: app.into(),
            });
        }
        let place = self.scope.place(app)?;
        if !place.inside
            && self.scope.root.is_some()
            && !place
                .path
                .starts_with(self.scope.home.join("Library/Developer"))
        {
            return Err(format!("{} is not in the project", place.shown));
        }
        if !place.path.exists() {
            return Err(format!("There is no {}. Build it first", place.shown));
        }
        Ok(After {
            file: Some(place.path),
            app: String::new(),
        })
    }

    pub(super) async fn screen(
        &mut self,
        paths: &Paths,
        call: &Call,
        before: &[V],
    ) -> Result<tools::Outcome, String> {
        let a = &call.args;
        let act = s(&a["action"]);
        if !LOOKS.contains(&act) && !ACTS.contains(&act) {
            let all: Vec<&str> = LOOKS.into_iter().chain(ACTS).collect();
            return Ok((
                format!("There is no action {act:?}. There are: {}", all.join(", ")),
                true,
            ));
        }
        if !LOOKS.contains(&act) && !self.mode.acts() {
            let why = format!(
                "Refused: in {} mode a screen can be looked at, and not used. Only the user can change the mode.",
                self.mode.name()
            );
            return self.denied(call, why).await;
        }
        let plan = match self.screen_plan(paths, act, a).await {
            Ok(p) => p,
            Err(e) => return Ok((e, true)),
        };
        let why = match s(&a["why"]).trim() {
            "" => plan.why,
            w => w,
        };
        let mut part = json!({"type":"tool","id":token(),"call":call.id,"step":self.step,"root":false,"name":call.name,"args":a,"why":why,"command":plan.words,"act":act,"state":"running","output":""});
        if let Todo::On(o) = &plan.todo {
            part["screen"] = json!(o.id)
        }
        let within = match &plan.ask {
            None => None,
            Some(Ask::Host(h)) => {
                part["host"] = json!(h);
                Some(self.fence.open())
            }
            Some(Ask::Command(within)) => {
                // like any command: behind the fence a trusted chat does not ask for it
                part[if *within { "serves" } else { "outside" }] = json!(true);
                Some(*within)
            }
            Some(Ask::Device(_) | Ask::Out) => Some(false),
        };
        let i = self.parts().len();
        if within.is_some() {
            part["state"] = json!("ask")
        }
        self.parts().push(part);
        if let Some(within) = within {
            if self.mode == policy::Mode::Free && !within {
                let told = "Refused: in free mode nobody is asked, and this needs a yes of the user. Go on without it and say at the end what is left for them.";
                return self.refused(i, told).await;
            }
            if !self.save(Point::Ask(within)).await? {
                return self.refused(i, "The user refused this.").await;
            }
            if let Some(Ask::Host(h) | Ask::Device(h)) = &plan.ask {
                self.eyes.screens.allow(&self.chat, h)
            }
            self.parts()[i]["state"] = json!("running");
        }
        self.save(Point::Save).await?;
        let words = plan.words.clone();
        let said = match plan.todo {
            Todo::Devices => Ok(listed(&self.eyes.screens.devices().await).into()),
            Todo::Open(it) => self.begins(i, it.0, it.1).await,
            Todo::On(o) if act == "close" => {
                self.eyes.screens.close(&o.id).await;
                Ok("closed".to_owned().into())
            }
            Todo::On(o) => {
                let _busy = Busy::new(&o, &words);
                self.uses(&o, act, a, before).await
            }
        };
        if !matches!(act, "devices" | "close" | "record" | "stop") {
            self.eyes.wrote = false
        }
        let bad = said.is_err();
        let seen = said.unwrap_or_else(Seen::from);
        let mut text = seen.text.trim_end().to_owned();
        let mut shots = vec![];
        for (of, p) in seen.shots {
            let p = fit(p).await;
            if let Ok(at) = self.eyes.screens.keep(&self.chat, &p.data, "screen.jpg") {
                shots.push(json!({"path":at,"name":of,"w":p.w,"h":p.h}))
            }
            if self.eyes.sees {
                let data = STANDARD.encode(&p.data);
                self.eyes.shots.push(Shot {
                    of,
                    kind: p.kind,
                    data,
                })
            }
        }
        if !shots.is_empty() && !self.eyes.sees {
            text += "\n(This model takes no pictures, so it has only the words of the screen. The user sees the picture.)"
        }
        if text.is_empty() {
            text = "done".into()
        }
        let p = &mut self.parts()[i];
        p["state"] = json!("done");
        p["code"] = json!(i32::from(bad));
        if !shots.is_empty() {
            p["shots"] = json!(shots)
        }
        p["output"] = json!(text);
        p["told"] = json!(text);
        self.save(Point::Save).await?;
        Ok((text, bad))
    }
    async fn refused(&mut self, i: usize, told: &str) -> Result<tools::Outcome, String> {
        let part = &mut self.parts()[i];
        part["state"] = json!("refused");
        part["told"] = json!(told);
        self.save(Point::Save).await?;
        Ok((told.into(), true))
    }
    /// It goes on when the answer is stopped, so nothing is left half open.
    async fn begins(&mut self, i: usize, way: Way, after: After) -> Result<Seen, String> {
        // the same page again is the same screen
        if let Way::Page(at, size) = &way
            && let Some(o) = self.eyes.screens.of(&self.chat).into_iter().rfind(|o| {
                o.kind == "page"
                    && argonaut_screens::host(&o.face.state().place) == argonaut_screens::host(at)
            })
        {
            self.parts()[i]["screen"] = json!(o.id);
            let _busy = Busy::new(&o, "opens");
            o.screen()?.size(*size).await?;
            o.go(at).await?;
            return self.whole(&o).await;
        }
        if let Way::Phone(d) = &way
            && let Some(o) = self
                .eyes
                .screens
                .of(&self.chat)
                .into_iter()
                .rfind(|o| o.what == d.id)
        {
            self.parts()[i]["screen"] = json!(o.id);
            let _busy = Busy::new(&o, "opens");
            self.installs(&o, after).await?;
            return self.whole(&o).await;
        }
        let (all, chat, wish) = (
            self.eyes.screens.clone(),
            self.chat.clone(),
            self.eyes.wish.clone(),
        );
        let opened = tokio::spawn(async move { all.open(&chat, way, &wish).await });
        let o = opened.await.map_err(|e| e.to_string())??;
        self.parts()[i]["screen"] = json!(o.id);
        let _busy = Busy::new(&o, "opens");
        self.installs(&o, after).await?;
        self.whole(&o).await
    }
    async fn installs(&self, o: &Arc<Open>, after: After) -> Result<(), String> {
        let phone = match o.screen()?.phone() {
            Ok(p) => p,
            Err(_) => return Ok(()),
        };
        let app = match &after.file {
            Some(f) => phone.install(f).await?,
            None => after.app,
        };
        if !app.is_empty() {
            phone.go(&app).await?
        }
        phone.settle().await;
        Ok(())
    }
    /// All of it, in words and as a picture.
    async fn whole(&self, o: &Arc<Open>) -> Result<Seen, String> {
        let screen = o.screen()?;
        screen.settle().await;
        let st = o.face.state();
        if !st.error.is_empty() {
            return Err(format!("{}: {}{}", st.place, st.error, self.troubles(o)));
        }
        if let Some(host) = self.strange(&st.place) {
            return Ok(moved(&host).into());
        }
        let look = screen.look(false, "").await?;
        let text = format!(
            "screen {}, {}×{} points\n{}{}",
            o.id,
            st.size.w,
            st.size.h,
            look.text(),
            self.troubles(o)
        );
        let p = screen
            .shot(if st.size.w < 700 { 2. } else { 1. }, false, None)
            .await?;
        Ok(Seen {
            text,
            shots: vec![(format!("screen {}", o.id), p)],
        })
    }
    fn troubles(&self, o: &Open) -> String {
        let rows = o.troubles();
        if rows.is_empty() {
            return String::new();
        }
        let n = rows.len();
        let mut out = String::from("\nnew errors:\n");
        for r in rows.iter().skip(n.saturating_sub(12)) {
            out += &(said(r) + "\n")
        }
        out
    }
    /// Where something is, by its name or by its place.
    async fn aim(&self, o: &Open, id: &V, a: &V) -> Result<(At, String), String> {
        let screen = o.screen()?;
        let id = s(id);
        if let Some(at) = screens::place(id) {
            return Ok((at, String::new()));
        }
        if id.is_empty() {
            return match (a["x"].as_f64(), a["y"].as_f64()) {
                (Some(x), Some(y)) => Ok((At { x, y }, String::new())),
                _ => Err("name it with ref, or its place with x and y".into()),
            };
        }
        let (area, over) = screen.spot(id).await?;
        if !over.is_empty() {
            return Err(format!(
                "{id} is covered by {over}. Close that first, or tap by x and y"
            ));
        }
        Ok((area.middle(), screen.called(id)))
    }
    async fn uses(
        &mut self,
        o: &Arc<Open>,
        act: &str,
        a: &V,
        before: &[V],
    ) -> Result<Seen, String> {
        let screen = o.screen()?;
        let hold = a["hold"].as_f64().unwrap_or(0.).clamp(0., 10.);
        match act {
            "look" => {
                let from = s(&a["ref"]);
                if from.is_empty() && a["whole"] != true {
                    return self.whole(o).await;
                }
                let look = screen.look(a["whole"] == true, from).await?;
                let st = o.face.state();
                let (p, of) = match from {
                    "" => (
                        screen.shot(1., true, None).await?,
                        format!("all of screen {}", o.id),
                    ),
                    id => {
                        let part = screens::around(screen.spot(id).await?.0, st.size);
                        (screen.shot(2., false, Some(part)).await?, screen.called(id))
                    }
                };
                return Ok(Seen {
                    text: look.text() + &self.troubles(o),
                    shots: vec![(of, p)],
                });
            }
            "tap" => {
                let (at, name) = self.aim(o, &a["ref"], a).await?;
                let count = a["count"].as_u64().unwrap_or(1).clamp(1, 3) as u32;
                o.tap(&name, at, count, hold).await?
            }
            "type" => {
                let text = s(&a["text"]);
                let id = s(&a["ref"]);
                let chosen = match screen.page() {
                    Ok(_) if !id.is_empty() => o.choose(id, text).await?,
                    _ => false,
                };
                if !chosen {
                    if !id.is_empty() {
                        o.focus(id, a["clear"] != false).await?
                    } else if a["x"].is_number() {
                        let (at, _) = self.aim(o, &V::Null, a).await?;
                        o.tap("", at, 1, 0.).await?;
                        screen.settle().await
                    }
                    o.text(text).await?;
                    if a["submit"] == true {
                        o.key("enter").await?
                    }
                }
            }
            "key" => {
                let keys = s(&a["key"]);
                Key::read(keys)?;
                for _ in 0..a["count"].as_u64().unwrap_or(1).clamp(1, 50) {
                    o.key(keys).await?
                }
            }
            "scroll" => {
                let by = a["by"].as_f64().unwrap_or(400.).clamp(-20_000., 20_000.);
                let (dx, dy) = if a["sideways"] == true {
                    (by, 0.)
                } else {
                    (0., by)
                };
                let far = o.scroll(s(&a["ref"]), dx, dy).await?;
                screen.settle().await;
                let mut seen = self.news(o).await?;
                if let Some((y, most)) = far {
                    seen.text = format!("it is at {y:.0} of {most:.0} now\n{}", seen.text)
                }
                return Ok(seen);
            }
            "drag" => {
                let (from, _) = self.aim(o, &a["ref"], a).await?;
                let (to, _) = self.aim(o, &a["to"], &V::Null).await?;
                o.drag(from, to, hold).await?
            }
            "hover" => {
                let (at, _) = self.aim(o, &a["ref"], a).await?;
                screen.hover(at).await?
            }
            "wait" => {
                let seconds = a["seconds"].as_f64();
                let text = s(&a["text"]);
                if text.is_empty() {
                    tokio::time::sleep(Duration::from_secs_f64(
                        seconds.unwrap_or(1.).clamp(0., 30.),
                    ))
                    .await
                } else {
                    let most = seconds.unwrap_or(10.).clamp(0.5, 60.);
                    let gone = a["gone"] == true;
                    if !screen
                        .waits(text, gone, Duration::from_secs_f64(most))
                        .await?
                    {
                        let what = if gone {
                            "is still there"
                        } else {
                            "has not come"
                        };
                        let now = self.news(o).await?;
                        return Err(format!("{text:?} {what} after {most} s\n{}", now.text));
                    }
                }
            }
            "go" => {
                if o.kind == "page" {
                    let to =
                        argonaut_screens::address(s(&a["address"]), self.scope.root.as_deref())?;
                    o.go(&to).await?
                } else {
                    let after = self.brings(
                        [s(&a["app"]), s(&a["address"])]
                            .into_iter()
                            .find(|t| !t.is_empty())
                            .unwrap_or_default(),
                    )?;
                    self.installs(o, after).await?
                }
                return self.whole(o).await;
            }
            "back" => match screen.page() {
                Ok(p) => p.step(-1).await?,
                Err(_) => screen.phone()?.button("back").await?,
            },
            "reload" => {
                screen.page()?.reload().await?;
                return self.whole(o).await;
            }
            "eval" => {
                let out = screen.page()?.eval(s(&a["script"])).await?;
                screen.settle().await;
                let out: String = out.chars().take(12_000).collect();
                return Ok((out + &self.troubles(o)).into());
            }
            "logs" => return self.logs(o, a).await,
            "size" => {
                if let Some(size) = Some(s(&a["size"])).filter(|t| !t.is_empty()) {
                    let size = Size::read(size)
                        .ok_or("a size is phone, tablet, computer, or like 1024x768")?;
                    screen.size(size).await?
                }
                if let Some(dark) = a["dark"].as_bool() {
                    screen.dark(dark).await?
                }
                if let Some(l) = Some(s(&a["letters"])).filter(|t| !t.is_empty()) {
                    screen.phone()?.letters(l).await?
                }
                return self.whole(o).await;
            }
            "button" => {
                screen.phone()?.button(s(&a["button"])).await?;
                return self.whole(o).await;
            }
            "compare" => return self.compare(o, s(&a["file"]), before).await,
            "matrix" => {
                let cells = o.cells().await?;
                let names: Vec<&str> = cells.iter().map(|c| c.name).collect();
                let text = format!(
                    "the same screen as: {}{}",
                    names.join("; "),
                    self.troubles(o)
                );
                let mut shots = vec![];
                for c in cells {
                    // several of them together are not dearer than two
                    let most = (900. / c.shot.w.max(c.shot.h)).clamp(0.1, 1.2);
                    shots.push((c.name.to_owned(), c.shot.cut(most, None).unwrap_or(c.shot)))
                }
                return Ok(Seen { text, shots });
            }
            "record" => {
                self.eyes.screens.record(o).await?;
                return Ok("It is recorded now: each step, and a video when ffmpeg is here. Do the steps, then use stop.".to_owned().into());
            }
            "stop" => {
                let film = self.eyes.screens.stop(o).await?;
                let mut text = format!(
                    "recorded, {:.0} s, {} steps. replay does them again.\n{}",
                    film.seconds,
                    film.count(),
                    film.words()
                );
                if let Some(v) = &film.video {
                    text += &format!("\nthe video: {}", v.display());
                    if let Some(p) = self.parts().last_mut() {
                        p["video"] = json!(v)
                    }
                }
                return Ok(text.into());
            }
            "replay" => {
                let n = self.eyes.screens.again(o).await?;
                let mut seen = self.whole(o).await?;
                seen.text = format!("all {n} steps were done again\n{}", seen.text);
                return Ok(seen);
            }
            _ => return Err(format!("There is no action {act}")),
        }
        screen.settle().await;
        self.news(o).await
    }
    /// What has come of a step: what is other than before, and what went wrong.
    async fn news(&self, o: &Arc<Open>) -> Result<Seen, String> {
        let st = o.face.state();
        if st.gone {
            return Err(format!("the screen has gone: {}", st.error));
        }
        if let Some(host) = self.strange(&st.place) {
            return Ok(moved(&host).into());
        }
        let screen = o.screen()?;
        let mut text = screen.news().await?;
        if !st.error.is_empty() {
            text = format!("the page could not be opened: {}\n{text}", st.error)
        }
        text += &self.troubles(o);
        // a program of the desktop says nothing in words
        let shots = match o.kind {
            "app" => vec![(
                format!("screen {}", o.id),
                screen.shot(1., false, None).await?,
            )],
            _ => vec![],
        };
        Ok(Seen { text, shots })
    }
    async fn logs(&self, o: &Arc<Open>, a: &V) -> Result<Seen, String> {
        use std::sync::atomic::Ordering;
        let mut out = String::new();
        if let Ok(p) = o.screen()?.phone() {
            let seconds = a["seconds"].as_f64().unwrap_or(30.).clamp(1., 600.) as u64;
            out = p.logs(s(&a["app"]), seconds).await?;
            let n = out.chars().count();
            out = out.chars().skip(n.saturating_sub(12_000)).collect()
        } else {
            let want = s(&a["text"]).to_lowercase();
            let rows = o.face.rows(0);
            let rows: Vec<String> = rows
                .iter()
                .map(said)
                .filter(|r| want.is_empty() || r.to_lowercase().contains(&want))
                .collect();
            for r in rows.iter().skip(rows.len().saturating_sub(80)) {
                out += r;
                out.push('\n')
            }
        }
        o.read.store(o.face.last(), Ordering::Relaxed);
        Ok(if out.trim().is_empty() {
            "nothing was said"
        } else {
            out.trim_end()
        }
        .to_owned()
        .into())
    }
    /// The design is a picture of the project, or one that the user has given to the chat.
    async fn compare(&self, o: &Arc<Open>, file: &str, before: &[V]) -> Result<Seen, String> {
        let given = before
            .iter()
            .rev()
            .flat_map(|m| list(&m["files"]))
            .filter(|f| f["kind"] == "image");
        let given = given
            .filter(|f| file.is_empty() || f["name"] == file)
            .map(|f| PathBuf::from(s(&f["path"])));
        let path = match given.into_iter().next() {
            Some(p) => p,
            None if file.is_empty() => {
                return Err("name the picture of the design with file".into());
            }
            None => {
                let place = self.scope.place(file)?;
                if !place.inside {
                    return Err(format!(
                        "{} is not in the project, and the user has given no picture of that name",
                        place.shown
                    ));
                }
                place.path
            }
        };
        let design = tokio::fs::read(&path)
            .await
            .map_err(|_| format!("there is no picture {file}"))?;
        let size = Picture::size(&design).ok_or("only png and jpeg pictures can be compared")?;
        let screen = o.screen()?;
        screen.settle().await;
        let st = o.face.state();
        // as much of it as the design shows
        let tall = size.1 as f64 * st.size.w as f64 / size.0 as f64 > st.size.h as f64 * 1.05;
        let shot = screen.shot(1., tall && o.kind == "page", None).await?;
        let look = screen.look(tall, "").await.unwrap_or_default();
        let (w, h) = (shot.w, size.1 as f64 * shot.w / size.0 as f64);
        let compared = tokio::task::spawn_blocking(move || {
            let drawn = Picture::of(&Picture::read(&design)?, w, h)?;
            Ok::<_, String>((shot.against(&design)?, drawn, shot))
        });
        let (differs, drawn, _) = compared.await.map_err(|e| e.to_string())??;
        let mut text = format!(
            "{:.1} % of the screen is not like the design ({}×{} there, {}×{} points here).\n",
            differs.part * 100.,
            size.0,
            size.1,
            st.size.w,
            st.size.h
        );
        for (n, d) in differs.areas.iter().take(12).enumerate() {
            let over = look.marks.iter().filter(|m| meets(&m.area, d)).take(3);
            let over: Vec<String> = over
                .map(|m| format!("{} {} {}", m.id, m.role, m.name))
                .collect();
            text += &format!(
                "{}. {:.0}×{:.0} at {:.0},{:.0}{}\n",
                n + 1,
                d.w,
                d.h,
                d.x,
                d.y,
                if over.is_empty() {
                    String::new()
                } else {
                    format!(": {}", over.join("; "))
                }
            )
        }
        if differs.areas.is_empty() {
            text += "No place is different.\n"
        }
        text += "On the picture of the screen these places have a frame. Letters that are only drawn a little differently do not count.";
        Ok(Seen {
            text,
            shots: vec![
                (
                    "the screen, with frames where it differs".into(),
                    differs.shown,
                ),
                ("the design".into(), drawn),
            ],
        })
    }

    // ── around the work itself ──
    /// Before the first thing that can change a file: how it looks now.
    pub(super) async fn glance(&mut self, tool: &str) {
        let acts =
            matches!(policy::effect(tool), Some(policy::Effect::Write)) || tool == "run_command";
        if !acts || std::mem::replace(&mut self.eyes.began, true) {
            return;
        }
        let Some(o) = self
            .eyes
            .screens
            .of(&self.chat)
            .pop()
            .filter(|o| o.kind != "app")
        else {
            return;
        };
        self.eyes.first = shot(&o).await.map(|p| (o, p))
    }
    /// Files have changed: pages that do not see it by themselves are loaded anew.
    pub(super) async fn changed(&mut self) {
        if self.eyes.screens.changed(&self.chat).await {
            self.eyes.wrote = true
        }
    }
    /// The answer ends, and nobody has looked at what was done. That is said once.
    pub(super) fn unseen(&mut self) -> bool {
        let e = &mut self.eyes;
        let says = e.wish.look
            && e.wrote
            && !e.told
            && self.mode.acts()
            && !self.known.hidden.iter().any(|h| h == "screen");
        e.told |= says;
        says
    }
    /// How it was and how it is, when that is not the same.
    pub(super) async fn difference(&mut self) {
        let Some((o, was)) = self.eyes.first.take() else {
            return;
        };
        if !o.screen().is_ok() {
            return;
        }
        o.screen().unwrap().settle().await;
        let Some(is) = shot(&o)
            .await
            .filter(|p| p.print() != was.print() && (p.w, p.h) == (was.w, was.h))
        else {
            return;
        };
        let data = was.data.clone();
        let (part, is) = match tokio::task::spawn_blocking(move || {
            (is.against(&data).map(|d| d.part), is)
        })
        .await
        {
            Ok((Ok(part), is)) => (part, is),
            _ => return,
        };
        // a clock or a cursor is no change
        if part < 0.002 {
            return;
        }
        let all = &self.eyes.screens;
        let (Ok(a), Ok(b)) = (
            all.keep(&self.chat, &was.data, "before.jpg"),
            all.keep(&self.chat, &is.data, "after.jpg"),
        ) else {
            return;
        };
        self.message["seen"] = json!({"before":a,"after":b,"w":is.w,"h":is.h,"part":part,"screen":o.id,"place":o.face.state().place})
    }
    /// The pictures of the last calls go to the model with what they said. Old ones leave.
    pub(super) fn show(&mut self, api: context::Api, added: &mut Vec<V>, mut results: Vec<V>) {
        api.seen(&mut results, std::mem::take(&mut self.eyes.shots));
        added.extend(results);
        if context::pictures(added) > SHOWN.0 && context::forget_pictures(added, SHOWN.1) {
            // signed reasoning stands for what was before it
            generation::unsign(added);
        }
    }
}
async fn shot(o: &Arc<Open>) -> Option<Picture> {
    let all = async { o.screen().ok()?.shot(1., false, None).await.ok() };
    tokio::time::timeout(Duration::from_secs(4), all)
        .await
        .ok()?
}
fn moved(host: &str) -> String {
    format!(
        "The screen shows {host} now, which is not of this project. What is there is told after the user has allowed it: the next step asks them."
    )
}
fn meets(a: &Area, b: &Area) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
/// One line of what a page has said.
fn said(r: &argonaut_screens::face::Row) -> String {
    let mut out = match (r.kind, r.status) {
        ("net", Some(s)) => format!("net {s} {} {}", r.text, r.from),
        ("net", None) => format!("net {} {}", r.text, r.from),
        (k, _) if r.from.is_empty() => format!("{k}: {}", r.text),
        (k, _) => format!("{k}: {} ({})", r.text, r.from),
    };
    if let Some(ms) = r.ms.filter(|_| r.kind == "net") {
        out += &format!(" {ms} ms")
    }
    if r.times > 1 {
        out += &format!(" ×{}", r.times)
    }
    out
}
fn percent(path: &str) -> String {
    let b = path.split(['?', '#']).next().unwrap_or_default().as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%').then(|| path.get(i + 1..i + 3)).flatten();
        match code.and_then(|c| u8::from_str_radix(c, 16).ok()) {
            Some(c) => {
                out.push(c);
                i += 3
            }
            None => {
                out.push(b[i]);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_phone_that_is_meant() {
        let d = |kind, name: &str, shape, on, real| Device {
            kind,
            id: format!("id-{name}"),
            name: name.into(),
            os: "iOS 27".into(),
            on,
            real,
            shape,
        };
        let all = [
            d(Kind::Xcode, "iPhone 17", "phone", false, false),
            d(Kind::Xcode, "iPhone 17 Pro", "phone", true, false),
            d(Kind::Xcode, "iPad Air", "tablet", false, false),
            d(Kind::Android, "Pixel", "phone", false, true),
        ];
        let name = |w: &str| meant(&all, w).map(|d| d.name);
        assert_eq!(name("iphone").unwrap(), "iPhone 17 Pro");
        assert_eq!(name("iPhone 17").unwrap(), "iPhone 17");
        assert_eq!(name("ipad").unwrap(), "iPad Air");
        assert_eq!(name("android").unwrap(), "Pixel");
        assert_eq!(name("id-pixel").unwrap(), "Pixel");
        assert_eq!(name("nokia"), None);
    }
    #[test]
    fn a_path_is_read_from_its_address() {
        assert_eq!(percent("/a%20b/%D1%8F.html#x"), "/a b/я.html");
        assert_eq!(percent("/100%/a"), "/100%/a");
    }
}
