mod common;
use argonaut_engine::{list, s};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::time::Duration;

fn real(server: &Server) {
    // The fake bash of other tests writes calls down; here the real one runs.
    let bash = server.root.path().join("bin/bash");
    let _ = std::fs::remove_file(&bash);
    for tool in ["bash", "sleep", "cat"] {
        let at = server.root.path().join("bin").join(tool);
        let _ = std::fs::remove_file(&at);
        std::os::unix::fs::symlink(format!("/usr/bin/{tool}"), at).unwrap()
    }
}
fn begin(command: &str) -> (Server, Hub, V) {
    let server = Server::new("anthropic");
    real(&server);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    server.json(json!({"content":[{"type":"tool_use","id":"c1","name":"run_command","input":{"command":command,"why":"w"}}],"stop_reason":"tool_use"}));
    h.send(json!({"do":"send","chat":"aa","text":"hi"}));
    let part = ask(&h);
    server.sent();
    (server, h, part)
}
fn screen(v: &V) -> String {
    list(&v["lines"])
        .iter()
        .map(|l| list(l).iter().map(|r| s(&r["t"])).collect::<String>() + "\n")
        .collect()
}
fn until(h: &Hub, word: &str) -> V {
    loop {
        let v = h.wait("terminal");
        if screen(&v).contains(word) {
            return v;
        }
    }
}
#[test]
fn a_chosen_command_gets_a_real_terminal() {
    let (server, mut h, part) = begin(
        r#"test -t 0 && echo tty; read -r a; echo "got $a"; read -rs b; echo "len ${#b}"; trap 'echo int; exit 7' INT; echo ready; while :; do sleep 0.1; done"#,
    );
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    until(&h, "tty");
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"abc\r"}));
    until(&h, "got abc");
    // What is typed without an echo stays between the user and the command.
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"hidden-words\r"}));
    until(&h, "ready");
    h.send(json!({"do":"terminal-size","step":part["id"],"cols":40,"rows":10}));
    assert_eq!(h.wait("terminal")["cols"], 40);
    // A window that opens later gets the same screen, and nothing runs twice.
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    assert!(screen(&h.wait("terminal")).contains("len 12"));
    server.json(answer("ok"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"\u{3}"}));
    let body = server.sent().to_string();
    assert!(body.contains("exit code 7") && body.contains("got abc") && body.contains("int"));
    assert!(!body.contains("hidden-words"));
    h.wait("message");
    let stored =
        std::fs::read_to_string(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    assert!(!stored.contains("hidden-words"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"x"}));
    h.wait("note");
}
#[test]
fn a_long_build_keeps_one_page_live_and_only_a_redacted_excerpt_after_eof() {
    let (server, mut h, part) = begin(
        r#"printf 'head-%s\ntoken=%s%s\n' marker private -value; for ((i=0;i<8000;i++)); do printf 'building object %06d done\n' "$i"; done; printf 'tail-%s\n' marker; read -r line || printf 'at-%s\n' eof"#,
    );
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    let last = until(&h, "tail-marker");
    assert!(last["first"].as_u64().unwrap() > 0);
    assert_eq!(
        last["bottom"].as_u64().unwrap() - last["first"].as_u64().unwrap(),
        5000
    );
    assert_eq!(last["top"], last["bottom"]);
    assert!(list(&last["lines"]).len() <= 24);
    assert_eq!(last["cwd"], server.root.path().to_str().unwrap());
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"],"top":last["first"]}));
    let page = loop {
        let v = h.wait("terminal");
        if !v["requested"].is_null() {
            break v;
        }
    };
    assert_eq!(page["top"], last["first"]);
    assert!(screen(&page).contains("building object") && !screen(&page).contains("tail-marker"));
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    let again = until(&h, "tail-marker");
    assert!(again["seq"].as_u64() > last["seq"].as_u64());
    assert_eq!(again["bottom"], last["bottom"]);
    assert_eq!(screen(&again), screen(&last));
    server.json(answer("ok"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"\u{4}"}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("head-marker") && body.contains("token=(hidden)"));
    assert!(body.contains("tail-marker") && body.contains("at-eof"));
    assert!(body.contains("middle is left out") && !body.contains("building object 004000"));
    assert!(!body.contains("private-value"));
    h.wait("message");
    let stored =
        std::fs::read_to_string(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    assert!(!stored.contains("private-value"));
}
#[test]
fn stopping_takes_the_whole_session_along() {
    let (server, mut h, part) = begin("(sleep 1; echo late > \"$HOME/late\") & echo up; sleep 30");
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    until(&h, "up");
    h.send(json!({"do":"stop","chat":"aa"}));
    h.wait("message");
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!server.root.path().join("late").exists());
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    loop {
        if h.wait("terminal")["ended"] == true {
            break;
        }
    }
}
#[test]
fn ordinary_output_is_seen_while_it_grows() {
    let (server, mut h, part) = begin("echo first; sleep 1; echo second");
    server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    loop {
        let live = h.wait("live");
        let p = list(&live["message"]["parts"]).last().unwrap().clone();
        assert_ne!(p["state"], "done", "the output came only at the end");
        if s(&p["output"]).contains("first") {
            assert!(!s(&p["output"]).contains("second"));
            assert!(
                p["began"]
                    .as_u64()
                    .is_some_and(|at| at <= argonaut_engine::millis())
            );
            break;
        }
    }
    let body = server.sent()["messages"].to_string();
    assert_eq!(
        body.matches("first").count(),
        2,
        "once in the command, once in its output"
    );
    // The wait for a yes does not count: only the second of work does.
    let m = h.wait("message")["message"].clone();
    let done = list(&m["parts"])
        .iter()
        .find(|p| p["type"] == "tool")
        .unwrap();
    assert_eq!(done["took"], 1);
}
