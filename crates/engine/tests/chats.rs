mod common;
use argonaut_engine::{chats::printed, storage::*};
use common::Hub;
use serde_json::{Value, json};
use std::fs;
#[test]
fn reopen() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let path = root.join("state/argonaut/chats/aa.json");
    private(path.parent().unwrap()).unwrap();
    let raw = include_bytes!("fixtures/chat.json");
    fs::write(&path, raw).unwrap();
    let mut hub = Hub::start(root);
    assert_eq!(hub.wait("chats")[0]["count"], 1);
    assert_eq!(hub.wait("draft")["text"], "");
    assert_eq!(fs::read(&path).unwrap(), raw);
    hub.send(json!({"do":"open","chat":"aa"}));
    let dialog = hub.wait("dialog");
    assert_eq!(
        dialog["messages"][0]["context"],
        json!([{"name":"clipboard"}])
    );
    let step = &dialog["messages"][1]["parts"][1];
    assert_eq!(step["lazy"], true);
    assert!(step.get("output").is_none());
    assert_eq!(step["command"], "echo test");
    hub.send(json!({"do":"tool-detail","chat":"aa","message":"cc","step":"dd"}));
    let detail = hub.wait("detail");
    assert_eq!(detail["part"]["output"], "test");
    assert!(detail["part"].get("told").is_none());
    hub.send(json!({"do":"find","q":"HELLO проверка"}));
    assert_eq!(hub.wait("found")["hits"][0]["id"], "aa");
    hub.send(json!({"do":"seek","chat":"aa","q":"TES"}));
    let sought = hub.wait("sought");
    assert_eq!(sought["steps"], json!([{"step":"dd","n":1}]));
    hub.send(json!({"do":"trust","chat":"aa","on":true}));
    assert_eq!(hub.wait("trusted")["on"], true);
    hub.send(json!({"do":"rename","chat":"aa","title":"  renamed "}));
    hub.send(json!({"do":"draft","text":"unsent","files":["/fake"]}));
    hub.send(json!({"do":"pin","chat":"aa","on":true}));
    hub.wait("chats");
    hub.wait("chats");
    drop(hub);
    let disk = read(&path).unwrap();
    assert_eq!(
        disk["messages"],
        serde_json::from_slice::<Value>(raw).unwrap()["messages"]
    );
    assert_eq!(disk["title"], "renamed");
    assert_eq!(disk["pinned"], true);
    assert!(disk.get("trusted").is_none());
    assert!(disk.get("extra").is_some());
    let mut hub = Hub::start(root);
    assert_eq!(hub.wait("draft")["text"], "unsent");
    hub.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(hub.wait("dialog")["trusted"], true);
    hub.send(json!({"do":"delete","chat":"aa"}));
    assert_eq!(hub.wait("chats"), json!([]));
    assert!(!path.exists());
    assert!(!root.join("run/argonaut/trust/test-1/aa").exists())
}
#[test]
fn interrupted() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let state = root.join("state/argonaut");
    let path = state.join("chats/aa.json");
    let mut c: Value = serde_json::from_slice(include_bytes!("fixtures/chat.json")).unwrap();
    c["messages"][1] = json!({"role":"assistant","id":"cc","queued":[{"text":"next"}],"wait":"waiting","parts":[{"type":"tool","state":"ask","id":"ee"},{"type":"tool","state":"running","id":"dd"},{"type":"tool","state":"running","id":"ff"}]});
    store(&path, &c).unwrap();
    store(&state.join("runs/dd.code"), &json!(3)).unwrap();
    fs::write(state.join("runs/dd"), "first").unwrap();
    let hub = Hub::start(root);
    hub.wait("chats");
    let m = &read(&path).unwrap()["messages"][1];
    assert_eq!(m["unsent"][0]["text"], "next");
    assert_eq!(m["cut"], true);
    assert!(m.get("wait").is_none());
    assert_eq!(m["parts"][0]["state"], "stopped");
    assert_eq!(m["parts"][1]["code"], 3);
    assert_eq!(m["parts"][1]["output"], "first");
    assert_eq!(m["parts"][2]["state"], "stopped");
    drop(hub);
    let before = fs::read(&path).unwrap();
    let hub = Hub::start(root);
    hub.wait("draft");
    assert_eq!(before, fs::read(&path).unwrap())
}
#[test]
fn long_output() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("output");
    fs::write(
        &p,
        format!("{}middle{}", "A".repeat(16000), "B".repeat(8000)),
    )
    .unwrap();
    let text = printed(&p).unwrap();
    assert!(text.starts_with(&"A".repeat(16000)));
    assert!(text.ends_with(&"B".repeat(8000)));
    assert!(text.contains("24006 bytes"))
}
#[test]
fn recovered_platform_output_is_private() {
    let t = tempfile::tempdir().unwrap();
    let state = t.path().join("state/argonaut");
    let chat = state.join("chats/aa.json");
    store(&chat,&json!({"id":"aa","messages":[{"id":"bb","role":"assistant","parts":[{"type":"tool","id":"cc","state":"running","args":{"service":"apps"}}]}]})).unwrap();
    store(
        &state.join("runs/cc"),
        &json!({"token":"sk-fixture","name":"ok"}),
    )
    .unwrap();
    store(&state.join("runs/cc.code"), &json!(0)).unwrap();
    let h = Hub::start(t.path());
    h.wait("draft");
    let content = fs::read_to_string(chat).unwrap();
    assert!(!content.contains("sk-fixture"));
    assert!(content.contains("(hidden)"));
}
#[test]
fn long_chat_search_and_preview() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("state/argonaut/chats/aa.json");
    let mut parts = vec![];
    for i in 0..125 {
        parts.push(json!({"type":"tool","id":format!("step{i}"),"state":"done","command":"fixture","output":"hidden-token".repeat(1500),"code":0}));
        parts.push(json!({"type":"text","text":format!("строка {i}")}))
    }
    store(&path,&json!({"id":"aa","title":"Unicode","messages":[{"id":"bb","role":"assistant","took":1,"parts":parts}]})).unwrap();
    assert!(fs::metadata(&path).unwrap().len() > 2_000_000);
    let mut h = Hub::start(t.path());
    h.wait("draft");
    h.send(json!({"do":"find","q":"hidden-token"}));
    assert_eq!(h.wait("found")["hits"], json!([]));
    for i in 0..125 {
        h.send(json!({"do":"find","q":format!("СТРОКА {i}")}))
    }
    for _ in 0..125 {
        let found = h.wait("found");
        if found["q"] == "СТРОКА 124" {
            assert_eq!(found["hits"][0]["id"], "aa");
            h.send(json!({"do":"open","chat":"aa"}));
            let view = h.wait("dialog");
            assert_eq!(view["messages"][0]["parts"].as_array().unwrap().len(), 250);
            assert!(view.to_string().len() < 50000);
            return;
        }
    }
    panic!("last search result missing")
}
