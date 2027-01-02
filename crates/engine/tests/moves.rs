//! The project goes along with the work, and the switch that turns all questions off.
mod common;
use argonaut_engine::{list, s, storage::read};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, path::PathBuf};

struct Stand {
    server: Server,
    here: PathBuf,
    other: PathBuf,
}
fn call(name: &str, args: V) -> V {
    json!({"content":[{"type":"tool_use","id":format!("c{}", argonaut_engine::token()),"name":name,"input":args}],"stop_reason":"tool_use"})
}
impl Stand {
    fn new() -> (Self, Hub) {
        let server = Server::new("anthropic");
        let root = server.root.path().canonicalize().unwrap();
        let (here, other) = (root.join("here"), root.join("work/other"));
        fs::create_dir_all(&here).unwrap();
        fs::create_dir_all(other.join("src")).unwrap();
        fs::write(other.join("Cargo.toml"), "").unwrap();
        fs::write(other.join("src/a.txt"), "one\n").unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","deltas":false,"tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":here}));
        h.wait("project");
        let me = Self {
            server,
            here,
            other,
        };
        (me, h)
    }
    fn say(&self, h: &mut Hub) {
        h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
        h.wait("dialog");
    }
    fn project(&self) -> V {
        let at = self.server.root.path().join("state/argonaut/chats/aa.json");
        read(at).unwrap()["project"].clone()
    }
    fn told(&self) -> String {
        let body = self.server.sent();
        let last = list(&body["messages"]).last().unwrap();
        s(&last["content"][0]["content"]).to_owned()
    }
    fn write(&self) -> V {
        let name = format!("src/{}.txt", argonaut_engine::token());
        call(
            "write_file",
            json!({"path":self.other.join(name),"content":"x","why":"w"}),
        )
    }
}
/// The settings may be told once more in between.
fn set(h: &mut Hub, what: V) {
    let (key, value) = what.as_object().unwrap().iter().next().unwrap();
    let mut c = what.clone();
    c["do"] = json!("access");
    h.send(c);
    while h.wait("config")["agent"][key] != *value {}
}
fn over(h: &Hub) -> V {
    loop {
        let m = h.wait("message")["message"].clone();
        if !m["took"].is_null() {
            return m;
        }
    }
}

#[test]
fn a_click_on_a_step_takes_the_project_along() {
    let (t, mut h) = Stand::new();
    t.server.json(t.write());
    t.server
        .json(call("read_file", json!({"path":"src/a.txt"})));
    t.server.json(answer("ok"));
    t.say(&mut h);
    let part = ask(&h);
    assert_eq!(
        part["elsewhere"],
        json!(t.other),
        "the project of that file"
    );
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"follow":true}));
    let moved = h.wait("project");
    assert_eq!(
        (&moved["root"], &moved["moved"]),
        (&json!(t.other), &json!(true))
    );
    let m = over(&h);
    assert_eq!(m["parts"][0]["moved"], json!(t.other));
    // the next one is inside of it, and nobody asks
    assert_eq!(m["parts"][1]["state"], "done");
    t.server.sent();
    assert!(t.told().contains("The project of this chat is"));
    assert!(t.told().contains("one"));
    assert_eq!(t.project(), json!(t.other));
}
#[test]
fn a_yes_alone_leaves_it_where_it_is() {
    let (t, mut h) = Stand::new();
    t.server.json(t.write());
    t.server.json(answer("ok"));
    t.say(&mut h);
    let part = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    let m = over(&h);
    assert_eq!(
        (&m["parts"][0]["state"], &m["parts"][0]["moved"]),
        (&json!("done"), &V::Null)
    );
    assert_eq!(t.project(), json!(t.here));
    t.server.sent();
    assert!(!t.told().contains("argonaut"));
}
#[test]
fn the_agent_asks_for_it_also_when_the_chat_is_trusted() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    for (yes, to) in [(false, &t.here), (true, &t.other)] {
        t.server
            .json(call("work_in", json!({"path":t.other.join("src")})));
        t.server.json(answer("ok"));
        t.say(&mut h);
        let part = ask(&h);
        assert_eq!(part["plain"], V::Null);
        h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":yes}));
        let m = over(&h);
        assert_eq!(m["parts"][0]["state"], if yes { "done" } else { "refused" });
        assert_eq!(t.project(), json!(to));
        let sent = t.server.sent();
        assert!(list(&sent["tools"]).iter().any(|d| d["name"] == "work_in"));
        t.server.sent();
    }
    // what is none is none, and what it has needs no question
    for (path, told) in [
        ("~/nowhere", "no folder"),
        ("~", "not a"),
        ("src", "already"),
    ] {
        t.server.json(call("work_in", json!({"path":path})));
        t.server.json(answer("ok"));
        t.say(&mut h);
        over(&h);
        t.server.sent();
        let got = t.told();
        assert!(got.contains(told) || path == "~", "{path}: {got}");
    }
    assert_eq!(t.project(), json!(t.other));
}
#[test]
fn it_goes_by_itself_or_not_at_all() {
    let (t, mut h) = Stand::new();
    set(&mut h, json!({"follow":"auto"}));
    t.server.json(t.write());
    t.server.json(answer("ok"));
    t.say(&mut h);
    let part = ask(&h);
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    over(&h);
    assert_eq!(t.project(), json!(t.other), "after a yes for the step");
    t.server.sent();
    t.server.sent();

    set(&mut h, json!({"follow":"off"}));
    h.send(json!({"do":"project","chat":"aa","path":t.here}));
    h.wait("project");
    t.server.json(t.write());
    t.server.json(answer("ok"));
    t.say(&mut h);
    let part = ask(&h);
    assert_eq!(part["elsewhere"], V::Null);
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"follow":true}));
    over(&h);
    assert_eq!(t.project(), json!(t.here));
    let sent = t.server.sent();
    assert!(!list(&sent["tools"]).iter().any(|d| d["name"] == "work_in"));
}
#[test]
fn nobody_is_asked_when_the_questions_are_off() {
    let (t, mut h) = Stand::new();
    // one waits already: it goes on with the switch
    t.server.json(t.write());
    t.server.json(answer("ok"));
    t.say(&mut h);
    ask(&h);
    h.send(json!({"do":"access","skip":true}));
    over(&h);
    assert_eq!(fs::read_dir(t.other.join("src")).unwrap().count(), 2);
    t.server.sent();
    t.server.sent();

    fs::write(t.here.join(".env"), "KEY=x").unwrap();
    let bin = t.server.root.path().join("bin");
    for tool in ["bash", "sh", "timeout"] {
        common::link(&bin, tool)
    }
    h.send(json!({"do":"project","chat":"aa","path":t.here}));
    t.server.json(call("read_file", json!({"path":".env"})));
    t.server.json(call(
        "run_command",
        json!({"command":format!("cd {} && echo hi > c.txt", t.other.display()),"why":"w","outside":true}),
    ));
    t.server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
    let m = loop {
        let v = h.next();
        assert!(!v.to_string().contains(r#""state":"ask""#), "{v}");
        if !v["message"]["message"]["took"].is_null() {
            break v["message"]["message"].clone();
        }
    };
    assert_eq!(m["parts"][1]["code"], 0);
    assert!(t.other.join("c.txt").exists());
    assert_eq!(t.project(), json!(t.other), "and the project goes along");
    let sent = t.server.sent();
    assert!(s(&sent["system"]).contains("turned the questions off"));
    // reading only stays reading only
    t.server.sent();
    t.server.sent();
    t.server.json(t.write());
    t.server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"ask"}));
    assert_eq!(over(&h)["parts"][0]["state"], "refused");
    // and it ends with a click
    set(&mut h, json!({"skip":false}));
}
