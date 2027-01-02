//! What a window does with the screens of a chat: it opens them, looks, and has its hands in them.
use super::{turn::listed, *};
use crate::screens::{self as eyes, Open, Part, Way, Wish};
use argonaut_screens::{At, Size, Touch, phone::Device, serve};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The chat that is meant. One that is not written yet has the name that its window gave it.
fn chat(c: &V) -> String {
    let id = [s(&c["chat"]), s(&c["draft"])];
    id.into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or_default()
        .into()
}
/// What was pointed at, in words for the model.
fn pointed(o: &Open, p: &argonaut_screens::page::Picked) -> String {
    let st = o.face.state();
    let mut out = format!(
        "The user points at this on screen {} ({}):\n",
        o.id, st.place
    );
    let mut row = |k: &str, v: &str| {
        if !v.trim().is_empty() {
            out += &format!("{k}: {}\n", v.trim())
        }
    };
    row("what", &p.name);
    row("text", &p.text);
    row("html", &p.html);
    row("path", &p.path);
    row("component", &p.parts.join(" in "));
    row("source", &p.source);
    let a = p.area;
    row(
        "place",
        &format!("{:.0}×{:.0} points at {:.0},{:.0}", a.w, a.h, a.x, a.y),
    );
    let styles = p
        .styles
        .iter()
        .map(|(k, v)| format!("{k}: {}", v.as_str().unwrap_or_default()));
    row("styles", &styles.collect::<Vec<_>>().join("; "));
    out
}

impl Owner {
    /// Where the files of a chat are, also of one that is only being begun.
    fn place_of(&self, c: &V) -> policy::Scope {
        let known = self.chats.items.get(s(&c["chat"]));
        let fresh = json!({"project":c["project"]});
        self.scope(known.unwrap_or(&fresh))
    }
    /// `screens {chat, set, get}`: which ones are open, what can be opened here, and the settings.
    pub(super) fn screens(&mut self, c: &V) -> io::Result<()> {
        if let Some(part) = Part::read(s(&c["get"])) {
            self.eyes.load(part, protocol::asker());
            return Ok(());
        }
        if c["set"].is_object() {
            let mut next = self.cfg.clone();
            let own = &mut next["agent"]["screens"];
            for k in ["on", "look"] {
                if let Some(on) = c["set"][k].as_bool() {
                    own[k] = json!(on)
                }
            }
            for k in ["browser", "address"] {
                if let Some(text) = c["set"][k].as_str() {
                    own[k] = json!(text.trim())
                }
            }
            if next != self.cfg && self.commit(next)? {
                self.preview.invalidate()
            }
        }
        let id = chat(c);
        let open: Vec<V> = self.eyes.of(&id).iter().map(|o| o.show()).collect();
        let ways = self
            .place_of(c)
            .root
            .map(|r| serve::ways(&r))
            .unwrap_or_default();
        let ways: Vec<V> = ways
            .iter()
            .map(|w| json!({"command":w.command,"name":w.name,"at":w.at}))
            .collect();
        let mut can = self.eyes.can();
        can["ways"] = json!(ways);
        can["film"] = json!(self.eyes.last_film(&id).map(|f| f.count()));
        emit(json!({"screens":{"chat":id,"open":open,"can":can}}))
    }
    /// `screen {act, id}`: one of them.
    pub(super) fn screen(&mut self, c: &V) -> io::Result<()> {
        let window = protocol::asker();
        let act = s(&c["act"]).to_owned();
        let tx = self.tx.clone();
        let say = move |v: V| {
            let tx = tx.clone();
            async move {
                let _ = tx.send(Event::Answer(window, v)).await;
            }
        };
        match act.as_str() {
            "open" => return self.opens_screen(c),
            "devices" => {
                let all = self.eyes.clone();
                tokio::spawn(async move {
                    say(json!({"screen-devices":{"rows":all.devices().await}})).await
                });
                return Ok(());
            }
            _ => {}
        }
        let Some(o) = self.eyes.get(s(&c["id"])) else {
            return emit(json!({"screen-gone":{"id":c["id"]}}));
        };
        let n = |k: &str| c[k].as_f64().unwrap_or(0.);
        let at = At {
            x: n("x"),
            y: n("y"),
        };
        // what has to be at once
        match act.as_str() {
            "seen" => {
                o.drawn(window);
                return Ok(());
            }
            "unwatch" => {
                o.unwatch(window);
                return Ok(());
            }
            "touch" => {
                if let Ok(t) = serde_json::from_value::<Touch>(c.clone()) {
                    o.touch(t).ok();
                }
                return Ok(());
            }
            "clear" => {
                o.face.hush();
                return emit(json!({"screen-log":{"id":o.id,"rows":[],"clear":true}}));
            }
            _ => {}
        }
        let (all, c, id) = (self.eyes.clone(), c.clone(), o.id.clone());
        let root = self.place_of(&c).root;
        let job = o.clone();
        // one after the other, as they came: letters must not overtake each other
        o.queue(async move {
            let o = job;
            match steps(&all, &o, &c, window, at, root).await {
                Ok(Some(v)) => say(v).await,
                Ok(None) => {}
                Err(e) => say(json!({"screen-note":{"id":id,"act":act,"text":e}})).await,
            }
        });
        Ok(())
    }
    fn opens_screen(&mut self, c: &V) -> io::Result<()> {
        let window = protocol::asker();
        let id = chat(c);
        let scope = self.place_of(c);
        let fence = fence::Fence::of(&self.cfg);
        let (all, wish, paths, tx) = (
            self.eyes.clone(),
            Wish::of(&self.cfg),
            self.paths.clone(),
            self.tx.clone(),
        );
        let c = c.clone();
        tokio::spawn(async move {
            let opened = async {
                let room = fence.room(scope.root.as_deref(), &paths);
                let (way, app) = way(&all, &c, scope.root, room, &paths.home).await?;
                let o = all.open(&id, way, &wish).await?;
                if !app.is_empty() {
                    o.go(&app).await?
                }
                Ok::<_, String>(())
            };
            if let Err(e) = opened.await {
                let _ = tx
                    .send(Event::Answer(
                        window,
                        json!({"screen-note":{"chat":id,"act":"open","text":e}}),
                    ))
                    .await;
            }
        });
        Ok(())
    }
}
/// What the user wants to see. Their own click is the yes to it.
async fn way(
    all: &eyes::Screens,
    c: &V,
    root: Option<PathBuf>,
    room: Option<fence::Room>,
    home: &Path,
) -> Result<(Way, String), String> {
    let size = Size::read(s(&c["size"])).unwrap_or_default();
    let at = || root.clone().unwrap_or(home.into());
    if let Some(line) = c["program"].as_str().filter(|t| !t.trim().is_empty()) {
        if let Some(why) = argonaut_screens::no_desktop() {
            return Err(why.into());
        }
        let (run, at) = (line.trim().to_owned(), at());
        let name = run.split_whitespace().next().unwrap_or_default();
        let name = name.rsplit('/').next().unwrap_or(name).to_owned();
        let make = move |door: &Path, env: &[(String, String)]| {
            let room = room.map(|r| r.with(door, false).with("/tmp/.X11-unix".as_ref(), false));
            eyes::command(&run, &at, room.as_ref(), env)
        };
        return Ok((Way::App(name, Box::new(make), size), String::new()));
    }
    if let Some(id) = c["device"].as_str().filter(|t| !t.is_empty()) {
        let found: Vec<Device> = all.devices().await;
        let d = found.iter().find(|d| d.id == id || d.name == id).cloned();
        let d =
            d.ok_or_else(|| format!("There is no such phone. Here are:\n{}", listed(&found)))?;
        return Ok((Way::Phone(d), s(&c["app"]).into()));
    }
    if c["serve"] == true || c["command"].is_string() {
        let root = root.clone().ok_or("Choose a project first")?;
        let line = s(&c["command"]).trim();
        let known = serve::ways(&root);
        let w = match line {
            "" => known
                .into_iter()
                .next()
                .ok_or("There is no dev server to be found in this project. Write its command")?,
            line => known
                .into_iter()
                .find(|w| w.command == line)
                .unwrap_or(serve::Way {
                    command: line.into(),
                    name: line.chars().take(30).collect(),
                    at: root,
                }),
        };
        let run = match w.command.is_empty() {
            true => None,
            false => Some(eyes::command(
                &w.command,
                &w.at,
                room.map(|r| r.reachable()).as_ref(),
                &[],
            )?),
        };
        return Ok((Way::Serve(w, run.map(Box::new), size), String::new()));
    }
    let to = argonaut_screens::address(s(&c["address"]), root.as_deref())?;
    Ok((Way::Page(to, size), String::new()))
}
async fn steps(
    all: &eyes::Screens,
    o: &Arc<Open>,
    c: &V,
    window: u64,
    at: At,
    root: Option<PathBuf>,
) -> Result<Option<V>, String> {
    let act = s(&c["act"]);
    o.touched();
    if act == "close" {
        all.close(&o.id).await;
        return Ok(None);
    }
    if act == "watch" {
        let n = |k: &str| c[k].as_u64().unwrap_or(0).clamp(200, 4000) as u32;
        o.watch(window, n("wide"), n("high")).await;
        return Ok(None);
    }
    let screen = o.screen()?;
    let wants = |k: &str| c[k] == true;
    match act {
        "key" => o.key(s(&c["key"])).await?,
        "text" => o.text(s(&c["text"])).await?,
        "go" => {
            let to = match o.kind {
                "page" => argonaut_screens::address(s(&c["address"]), root.as_deref())?,
                _ => s(&c["address"]).into(),
            };
            o.go(&to).await?
        }
        "back" => screen.page()?.step(-1).await?,
        "forward" => screen.page()?.step(1).await?,
        "reload" => screen.page()?.reload().await?,
        "size" => screen.size(size(c)?).await?,
        "dark" => screen.dark(wants("on")).await?,
        "button" => screen.phone()?.button(s(&c["button"])).await?,
        "letters" => screen.phone()?.letters(s(&c["letters"])).await?,
        "install" => {
            let app = screen.phone()?.install(Path::new(s(&c["path"]))).await?;
            o.go(&app).await?
        }
        "forget" => {
            let p = screen.page()?;
            p.forget().await?;
            p.reload().await?
        }
        "copy" => {
            let text = screen.page()?.taken().await?;
            return Ok(Some(json!({"screen-words":{"id":o.id,"text":text}})));
        }
        "under" => {
            let (area, name) = screen.under(at).await.unwrap_or_default();
            return Ok(Some(
                json!({"screen-under":{"id":o.id,"area":area,"name":name,"n":c["n"]}}),
            ));
        }
        "pick" => {
            let p = screen.pick(at).await?;
            let part = eyes::around(p.area, o.face.state().size);
            let shot = screen.shot(2., false, Some(part)).await?;
            let path = all.made(&shot.data, "element.jpg")?;
            let name = match p.text.trim() {
                "" => p.name.clone(),
                t => format!("{} {}", p.name, chats::first_words(t, 30)),
            };
            return Ok(Some(
                json!({"picked":{"id":o.id,"chat":o.chat(),"name":name,"text":pointed(o, &p),"path":path,"area":p.area}}),
            ));
        }
        "shot" => {
            let whole = wants("whole") && o.kind == "page";
            let shot = screen.shot(o.face.state().size.dots, whole, None).await?;
            let path = all.made(&shot.data, "screen.jpg")?;
            return Ok(Some(
                json!({"screen-shot":{"id":o.id,"path":path,"w":shot.w,"h":shot.h}}),
            ));
        }
        "matrix" => {
            let mut cells = vec![];
            for cell in o.cells().await? {
                let path = all.made(&cell.shot.data, "cell.jpg")?;
                cells.push(json!({"name":cell.name,"path":path,"w":cell.shot.w,"h":cell.shot.h}))
            }
            return Ok(Some(json!({"screen-cells":{"id":o.id,"cells":cells}})));
        }
        "record" => all.record(o).await?,
        "stop" => {
            let f = all.stop(o).await?;
            return Ok(Some(
                json!({"screen-film":{"id":o.id,"steps":f.count(),"words":f.words(),"seconds":f.seconds,"video":f.video}}),
            ));
        }
        "replay" => {
            let n = all.again(o).await?;
            return Ok(Some(
                json!({"screen-note":{"id":o.id,"act":"replay","text":format!("All {n} steps were done again"),"good":true}}),
            ));
        }
        "apps" => {
            let rows = screen.phone()?.apps().await?;
            let rows: Vec<V> = rows
                .into_iter()
                .map(|(id, name)| json!({"id":id,"name":name}))
                .collect();
            return Ok(Some(json!({"screen-apps":{"id":o.id,"rows":rows}})));
        }
        _ => return Err("Unknown or invalid command".into()),
    }
    Ok(None)
}
fn size(c: &V) -> Result<Size, String> {
    if let Ok(whole) = serde_json::from_value::<Size>(c["size"].clone()) {
        return Ok(whole);
    }
    Size::read(s(&c["size"]))
        .ok_or_else(|| "a size is phone, tablet, computer, or like 1024x768".into())
}
