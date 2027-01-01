//! Earlier turns are told in pieces while nobody waits, and are folded when room gets short.
mod common;
use argonaut_engine::{compact, generation::Request, layers, list, millis, s, storage::*};
use common::{Hub, LONG, server::*};
use serde_json::{Value as V, json};
use std::{fs, sync::atomic::Ordering, time::Instant};

const PIECE: &str = "Title: The port\nWeight: 3\n## Full\nThe user wants port 8080 and nothing below 1024. It is set in net.toml.\n## Brief\nThe port is 8080, set in net.toml.\n## Line\nThe port is 8080.";

/// Turns of about two thousand tokens, the last of them `ago` milliseconds old.
fn chat(turns: usize, ago: u64) -> V {
    let mut messages = vec![];
    for i in 0..turns {
        messages.push(json!({"id":format!("u{i}"),"role":"user","text":format!("request {i} {}", "w".repeat(3000))}));
        messages.push(json!({"id":format!("a{i}"),"role":"assistant","at":millis()-ago,"took":0.1,"parts":[
            {"type":"tool","id":format!("d{i}"),"call":format!("c{i}"),"step":0,"command":format!("cat {i}"),"why":"","root":false,"state":"done","code":0,"output":"","told":format!("result {i} {}", "x".repeat(1500))},
            {"type":"text","step":1,"text":format!("answer {i} {}", "y".repeat(1500))}]}))
    }
    json!({"id":"aa","title":"t","named":true,"model":"a/claude-opus-5-6","updated":1,"messages":messages})
}
async fn load(server: &Server, chat: &V) -> u64 {
    let cfg = read(server.root.path().join("cfg/argonaut/config.json")).unwrap();
    let mut r = Request::resolve(&cfg, "a/claude-opus-5-6", true).unwrap();
    r.view = chat["view"].clone();
    let messages = list(&chat["messages"]);
    let snap = r.snapshot(messages, &[], r.max(), false).await.unwrap();
    compact::load(&snap.report)
}
/// A server with a quick model, and a chat that fills `percent` of what the other one can take.
async fn filled(chat: &V, percent: u64) -> Server {
    let server = Server::new("anthropic");
    let size = load(&server, chat).await;
    let root = server.root.path();
    store(&root.join("state/argonaut/chats/aa.json"), chat).unwrap();
    let path = root.join("cfg/argonaut/config.json");
    let mut cfg = read(&path).unwrap();
    let models = &mut cfg["providers"][0]["models"];
    models[0]["limits"] = json!({"input":size * 10000 / percent / 95});
    models.as_array_mut().unwrap().push(
        json!({"id":"quick","name":"quick","limits":{"input":100000},"pricing":{"input":1,"output":1}}),
    );
    cfg["aliases"] = json!([{"id":"fast","name":"fast","model":"a/quick"}]);
    cfg["agent"]["cache"] = json!({"a":true});
    store(&path, &cfg).unwrap();
    *server.quick.lock().unwrap() = Some(answer(PIECE));
    server
}
fn stored(server: &Server) -> V {
    read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
}
/// Nobody is told about a piece, so look until it is there.
fn until(server: &Server, good: impl Fn(&V) -> bool) -> V {
    let from = Instant::now();
    loop {
        let chat = stored(server);
        if good(&chat) {
            return chat;
        }
        assert!(from.elapsed() < LONG, "{}", chat["layers"]);
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
}
fn says(server: &Server, h: &mut Hub, text: &str) -> V {
    server.json(answer("yes"));
    h.send(json!({"do":"send","chat":"aa","text":text}));
    let done = h.wait("message");
    assert!(done["message"].get("error").is_none(), "{done}");
    server.sent()
}
#[tokio::test]
async fn turns_are_told_ahead_and_folded_when_room_gets_short() {
    let server = filled(&chat(8, 0), 50).await;
    let mut h = server.hub();
    let first = says(&server, &mut h, "hi");
    let saved = until(&server, |c| !list(&c["layers"]["pieces"]).is_empty());
    let piece = &saved["layers"]["pieces"][0];
    assert_eq!(
        (&piece["title"], &piece["weight"]),
        (&json!("The port"), &json!(3))
    );
    // The last turns stay out of it, and the quick model reads only the others.
    let asked = server.asides.recv_timeout(LONG).unwrap().to_string();
    assert!(asked.contains("request 0") && !asked.contains("request 7"));
    assert!(asked.contains("Weight:"));
    assert_eq!(list(&piece["covered"])[0], "u0");
    // It is paid for, and nothing of it is used yet: what the server has read stays as it was.
    assert_eq!(saved["service"]["attempts"], 1);
    assert!(saved.get("view").is_none());
    let second = says(&server, &mut h, "more");
    let bare = |v: &V| {
        let text = |m: &V| {
            m["content"][0]["text"]
                .as_str()
                .unwrap_or(s(&m["content"]))
                .to_owned()
        };
        list(&v["messages"]).iter().map(text).collect::<Vec<_>>()
    };
    let n = list(&first["messages"]).len();
    assert_eq!(bare(&first), bare(&second)[..n]);
    assert_eq!(first["tools"], second["tools"]);
    h.send(json!({"do":"inspect","seq":1,"chat":"aa","text":""}));
    let seen = h.wait("inspection");
    assert!(seen["ready"].as_u64() > Some(0) && seen["view"].is_null());

    // A long question: now it is used at once, and nobody is asked for it again.
    let size = load(&server, &stored(&server)).await as usize;
    let paid = stored(&server)["service"]["attempts"].clone();
    server.json(answer("yes"));
    h.send(json!({"do":"send","chat":"aa","text":"long ".repeat(size * 3 / 2 / 5)}));
    let event = h.wait("compacted");
    let view = &event["view"];
    assert_eq!(
        (&view["method"], &view["model"]),
        (&json!("model"), &json!("quick"))
    );
    assert_eq!(view["layers"][0]["title"], "The port");
    assert_eq!(view["layers"][0]["level"], 0);
    assert!(h.wait("message")["message"].get("error").is_none());
    let body = server.sent().to_string();
    assert!(body.contains("nothing below 1024") && body.contains("[piece "));
    assert!(body.contains("- request 0") && !body.contains("answer 0"));
    assert!(body.contains("answer 7"));
    let saved = stored(&server);
    assert_eq!(saved["service"]["attempts"], paid);
    assert_eq!(list(&saved["messages"]).len(), 22);
}
#[tokio::test]
async fn a_rested_chat_is_folded_before_it_is_read_anew() {
    // or where the server has no cache at all
    for (ago, cached, back, folded) in [
        (0, true, 0, false),
        (layers::COLD * 2, true, 9000, true),
        (0, false, 0, true),
        // it has one of its own, as the last answer shows
        (0, false, 9000, false),
    ] {
        let mut c = chat(8, ago);
        c["messages"][15]["usage"] = json!({"attempts":1,"reported":{"input":9500,"cached":back}});
        let told = layers::Telling::of(PIECE).unwrap();
        let piece = told.piece(&list(&c["messages"])[..12], "quick");
        c["layers"] = json!({"pieces":[piece]});
        let server = filled(&c, 50).await;
        let path = server.root.path().join("cfg/argonaut/config.json");
        let mut cfg = read(&path).unwrap();
        cfg["agent"]["cache"] = json!({"a":cached});
        store(&path, &cfg).unwrap();
        let mut h = server.hub();
        let body = says(&server, &mut h, "hi").to_string();
        assert_eq!(body.contains("nothing below 1024"), folded);
        assert_eq!(stored(&server).get("view").is_some(), folded);
        assert!(body.contains("answer 6"));
    }
}
#[tokio::test]
async fn an_edit_takes_away_the_pieces_it_has_made_untrue() {
    let mut c = chat(8, 0);
    let piece = |from: usize, to: usize| {
        let told = layers::Telling::of(PIECE).unwrap();
        told.piece(&list(&c["messages"])[from..to], "quick")
    };
    let pieces = json!({"pieces":[piece(0, 4), piece(4, 12)]});
    let messages = list(&c["messages"]).to_vec();
    assert_eq!(layers::sound(&messages, &pieces).len(), 2);
    // What only counts or notes something is no edit.
    c["messages"][5]["note"] = json!("paused");
    assert_eq!(layers::sound(list(&c["messages"]), &pieces).len(), 2);
    c["messages"][6]["text"] = json!("another wish");
    assert_eq!(layers::sound(list(&c["messages"]), &pieces).len(), 1);
    assert!(layers::sound(&messages[2..], &pieces).is_empty());
    // By id a piece comes back whole, with what there is to look up in it.
    let id = s(&pieces["pieces"][1]["id"]).to_owned();
    let text = layers::unfold(&messages, &pieces, &id).unwrap();
    assert!(text.contains("nothing below 1024") && text.contains("step d2, 2 kB: cat 2"));
    assert!(!text.contains("cat 6") && layers::unfold(&messages, &pieces, "x").is_none());
}
#[tokio::test]
async fn a_model_that_can_not_tell_is_left_alone() {
    let server = filled(&chat(8, 0), 50).await;
    *server.quick.lock().unwrap() = Some(answer("Sure! It was about a port."));
    let mut h = server.hub();
    for n in 1..=3 {
        says(&server, &mut h, "hi");
        let c = until(&server, |c| c["layers"]["failed"] == n);
        assert_eq!(c["service"]["attempts"], n);
        server.asides.recv_timeout(LONG).unwrap();
    }
    says(&server, &mut h, "hi");
    drop(h);
    assert!(server.asides.try_recv().is_err());
    assert!(stored(&server).get("view").is_none());
}
#[tokio::test]
async fn nothing_is_told_where_nobody_wants_it() {
    // little in it, or the user shortens without a model, or there is none that is quick
    for (percent, mode, fast) in [
        (25, "auto", "a/quick"),
        (50, "local", "a/quick"),
        (50, "manual", "a/quick"),
        (50, "auto", "b/other"),
    ] {
        let server = filled(&chat(8, 0), percent).await;
        let path = server.root.path().join("cfg/argonaut/config.json");
        let mut cfg = read(&path).unwrap();
        cfg["aliases"][0]["model"] = json!(fast);
        store(&path, &cfg).unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"compact-mode","mode":mode}));
        says(&server, &mut h, "hi");
        drop(h);
        assert!(server.asides.try_recv().is_err(), "{percent} {mode}");
        assert!(server.rx.try_recv().is_err());
        assert!(stored(&server).get("layers").is_none());
    }
}
/// A project with large files, and an agent that reads one after another.
struct Reader {
    server: Server,
    h: Hub,
}
impl Reader {
    fn new(limit: u64, files: usize, size: usize) -> Self {
        let server = Server::new("anthropic");
        let dir = fs::canonicalize(server.root.path()).unwrap().join("work");
        fs::create_dir(&dir).unwrap();
        for i in 0..files {
            fs::write(
                dir.join(format!("{i}.txt")),
                format!("file {i} {}\n", "z".repeat(99)).repeat(size / 106),
            )
            .unwrap()
        }
        let path = server.root.path().join("cfg/argonaut/config.json");
        let mut cfg = read(&path).unwrap();
        let models = &mut cfg["providers"][0]["models"];
        models[0]["limits"] = json!({"input":limit});
        models
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"quick","name":"quick","limits":{"input":1000000}}));
        cfg["aliases"] = json!([{"id":"fast","name":"fast","model":"a/quick"}]);
        store(&path, &cfg).unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","deltas":false,"tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":dir}));
        h.wait("project");
        Self { server, h }
    }
    fn reads(&self, i: usize) {
        self.uses(
            &format!("c{i}"),
            "read_file",
            json!({"path":format!("{i}.txt")}),
        )
    }
    fn uses(&self, id: &str, name: &str, args: V) {
        self.server.json(json!({"content":[{"type":"tool_use","id":id,"name":name,"input":args}],"stop_reason":"tool_use"}))
    }
}
/// What came back for each call, in order.
fn results(body: &V) -> Vec<String> {
    list(&body["messages"])
        .iter()
        .flat_map(|m| list(&m["content"]))
        .filter(|p| p["type"] == "tool_result")
        .map(|p| s(&p["content"]).to_owned())
        .collect()
}
fn handle(text: &str) -> String {
    let (_, id) = text.rsplit_once("\n[step ").expect("a handle");
    id.split_once(']').unwrap().0.to_owned()
}
#[test]
fn the_agent_lets_go_of_outputs_and_gets_them_back() {
    // Two files fill a half of it, a third one is too much.
    let mut t = Reader::new(38_000, 3, 27_000);
    t.reads(0);
    t.reads(1);
    t.h.send(json!({"do":"send","chat":"aa","text":"read them"}));
    t.server.sent();
    // A request is handed out as soon as there is an answer to it.
    let one = results(&t.server.sent());
    let first = handle(&one[0]);
    t.uses("c7", "context_drop", json!({"steps":[first, "nothing"]}));
    let two = results(&t.server.sent());
    // It hears once how full it is, and what takes the room. What it has read stays as it was.
    assert_eq!(one[0], two[0]);
    assert!(two[1].contains("% full") && two[1].contains(&format!("{first} (")));
    // Room gets short: what it has let go of leaves, the other one is still there whole.
    t.reads(2);
    let three = results(&t.server.sent());
    assert!(three[2].contains("Noted: 1 outputs") && three[2].contains("1 ids are not known"));
    assert_eq!(three[..2], two[..]);
    t.uses("c8", "history_search", json!({"query":first}));
    let four = results(&t.server.sent());
    assert!(four[0].contains("let go of") && four[0].contains(&first));
    assert_eq!(four[1], two[1]);
    assert!(four[3].contains("file 2"));
    t.server.json(answer("done"));
    let five = results(&t.server.sent());
    assert!(five[4].contains("file 0"));
    assert!(t.h.wait("message")["message"].get("error").is_none());
    // The chat itself has all of it.
    let saved = stored(&t.server);
    assert!(s(&saved["messages"][1]["parts"][0]["told"]).contains("file 0"));
}
#[test]
fn steps_of_a_long_answer_are_told_while_it_goes_on() {
    let tale = "## Goal\nRead all of the files.\n## Decisions\nnone\n## State\nThe first ones are read.\n## Open\nThe rest.\n## Facts\nport 8080";
    let mut t = Reader::new(60_000, 14, 10_000);
    *t.server.quick.lock().unwrap() = Some(answer(tale));
    t.reads(0);
    t.h.send(json!({"do":"send","chat":"aa","text":"read them"}));
    let mut asked = false;
    let mut told = None;
    for i in 1..14 {
        let body = t.server.sent();
        let text = body.to_string();
        if text.contains("port 8080") {
            told = Some(body);
            break;
        }
        assert!(!text.contains("left out by argonaut"), "step {i}");
        // it is asked beside the work, and the work does not wait for it
        asked |= t.server.asides.try_recv().is_ok();
        std::thread::sleep(std::time::Duration::from_millis(60));
        t.reads(i)
    }
    let told = told.expect("the steps are told");
    assert!(asked);
    // The note stands for the first steps, the last ones are there as they were.
    assert!(s(&told["messages"][1]["content"]).contains("do not repeat them"));
    assert!(results(&told).len() >= 3);
    t.server.json(answer("done"));
    let done = t.h.wait("message")["message"].clone();
    assert!(done.get("error").is_none());
    assert_eq!(done["run"]["retold"], 1);
    assert_eq!(stored(&t.server)["service"]["attempts"], 1);
}
#[tokio::test]
async fn a_piece_that_is_being_told_is_waited_for_when_nothing_else_fits() {
    let server = filled(&chat(8, 0), 50).await;
    let size = load(&server, &stored(&server)).await as usize;
    server.hold.store(true, Ordering::Relaxed);
    let mut h = server.hub();
    says(&server, &mut h, "hi");
    h.send(json!({"do":"send","chat":"aa","text":"long ".repeat(size * 12 / 5 / 5)}));
    h.wait("dialog");
    while s(&h.wait("live")["message"]["busy"]) != "retelling the earlier part" {}
    server.hold.store(false, Ordering::Relaxed);
    server.json(answer("yes"));
    let view = h.wait("compacted")["view"].clone();
    assert_eq!(view["layers"][0]["title"], "The port");
    assert!(h.wait("message")["message"].get("error").is_none());
    assert!(server.sent().to_string().contains("nothing below 1024"));
    // Asked once for the piece, and not again for the whole.
    assert_eq!(stored(&server)["messages"][19]["usage"]["attempts"], 1);
}
