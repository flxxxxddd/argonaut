mod common;
use argonaut_engine::{list, s, storage::*};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    process::Command,
    time::{Duration, Instant},
};

/// These two are about a small world made by bubblewrap. A container of a build server may not make one.
fn no_small_world() -> bool {
    let works = Command::new("/usr/bin/bwrap")
        .args(["--dev-bind", "/", "/", "--unshare-net", "/usr/bin/true"])
        .output()
        .is_ok_and(|o| o.status.success());
    if !works {
        eprintln!("skipped: no user namespaces here")
    }
    !works
}
#[test]
fn starts_with_nothing_at_all_and_no_network() {
    if no_small_world() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    // A network of its own, with no way out of it.
    let mut cmd = Command::new("/usr/bin/bwrap");
    cmd.args(["--dev-bind", "/", "/", "--unshare-net", "--die-with-parent"])
        .arg(env!("CARGO_BIN_EXE_argonaut-engine"));
    let mut h = Hub::run(cmd, root.path());
    h.wait("draft");
    h.send(json!({"do":"hello","tools":true,"deltas":true}));
    assert_eq!(h.wait("hello")["tools"], true);
    h.send(json!({"do":"doctor"}));
    h.wait("doctor");
    h.send(json!({"do":"send","chat":"","text":"hello","model":""}));
    // It says what is missing and gives the words back.
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        assert!(Instant::now() < end);
        let v = h.next();
        let text = v.to_string();
        if v.get("note").is_some() || v.get("back").is_some() || text.contains("\"error\":\"") {
            break;
        }
    }
}
#[test]
fn broken_files_are_kept_and_block_nothing() {
    let server = Server::new("anthropic");
    let state = server.root.path().join("state/argonaut");
    let junk = b"{\"id\":\"cc\",\"messages\":[{\"ro";
    fs::write(state.join("chats/cc.json"), junk).unwrap();
    fs::write(state.join("chats/dd.json"), "[]").unwrap();
    fs::create_dir_all(state.join("memory")).unwrap();
    for name in [
        "approvals.json",
        "schedules.json",
        "draft.json",
        "memory/global.json",
    ] {
        fs::write(state.join(name), junk).unwrap()
    }
    let mut h = Hub::start(server.root.path());
    let ids = h.wait("chats");
    assert!(list(&ids).iter().any(|c| c["id"] == "aa"));
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"still here","mode":"agent"}));
    server.sent();
    assert_eq!(h.wait("message")["message"]["parts"][0]["text"], "ok");
    h.send(json!({"do":"memory","chat":"aa"}));
    h.wait("memory");
    h.send(json!({"do":"schedules"}));
    h.wait("schedules");
    drop(h);
    // What cannot be read is never written over by itself.
    assert_eq!(fs::read(state.join("chats/cc.json")).unwrap(), junk);
    let copies = |name: &str| {
        let path = state.join(name);
        fs::read(&path).is_ok_and(|b| b == junk)
            || fs::read_dir(path.parent().unwrap())
                .unwrap()
                .flatten()
                .any(|f| fs::read(f.path()).is_ok_and(|b| b == junk) && f.path() != path)
    };
    for name in ["approvals.json", "schedules.json", "memory/global.json"] {
        assert!(copies(name), "{name}")
    }
}
#[test]
fn a_full_disk_stops_before_anything_is_sent() {
    if no_small_world() {
        return;
    }
    let server = Server::new("anthropic");
    let mut cmd = Command::new("/usr/bin/bwrap");
    cmd.args([
        "--dev-bind",
        "/",
        "/",
        "--die-with-parent",
        "--size",
        "120000",
        "--tmpfs",
    ])
    .arg(server.root.path().join("state"))
    .arg(env!("CARGO_BIN_EXE_argonaut-engine"));
    let mut h = Hub::run(cmd, server.root.path());
    h.wait("draft");
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    let long = "words".repeat(60_000);
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"","text":long,"model":"a/claude-opus-5-6"}));
    let back = h.wait("back");
    assert_eq!(s(&back["text"]).len(), long.len());
    assert!(server.rx.try_recv().is_err());
    // There is room for a short one, and the agent still lives.
    h.send(json!({"do":"send","chat":"","text":"short","model":"a/claude-opus-5-6"}));
    assert!(server.sent().to_string().contains("short"));
    h.wait("message");
}
fn long(server: &Server) {
    let mut messages = vec![];
    for i in 0..125 {
        messages.push(json!({"id":format!("u{i}"),"role":"user","text":format!("question {i}"),"files":[],"context":[],"at":i}));
        messages.push(json!({"id":format!("m{i}"),"role":"assistant","at":i,"took":1,"model":"a/claude-opus-5-6","parts":[
            {"type":"tool","id":format!("t{i}"),"call":format!("c{i}"),"step":0,"root":false,"why":"w","command":"c","state":"done","code":0,"output":"0123456789abcdef\n".repeat(1000),"told":"short"},
            {"type":"text","text":format!("answer {i}")}]}))
    }
    let path = server.root.path().join("state/argonaut/chats/aa.json");
    store(&path, &json!({"id":"aa","title":"long","named":true,"model":"a/claude-opus-5-6","updated":1,"messages":messages})).unwrap();
    assert!(fs::metadata(path).unwrap().len() > 2_000_000);
}
fn memory(pid: u32) -> u64 {
    fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|l| l.trim().split(' ').next()?.parse().ok())
        .unwrap()
}
/// cargo test --release --test hard -- --ignored --nocapture
/// ARGONAUT_LEGACY=FILE measures the old agent too, in the same throwaway home.
#[test]
#[ignore = "a measurement"]
fn measure() {
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.;
    let mut kinds = vec![("rust", None)];
    if let Some(p) = std::env::var_os("ARGONAUT_LEGACY") {
        kinds.push(("legacy", Some(p)))
    }
    for (name, legacy) in kinds {
        let command = || match &legacy {
            None => Command::new(env!("CARGO_BIN_EXE_argonaut-engine")),
            Some(p) => {
                let mut c = Command::new("/usr/bin/python3");
                c.arg("-I").arg(p);
                c
            }
        };
        let (mut cold, mut open, mut first, mut stop) = (vec![], vec![], vec![], vec![]);
        let mut rss = 0;
        for _ in 0..9 {
            let server = Server::new("anthropic");
            long(&server);
            let t = Instant::now();
            let mut h = Hub::run(command(), server.root.path());
            h.wait("draft");
            cold.push(ms(t));
            let t = Instant::now();
            h.send(json!({"do":"open","chat":"aa"}));
            h.wait("dialog");
            open.push(ms(t));
            // A local server answers at once: this is our own share only.
            server.events(vec![
                json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
                json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}),
                json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
                json!({"type":"message_stop"}),
            ]);
            let t = Instant::now();
            h.send(json!({"do":"send","chat":"aa","text":"next","files":[],"with":[],"model":"a/claude-opus-5-6"}));
            loop {
                let v = h.next();
                let part = ["live", "message"]
                    .iter()
                    .find_map(|k| v.get(k))
                    .cloned()
                    .unwrap_or(V::Null);
                if list(&part["message"]["parts"])
                    .iter()
                    .any(|p| p["text"] == "x")
                {
                    break;
                }
            }
            first.push(ms(t));
            rss = memory(h.child.id());
            std::thread::sleep(Duration::from_millis(100));
            h.send(json!({"do":"send","chat":"bb","text":"wait","files":[],"with":[],"model":"a/claude-opus-5-6"}));
            std::thread::sleep(Duration::from_millis(100));
            let t = Instant::now();
            h.send(json!({"do":"stop","chat":"bb"}));
            loop {
                let v = h.next();
                if v["message"]["chat"] == "bb" {
                    break;
                }
            }
            stop.push(ms(t));
            server.json(answer("late"));
        }
        println!(
            "{name}: cold start {:.1} ms, open 250 blocks/2 MB {:.1} ms, send to first event {:.1} ms, stop {:.1} ms, memory {} KB (medians of 9)",
            median(cold),
            median(open),
            median(first),
            median(stop),
            rss
        );
    }
}
