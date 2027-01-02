//! The agent and a window use one page together. With a real browser; where there is none these say so and pass.
mod common;
use argonaut_engine::{list, s};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

const PAGE: &str = r#"<!doctype html><title>Shop</title><body style="margin:0;font:16px sans-serif">
<h1>Shop</h1><label>Name <input id=n></label><button onclick="o.textContent='Hello '+n.value">Greet</button>
<button onclick="null.x">Broken</button><p id=o>nobody</p></body>"#;

struct Stand {
    server: Server,
    here: PathBuf,
}
fn there() -> bool {
    let found = !argonaut_screens::browser::all("/none".as_ref()).is_empty();
    if !found {
        eprintln!("there is no browser here, so nothing was tested")
    }
    found
}
fn call(args: V) -> V {
    named("screen", args)
}
fn named(name: &str, args: V) -> V {
    json!({"content":[{"type":"tool_use","id":format!("c{}", argonaut_engine::token()),"name":name,"input":args}],"stop_reason":"tool_use"})
}
impl Stand {
    fn new() -> (Self, Hub) {
        let server = Server::new("anthropic");
        let here = server.root.path().canonicalize().unwrap().join("here");
        fs::create_dir_all(&here).unwrap();
        fs::write(here.join("index.html"), PAGE).unwrap();
        let path = std::env::var("PATH").unwrap();
        let engine = Command::new(env!("CARGO_BIN_EXE_argonaut-engine"));
        let mut h = Hub::with(engine, server.root.path(), &[("PATH", &path)]);
        h.wait("draft");
        h.send(json!({"do":"hello","deltas":false,"tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":here}));
        h.wait("project");
        (Self { server, here }, h)
    }
    fn say(&self, h: &mut Hub, mode: &str) {
        h.send(json!({"do":"send","chat":"aa","text":"hi","mode":mode}));
        h.wait("dialog");
    }
    /// What the last call has given, as the model got it: the words, and how many pictures.
    fn told(&self) -> (String, usize) {
        let body = self.server.sent();
        let last = list(&body["messages"]).last().unwrap().clone();
        if let Some(text) = last["content"].as_str() {
            return (text.into(), 0);
        }
        let parts = list(&last["content"]);
        let pictures = parts.iter().filter(|p| p["type"] == "image").count();
        let text = parts.iter().find(|p| p["type"] == "tool_result");
        let text = text.map_or(s(&parts[0]["text"]), |p| s(&p["content"]));
        (text.to_owned(), pictures)
    }
}
fn over(h: &Hub) -> V {
    loop {
        let m = h.wait_long("message", 60)["message"].clone();
        if !m["took"].is_null() {
            return m;
        }
    }
}

#[test]
fn the_agent_uses_its_page_and_looks_at_its_work() {
    if !there() {
        return;
    }
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    for c in [
        call(json!({"action":"open","serve":true,"size":"800x600"})),
        call(json!({"action":"type","ref":"e1","text":"Ann"})),
        call(json!({"action":"tap","ref":"e2"})),
        call(json!({"action":"tap","ref":"e3"})),
        named(
            "write_file",
            json!({"path":"index.html","content":PAGE.replace("Shop", "Market").replace("margin:0", "margin:0;background:#123"),"why":"w"}),
        ),
        answer("Done."),
        call(json!({"action":"look"})),
        call(json!({"action":"tap","ref":"e99"})),
        answer("It is right."),
    ] {
        t.server.json(c)
    }
    t.say(&mut h, "agent");
    t.server.sent();
    let (open, pictures) = t.told();
    assert!(open.contains("Shop") && open.contains("e2"), "{open}");
    assert_eq!(pictures, 1);
    let (typed, pictures) = t.told();
    assert!(typed.contains("Ann"), "{typed}");
    assert_eq!(pictures, 0);
    let (greeted, _) = t.told();
    assert!(greeted.contains("Hello Ann"), "{greeted}");
    let (broken, _) = t.told();
    assert!(
        broken.contains("new errors") && broken.contains("TypeError"),
        "{broken}"
    );
    assert!(t.told().0.contains("Written"));
    // nobody has looked at what was written
    assert!(t.told().0.contains("have not looked"));
    let (now, pictures) = t.told();
    assert!(now.contains("Market") && !now.contains("Hello"), "{now}");
    assert_eq!(pictures, 1);
    let (gone, _) = t.told();
    assert!(gone.contains("Look again"), "{gone}");
    let m = over(&h);
    assert_eq!(m["error"], V::Null);
    assert_eq!(m["looks"], json!([5]));
    let seen = &m["seen"];
    assert!(seen["part"].as_f64().unwrap() > 0.5, "{seen}");
    for k in ["before", "after"] {
        assert!(PathBuf::from(s(&seen[k])).is_file())
    }
    let parts: Vec<&V> = list(&m["parts"])
        .iter()
        .filter(|p| p["name"] == "screen")
        .collect();
    assert_eq!(parts[1]["command"], "type \"Ann\" into textbox Name");
    assert_eq!(parts[0]["screen"], parts[1]["screen"]);
    assert!(PathBuf::from(s(&parts[0]["shots"][0]["path"])).is_file());

    // the next question: the pictures have gone, and it is said what is open
    t.server.json(answer("ok"));
    t.say(&mut h, "agent");
    let body = t.server.sent();
    assert!(!body.to_string().contains("\"image\""));
    assert!(body.to_string().contains("open beside the chat"));
    over(&h);

    // a chat that goes takes its screens and its pictures along
    let id = s(&parts[0]["screen"]).to_owned();
    h.send(json!({"do":"delete","chat":"aa"}));
    loop {
        let v = h.wait_long("screen", 20);
        if v["gone"] == true {
            assert_eq!(v["id"], json!(id));
            break;
        }
    }
    // the screen ends by itself, the pictures go with the chat
    let old = PathBuf::from(s(&seen["before"]));
    let until = Instant::now() + Duration::from_secs(10);
    while old.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(!old.exists());
}

#[test]
fn a_window_has_its_hands_in_it() {
    if !there() {
        return;
    }
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"screens","chat":"aa"}));
    let all = h.wait("screens");
    assert_eq!(all["open"], json!([]));
    assert_eq!(all["can"]["ways"][0]["name"], "index.html");
    h.send(json!({"do":"screen","act":"open","chat":"","draft":"d1","project":t.here,"address":"index.html","size":"phone"}));
    let scene = loop {
        let v = h.wait_long("screen", 40);
        if v["title"] == "Shop" && v["loading"] == false {
            break v;
        }
    };
    assert_eq!(
        (&scene["chat"], &scene["size"]["w"]),
        (&json!("d1"), &json!(390))
    );
    let id = s(&scene["id"]).to_owned();
    let act = |h: &mut Hub, mut c: V| {
        c["do"] = json!("screen");
        c["id"] = json!(id);
        h.send(c)
    };
    act(&mut h, json!({"act":"watch","wide":400,"high":800}));
    let frame = h.wait("frame");
    assert!(s(&frame["data"]).len() > 1000);
    act(&mut h, json!({"act":"seen"}));
    act(&mut h, json!({"act":"under","x":60,"y":40,"n":7}));
    let under = h.wait("screen-under");
    assert_eq!(under["n"], 7);
    act(&mut h, json!({"act":"pick","x":60,"y":40}));
    let picked = h.wait("picked");
    assert!(s(&picked["text"]).contains("Shop"), "{picked}");
    assert!(PathBuf::from(s(&picked["path"])).is_file());
    act(&mut h, json!({"act":"record"}));
    while h.wait("screen")["film"] != true {}
    for c in [
        json!({"act":"touch","touch":"down","x":130,"y":92,"count":1}),
        json!({"act":"touch","touch":"up","x":130,"y":92,"count":1}),
        json!({"act":"text","text":"Bo"}),
        json!({"act":"text","text":"b"}),
        json!({"act":"key","key":"tab"}),
        json!({"act":"key","key":"enter"}),
        json!({"act":"stop"}),
    ] {
        act(&mut h, c)
    }
    let film = h.wait("screen-film");
    assert!(s(&film["words"]).contains("type \"Bob\""), "{film}");
    assert!(s(&film["words"]).contains("tap textbox"), "{film}");
    act(&mut h, json!({"act":"replay"}));
    let note = h.wait_long("screen-note", 30);
    assert_eq!(note["good"], true, "{note}");

    // what was pointed at goes along with the question, and the screen with its chat
    t.server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"","draft":"d1","text":"hi","files":[picked["path"]],"pointed":[{"name":picked["name"],"text":picked["text"]}],"project":t.here,"mode":"agent"}));
    let chat = loop {
        let v = h.wait("screen");
        if v["chat"] != "d1" {
            break s(&v["chat"]).to_owned();
        }
    };
    let body = t.server.sent().to_string();
    assert!(body.contains("The user points at this") && body.contains("\"image\""));
    assert!(body.contains("open beside the chat"));
    h.send(json!({"do":"screens","chat":chat}));
    assert_eq!(list(&h.wait("screens")["open"]).len(), 1);
    act(&mut h, json!({"act":"close"}));
    while h.wait("screen")["gone"] != true {}
    act(&mut h, json!({"act":"reload"}));
    h.wait("screen-gone");
}

#[test]
fn what_is_not_of_the_project_is_asked_for() {
    if !there() {
        return;
    }
    let (t, mut h) = Stand::new();
    fs::write(t.server.root.path().join("secret.html"), "secret").unwrap();
    let far = "http://somewhere.invalid/a";
    for c in [
        call(json!({"action":"open","address":far})),
        call(json!({"action":"open","address":far})),
        call(json!({"action":"open","address":"http://somewhere.invalid/b"})),
        call(json!({"action":"open","address":t.server.root.path().join("secret.html")})),
        answer("ok"),
    ] {
        t.server.json(c)
    }
    // a trusted chat as well: it trusts commands, not strangers
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    t.say(&mut h, "agent");
    let p = ask(&h);
    assert_eq!(
        (&p["host"], &p["plain"]),
        (&json!("somewhere.invalid"), &V::Null)
    );
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":false}));
    let p = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    // the second time it is not asked for, and the file outside is
    let p = ask(&h);
    assert!(s(&p["host"]).ends_with("secret.html"), "{p}");
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":false}));
    over(&h);
    t.server.sent();
    assert!(t.told().0.contains("refused"));
    let (gone, _) = t.told();
    assert!(gone.contains("somewhere.invalid"), "{gone}");

    // ask mode looks, and does nothing
    t.server.json(call(json!({"action":"open","serve":true})));
    t.server.json(answer("ok"));
    t.say(&mut h, "ask");
    over(&h);
    while let Ok(body) = t.server.rx.try_recv() {
        let text = body.to_string();
        assert!(text.contains("\"screen\""));
        if text.contains("in ask mode a screen can be looked at") {
            return;
        }
    }
    panic!("it was not refused")
}

#[test]
fn a_model_without_eyes_goes_on_with_words() {
    if !there() {
        return;
    }
    let (t, mut h) = Stand::new();
    t.server.json(call(json!({"action":"open","serve":true})));
    t.server
        .tx
        .send((
            400,
            "application/json".into(),
            json!({"error":{"message":"this model does not support image input"}}).to_string(),
        ))
        .unwrap();
    t.server.json(call(json!({"action":"look"})));
    t.server.json(answer("ok"));
    t.say(&mut h, "agent");
    t.server.sent();
    assert_eq!(t.told().1, 1);
    let (_, none) = t.told();
    assert_eq!(none, 0);
    let (text, none) = t.told();
    assert!(none == 0 && text.contains("takes no pictures"), "{text}");
    assert_eq!(over(&h)["error"], V::Null);
}

/// A place where nobody listens right now.
fn port() -> u16 {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    l.local_addr().unwrap().port()
}
#[test]
fn a_server_runs_behind_the_fence_and_goes_with_its_page() {
    if !there() || argonaut_platform::which("python3").is_none() {
        return;
    }
    let (t, mut h) = Stand::new();
    let port = port();
    // it writes beside the project as well, which it can not behind the fence
    let out = t.server.root.path().join("outside");
    // `python3 -m http.server` asks the network for its own name first, which takes long on some computers
    let server = format!(
        "import http.server as h, socketserver as s\n\
         s.ThreadingTCPServer.allow_reuse_address = s.ThreadingTCPServer.daemon_threads = True\n\
         at = s.ThreadingTCPServer(('127.0.0.1', {port}), h.SimpleHTTPRequestHandler)\n\
         print('http://127.0.0.1:{port}/')\n\
         at.serve_forever()\n"
    );
    fs::write(t.here.join("serve.py"), server).unwrap();
    let line = format!(
        "sh -c 'echo no > {}; echo yes > inside; exec python3 -u serve.py'",
        out.display()
    );
    let fenced = argonaut_engine::fence::missing().is_none();
    for c in [
        call(json!({"action":"open","command":line,"size":"800x600"})),
        call(json!({"action":"logs"})),
        answer("ok"),
    ] {
        t.server.json(c)
    }
    t.say(&mut h, "agent");
    let p = ask(&h);
    assert_eq!(
        p["serves"],
        json!(fenced)
            .as_bool()
            .filter(|b| *b)
            .map_or(V::Null, V::Bool),
        "{p}"
    );
    h.send(json!({"do":"allow","chat":"aa","step":p["id"],"allow":true}));
    t.server.sent();
    let (open, _) = t.told();
    assert!(open.contains("Shop"), "{open}");
    let (logs, _) = t.told();
    assert!(logs.contains("GET /"), "{logs}");
    let m = over(&h);
    assert_eq!(m["error"], V::Null);
    assert!(t.here.join("inside").exists());
    assert_eq!(out.exists(), !fenced);
    let id = m["parts"][0]["screen"].clone();
    let up = || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
    assert!(up());
    h.send(json!({"do":"screen","act":"close","id":id}));
    while h.wait("screen")["gone"] != true {}
    let t = std::time::Instant::now();
    while up() {
        assert!(
            t.elapsed().as_secs() < 10,
            "the server goes on without its page"
        );
        std::thread::sleep(std::time::Duration::from_millis(50))
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_is_seen_on_a_hidden_screen() {
    // it is built with the crate that it belongs to
    let engine = PathBuf::from(env!("CARGO_BIN_EXE_argonaut-engine"));
    let window = engine.with_file_name("argonaut-test-window");
    if argonaut_screens::no_desktop().is_some() || !window.exists() {
        eprintln!("there is no hidden screen here, so nothing was tested");
        return;
    }
    let (t, mut h) = Stand::new();
    // behind the fence it has what lies in its project
    fs::copy(&window, t.here.join("window")).unwrap();
    for c in [
        call(json!({"action":"open","program":"./window"})),
        call(json!({"action":"tap","x":400,"y":300})),
        answer("ok"),
    ] {
        t.server.json(c)
    }
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    t.say(&mut h, "agent");
    t.server.sent();
    let (open, pictures) = t.told();
    assert!(open.contains("A test") && pictures == 1, "{open}");
    t.told();
    let m = over(&h);
    assert_eq!(m["error"], V::Null);
    let parts = list(&m["parts"]);
    assert_eq!(
        (&parts[0]["code"], &parts[1]["code"]),
        (&json!(0), &json!(0))
    );
}
