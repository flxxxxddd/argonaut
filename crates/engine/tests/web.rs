mod common;
use argonaut_engine::{list, s, storage::*};
use common::server::*;
use serde_json::{Value as V, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    sync::mpsc,
};

/// A small site: a page, a redirect, and a SearXNG. Every path that was asked for is told.
fn site() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    let own = base.clone();
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let mut socket = socket.unwrap();
            let mut path = String::new();
            for line in BufReader::new(&socket).lines().map_while(Result::ok) {
                assert!(!line.contains("sk-fixture"), "a key went to a stranger");
                if line.is_empty() {
                    break;
                }
                if let Some(rest) = line.strip_prefix("GET ") {
                    path = rest.split(' ').next().unwrap().into()
                }
            }
            let (status, extra, mime, text) = if path.starts_with("/search?") {
                (200, String::new(), "application/json", json!({"results":[{"url":format!("{own}/page"),"title":"The  page","content":"about it"},{"url":"ftp://no"}]}).to_string())
            } else if path == "/away" {
                (
                    302,
                    format!("Location: {own}/page\r\n"),
                    "text/html",
                    String::new(),
                )
            } else {
                (
                    200,
                    String::new(),
                    "text/html",
                    format!(
                        "<title>A page</title><article><p>{}</p></article>",
                        "It tells how the shell starts, in one long sentence. ".repeat(20)
                    ),
                )
            };
            let _ = tx.send(path);
            let _ = write!(
                socket,
                "HTTP/1.1 {status} x\r\n{extra}Content-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                text.len()
            );
        }
    });
    (base, rx)
}
fn call(name: &str, input: V) -> V {
    json!({"content":[{"type":"tool_use","id":"c1","name":name,"input":input}],"stop_reason":"tool_use"})
}
fn hub(server: &Server) -> common::Hub {
    let mut h = server.hub();
    h.send(json!({"do":"hello","deltas":false,"tools":true}));
    h.wait("hello");
    h
}
fn ask_for(h: &mut common::Hub, text: &str) {
    h.send(json!({"do":"send","chat":"aa","text":text}));
    h.wait("dialog");
}
fn told(body: &V) -> String {
    let last = list(&body["messages"]).last().unwrap();
    last["content"][0]["content"]
        .as_str()
        .or(last["content"].as_str())
        .unwrap()
        .into()
}
#[test]
fn the_server_of_the_model_searches_first() {
    let server = Server::new("anthropic");
    let mut h = hub(&server);
    server.json(call("search_web", json!({"query":"newest rust"})));
    server.json(json!({"content":[
        {"type":"server_tool_use","id":"s","name":"web_search","input":{}},
        {"type":"web_search_tool_result","tool_use_id":"s","content":[{"type":"web_search_result","url":"https://a.example/r","title":"Rust","encrypted_content":"zzz","page_age":"May 2026"}]},
        {"type":"text","text":"It is 1.99, https://a.example/r"}],
        "stop_reason":"end_turn","usage":{"input_tokens":5,"output_tokens":7,"server_tool_use":{"web_search_requests":1}}}));
    server.json(answer("1.99"));
    ask_for(&mut h, "which rust is new?");
    let done = h.wait("message")["message"].clone();
    let (first, search, last) = (server.sent(), server.sent(), server.sent());
    assert!(
        list(&first["tools"])
            .iter()
            .any(|t| t["name"] == "search_web")
    );
    assert_eq!(search["tools"][0]["type"], "web_search_20250305");
    // The chat itself does not go along with a search.
    assert!(!search.to_string().contains("which rust"));
    assert!(told(&last).contains("It is 1.99") && told(&last).contains("https://a.example/r"));
    assert!(!last.to_string().contains("zzz"));
    let part = &done["parts"][0];
    assert_eq!(part["links"][0]["url"], "https://a.example/r");
    let saved = read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    let usage = &saved["messages"][1]["usage"];
    assert_eq!(usage["searches"], 1);
    assert_eq!(usage["attempts"], 3);
}
#[test]
fn searxng_steps_in_and_pages_are_read() {
    let (site, seen) = site();
    let server = Server::new("anthropic");
    let mut h = hub(&server);
    h.send(json!({"do":"web","searx":format!("{site}/"),"check":true}));
    assert_eq!(h.wait("web")["ok"], true);
    seen.recv().unwrap();
    server.json(call("search_web", json!({"query":"the page"})));
    server
        .tx
        .send((
            400,
            "application/json".into(),
            json!({"error":{"message":"tools.0: unknown tool type web_search_20250305"}})
                .to_string(),
        ))
        .unwrap();
    // Found, but in the network of this computer: the user is asked, whoever named it.
    server.json(call("read_page", json!({"url":format!("{site}/page")})));
    server.json(answer("read"));
    ask_for(&mut h, "look it up");
    let part = ask(&h);
    assert_eq!(part["page"]["near"], true);
    assert_eq!(seen.recv().unwrap(), "/search?q=the+page&format=json");
    assert!(seen.try_recv().is_err(), "nothing is opened before the yes");
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    let done = h.wait("message")["message"].clone();
    assert_eq!(done["parts"][1]["page"]["title"], "A page");
    server.sent();
    server.sent();
    assert!(told(&server.sent()).contains("The page - "));
    assert!(told(&server.sent()).contains("how the shell starts"));
}
#[test]
fn an_address_of_the_user_opens_and_a_made_up_one_asks() {
    let (site, seen) = site();
    let server = Server::new("anthropic");
    let mut h = hub(&server);
    server.json(call("read_page", json!({"url":format!("{site}/page")})));
    server.json(call(
        "read_page",
        json!({"url":format!("{site}/page?secret=1")}),
    ));
    server.json(answer("ok"));
    ask_for(&mut h, &format!("read {site}/page"));
    let part = ask(&h);
    assert_eq!(seen.recv().unwrap(), "/page");
    assert!(s(&part["command"]).ends_with("secret=1"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":false}));
    h.wait("message");
    assert!(seen.try_recv().is_err());
}
#[test]
fn switched_off_there_is_no_web() {
    let server = Server::new("anthropic");
    let mut h = hub(&server);
    h.send(json!({"do":"web","on":false}));
    while h.wait("config")["agent"]["web"]["on"] != false {}
    server.json(call("search_web", json!({"query":"x"})));
    server.json(answer("ok"));
    ask_for(&mut h, "hi");
    let done = h.wait("message")["message"].clone();
    assert_eq!(done["parts"][0]["state"], "refused");
    assert!(
        !list(&server.sent()["tools"])
            .iter()
            .any(|t| t["name"] == "read_page")
    );
}
#[tokio::test]
async fn a_redirect_never_leads_home_by_itself() {
    let (site, _seen) = site();
    let url = argonaut_engine::web::address(&format!("{site}/away")).unwrap();
    assert!(argonaut_engine::web::open(&url, false).await.is_err());
    let page = argonaut_engine::web::open(&url, true).await.unwrap();
    assert!(page.url.ends_with("/page"));
}
