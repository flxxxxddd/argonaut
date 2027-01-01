mod common;
use argonaut_engine::{list, s, storage::*};
use common::server::*;
use serde_json::json;

#[test]
fn doctor_reads_only_and_hides_what_a_server_says() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    h.send(json!({"do":"doctor"}));
    let d = h.wait("doctor");
    let state = |name: &str| {
        s(&list(&d["rows"]).iter().find(|r| r["name"] == name).unwrap()["state"]).to_owned()
    };
    assert_eq!(state("bash"), "ok");
    let gone = if cfg!(target_os = "macos") {
        "git"
    } else {
        "grim"
    };
    assert_eq!(state(gone), "missing");
    assert!(server.rx.try_recv().is_err());
    assert_eq!(d["done"], true);
    // A closed port next: the answer is a state, not the address or the key.
    let path = server.root.path().join("cfg/argonaut/config.json");
    drop(h);
    let mut cfg = read(&path).unwrap();
    cfg["providers"][0]["url"] = json!("http://127.0.0.1:1/private-path");
    store(&path, &cfg).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"doctor","network":true}));
    assert_eq!(h.wait("doctor")["done"], false);
    let d = h.wait("doctor");
    assert_eq!(d["rows"][0]["state"], "unreachable");
    assert!(!d.to_string().contains("private-path"));
}
#[test]
fn handoff_is_reviewed_text_and_nothing_else() {
    let server = Server::new("anthropic");
    let path = server.root.path().join("state/argonaut/chats/aa.json");
    let tool = |id: &str, cmd: &str, state: &str, code| json!({"type":"tool","id":id,"call":id,"step":0,"command":cmd,"state":state,"code":code,"output":"raw-secret-output","told":"x"});
    store(&path, &json!({"id":"aa","title":"port","named":true,"model":"a/claude-opus-5-6","updated":1,"messages":[
        {"id":"u1","role":"user","text":"make it faster"},
        {"id":"a1","role":"assistant","took":1,"parts":[tool("d1","cargo test","done",json!(0)),tool("d2","cargo bench","done",json!(1)),tool("d3","rm -rf x","refused",json!(null)),{"type":"thinking","text":"private thought"},{"type":"text","step":1,"text":"half done"}]},
        {"id":"u2","role":"user","text":"never touch x"}]})).unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.send(json!({"do":"handoff","chat":"aa"}));
    let d = h.wait("handoff");
    let text = s(&d["text"]);
    for part in [
        "make it faster",
        "never touch x",
        "`rm -rf x`",
        "cargo bench",
        "half done",
        "message u1",
    ] {
        assert!(text.contains(part), "{part}")
    }
    for hidden in ["private thought", "raw-secret-output"] {
        assert!(!text.contains(hidden))
    }
    h.send(json!({"do":"handoff-create","chat":"aa","text":format!("{text}\nedited"),"model":"a/claude-opus-5-6"}));
    let new = h.wait("dialog");
    assert_eq!(new["trusted"], false);
    assert!(list(&new["messages"]).is_empty());
    assert!(server.rx.try_recv().is_err());
    drop(h);
    let mut h = server.hub();
    for (n, q) in ["go", "more"].iter().enumerate() {
        server.json(answer("yes"));
        h.send(json!({"do":"send","chat":new["id"],"text":q}));
        h.wait("message");
        let body = server.sent();
        assert_eq!(
            body.to_string().matches("approved by the user").count(),
            1,
            "{n}"
        );
        assert!(body.to_string().contains("edited"));
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
#[test]
fn suggestions_are_looked_up_here_and_a_new_chat_begins_in_its_project() {
    let server = Server::new("anthropic");
    let home = server.root.path().join("app");
    std::fs::create_dir(&home).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"ideas"}));
    let all = h.wait("ideas");
    assert_eq!(list(&all).len(), 6, "{all}");
    for i in list(&all) {
        assert!(
            !s(&i["title"]).is_empty() && !s(&i["text"]).is_empty(),
            "{i}"
        );
        assert!(s(&i["title"]).chars().count() <= 34, "{i}");
    }
    // no model was asked
    assert!(server.rx.try_recv().is_err());
    h.send(json!({"do":"ideas","used":"slow"}));
    server.json(answer("hello"));
    h.send(json!({"do":"send","chat":"","text":"hi","project":home}));
    assert_eq!(h.wait("dialog")["project"], json!(home));
    h.send(json!({"do":"send","chat":"","text":"hi","project":"/no/such/place"}));
    assert_eq!(h.wait("back")["text"], "hi");
    let used = read(server.root.path().join("state/argonaut/ideas.json")).unwrap();
    assert_eq!(used["slow"]["n"], 1);
}
