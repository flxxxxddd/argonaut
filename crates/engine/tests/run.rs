mod common;
use argonaut_engine::{list, s, storage::*};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::time::{Duration, Instant};

fn call(n: usize, cmd: &str) -> V {
    json!({"content":[{"type":"tool_use","id":format!("c{n}"),"name":"run_command","input":{"command":cmd,"why":"w"}}],"stop_reason":"tool_use","usage":{"input_tokens":100,"output_tokens":10}})
}
fn trusted(server: &Server) -> Hub {
    let mut h = server.hub();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    h
}
fn stored(server: &Server) -> V {
    read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
}
#[test]
fn a_thousand_steps_without_a_limit() {
    let server = Server::new("anthropic");
    let mut h = trusted(&server);
    h.send(json!({"do":"hello","deltas":true}));
    h.wait("hello");
    for n in 0..steps() {
        server.json(call(n, &format!("step {n}")))
    }
    server.json(answer("finished"));
    let at = Instant::now();
    send(&mut h);
    let done = h.wait_long("message", 240);
    eprintln!("{} steps: {:?}", steps(), at.elapsed());
    let m = &done["message"];
    assert!(m["halt"].is_null() && m["error"].is_null());
    assert_eq!(
        (&m["run"]["steps"], &m["run"]["calls"]),
        (&json!(steps()), &json!(steps()))
    );
    let calls = server.calls();
    let lines: Vec<_> = calls.lines().collect();
    assert_eq!(lines.len(), steps());
    assert!(
        lines
            .iter()
            .enumerate()
            .all(|(n, l)| *l == format!("step {n}"))
    );
}
#[test]
fn limits_stop_at_a_boundary_and_resume() {
    for (limit, why) in [
        (json!({"steps":2}), "steps"),
        (json!({"tokens":200}), "tokens"),
    ] {
        let server = Server::new("anthropic");
        let mut h = trusted(&server);
        let mut c = limit;
        c["do"] = json!("limits");
        h.send(c.clone());
        h.wait("limits");
        c["chat"] = json!("aa");
        h.send(c);
        h.wait("limits");
        for n in 0..2 {
            server.json(call(n, &format!("one {n}")))
        }
        send(&mut h);
        let m = h.wait("message")["message"].clone();
        assert_eq!(m["halt"], why);
        assert!(server.rx.try_iter().count() == 2);
        // The run goes on from the results. No new question is invented.
        h.send(json!({"do":"limits","chat":"aa","steps":null,"tokens":null}));
        assert!(h.wait("limits")["now"]["steps"].is_null());
        server.json(answer("rest"));
        h.send(json!({"do":"resume","chat":"aa"}));
        let m = h.wait("message")["message"].clone();
        assert_eq!(m["parts"][0]["text"], "rest");
        let body = server.sent();
        let last = list(&body["messages"]).last().unwrap();
        assert_eq!(last["content"][0]["type"], "tool_result");
        assert_eq!(server.calls(), "one 0\none 1\n");
        h.send(json!({"do":"resume","chat":"aa"}));
        assert!(s(&h.wait("note")).contains("nothing"));
        h.send(json!({"do":"limits","chat":"aa","steps":0}));
        h.wait("note");
    }
}
#[test]
fn pause_waits_for_the_command_and_keeps_follow_ups() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server.json(call(0, "slow"));
    send(&mut h);
    let part = ask(&h);
    h.send(json!({"do":"pause","chat":"aa"}));
    assert_eq!(h.wait("pausing")["waits"], "your decision");
    h.send(json!({"do":"send","chat":"aa","text":"and then this","followup":true}));
    while h.wait("live")["message"].get("queued").is_none() {}
    // A pause is not consent, and a queued message is not either.
    assert_eq!(server.calls(), "");
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    let m = h.wait("message")["message"].clone();
    assert_eq!(
        (&m["halt"], &m["note"]),
        (&json!("paused"), &json!("paused"))
    );
    assert_eq!(m["unsent"][0]["text"], "and then this");
    assert_eq!(server.calls(), "slow\n");
    drop(h);
    let mut h = server.hub();
    assert_eq!(server.calls(), "slow\n");
    server.sent();
    assert!(server.rx.try_recv().is_err());
    server.json(answer("ok"));
    h.send(json!({"do":"resume","chat":"aa"}));
    h.wait("message");
    let body = server.sent();
    assert_eq!(body.to_string().matches("and then this").count(), 1);
    assert_eq!(server.calls(), "slow\n");
}
#[test]
fn pause_during_a_retry_sends_nothing_more() {
    let server = Server::new("anthropic");
    let mut h = server.hub();
    server
        .tx
        .send((529, "application/json".into(), "{}".into()))
        .unwrap();
    send(&mut h);
    while h.wait("live")["message"].get("retrying").is_none() {}
    h.send(json!({"do":"pause","chat":"aa"}));
    let m = h.wait("message")["message"].clone();
    assert_eq!(m["halt"], "paused");
    assert!(m.get("retrying").is_none() && m.get("wait").is_none());
    server.sent();
    std::thread::sleep(Duration::from_millis(150));
    assert!(server.rx.try_recv().is_err());
    server.json(answer("ok"));
    h.send(json!({"do":"resume","chat":"aa"}));
    h.wait("message");
    // The empty answer is replaced, the question is asked again as it was.
    assert_eq!(list(&server.sent()["messages"]).len(), 1);
    assert_eq!(list(&stored(&server)["messages"]).len(), 2);
}
#[test]
fn repeated_calls_are_told_then_stopped() {
    let server = Server::new("openai");
    let mut h = trusted(&server);
    for n in 0..5 {
        server.json(json!({"choices":[{"message":{"tool_calls":[{"id":format!("c{n}"),"type":"function","function":{"name":"run_command","arguments":"{\"command\":\"same\",\"why\":\"w\"}"}}]},"finish_reason":"tool_calls"}]}))
    }
    send(&mut h);
    let m = h.wait("message")["message"].clone();
    assert_eq!(m["halt"], "repeat");
    assert_eq!(server.calls().lines().count(), 5);
    let bodies: Vec<_> = server.rx.try_iter().collect();
    assert!(!bodies[2].to_string().contains("several times in a row"));
    assert!(bodies[3].to_string().contains("several times in a row"));
}
#[test]
fn resume_after_a_crash_asks_no_command_again() {
    let server = Server::new("anthropic");
    let path = server.root.path().join("state/argonaut/chats/aa.json");
    let mut chat = read(&path).unwrap();
    chat["messages"] = json!([{"id":"u","role":"user","text":"go"},{"id":"a","role":"assistant","parts":[{"type":"tool","id":"dd","call":"c","step":0,"command":"write file","state":"running","output":""}]}]);
    store(&path, &chat).unwrap();
    let mut h = server.hub();
    server.json(answer("checked"));
    h.send(json!({"do":"resume","chat":"aa"}));
    h.wait("message");
    let body = server.sent().to_string();
    assert!(body.contains("look before you run it again"));
    assert_eq!(server.calls(), "");
}
#[test]
fn deltas_rebuild_the_same_message() {
    let server = Server::new("anthropic");
    let mut h = trusted(&server);
    h.send(json!({"do":"hello","deltas":true}));
    h.wait("hello");
    for n in 0..20 {
        server.json(call(n, &format!("n {n}")))
    }
    server.json(answer("end"));
    send(&mut h);
    let mut parts: Vec<V> = vec![];
    let mut sent = 0;
    let done = loop {
        let e = h.next();
        if let Some(d) = e.get("delta") {
            parts.truncate(d["from"].as_u64().unwrap() as usize);
            parts.extend_from_slice(list(&d["parts"]));
            sent += list(&d["parts"]).len();
        }
        if let Some(m) = e.get("message") {
            break m["message"].clone();
        }
    };
    // The last text comes whole, with the end of the answer.
    assert_eq!(parts.len(), 20);
    assert_eq!(parts[..], list(&done["parts"])[..20]);
    assert!(sent < 140, "{sent} parts for 21");
}
/// The gate is 1000. A smaller number is for profiling only.
fn steps() -> usize {
    std::env::var("ARGONAUT_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000)
}
#[test]
fn run_ids_and_event_versions_survive_a_round_trip() {
    let server = Server::new("anthropic");
    let mut h = trusted(&server);
    server.json(call(1, "x"));
    server.json(answer("done"));
    h.send(json!({"do":"send","chat":"aa","text":"hi"}));
    let dialog = h.wait("dialog");
    let run = &dialog["messages"][1]["run"];
    assert_eq!(run["turn"], dialog["messages"][0]["id"]);
    let mut seq = 0;
    loop {
        let event = h.next();
        let end = event.get("message").is_some();
        let Some(m) = event
            .get("live")
            .or_else(|| event.get("message"))
            .map(|v| &v["message"])
        else {
            continue;
        };
        assert_eq!(m["run"]["id"], run["id"]);
        let n = m["run"]["seq"].as_u64().unwrap();
        assert!(n > seq);
        seq = n;
        if end {
            break;
        }
    }
    let m = &stored(&server)["messages"][1];
    assert_eq!(m["run"]["seq"], seq);
    assert_eq!(m["run"]["iterations"], 2);
    assert!(m["run"]["ended"].is_u64());
    assert_eq!(m["parts"][0]["call"], "c1");
    assert_eq!(m["parts"][0]["attempt"], 1);
    assert_ne!(m["parts"][0]["stepId"], m["parts"][1]["stepId"]);
}
