//! Every answer leaves a line of what it has used, and a month can have a limit.
mod common;
use argonaut_engine::providers::{catalog, put_models};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::fs;

/// A server whose prices are known.
fn priced() -> Server {
    let server = Server::new("anthropic");
    let path = server.root.path().join("cfg/argonaut/config.json");
    let mut cfg = argonaut_engine::storage::read(&path).unwrap();
    let rows = json!([{"id":"claude-opus-5-6","name":"test",
        "pricing":{"input":2,"output":10,"currency":"EUR","unit":"per_million_tokens"}}]);
    put_models(&mut cfg["providers"][0], catalog(&rows).unwrap());
    argonaut_engine::storage::store(&path, &cfg).unwrap();
    server
}
/// An answer of three units: half a million read, two hundred thousand written. What is told besides comes back.
fn says(server: &Server, h: &mut Hub) -> String {
    let mut a = answer("yes");
    a["usage"] = json!({"input_tokens":500_000,"output_tokens":200_000,
        "cache_read_input_tokens":0,"cache_creation_input_tokens":0});
    server.json(a);
    h.send(json!({"do":"send","chat":"aa","text":"hi"}));
    server.sent();
    let mut note = String::new();
    loop {
        let e = h.next();
        if let Some(n) = e["note"].as_str() {
            note = n.into()
        }
        if e.get("message").is_some() {
            assert!(e["message"].get("error").is_none(), "{e}");
            return note;
        }
    }
}
fn look(h: &mut Hub, c: V) -> V {
    let mut c = c;
    c["do"] = "spending".into();
    h.send(c);
    h.wait("spending")
}

#[test]
fn an_answer_is_counted_and_stays_when_its_chat_goes() {
    let server = priced();
    let mut h = server.hub();
    assert_eq!(look(&mut h, json!({}))["total"]["answers"], 0);
    says(&server, &mut h);
    let all = look(&mut h, json!({"days":7}));
    assert_eq!(all["total"]["answers"], 1);
    assert_eq!(all["total"]["input"], 500_000);
    assert_eq!(all["total"]["cost"], 3.);
    assert_eq!(
        (&all["currency"], &all["guessed"]),
        (&json!("EUR"), &json!(0))
    );
    assert_eq!((&all["back"], &all["streak"]), (&json!(7), &json!(1)));
    assert_eq!(all["days"][0]["day"], all["today"]);
    assert_eq!(all["models"][0]["id"], "a/claude-opus-5-6");
    assert_eq!(all["chats"][0]["chat"], "aa");
    // the page has types of its own for it
    serde_json::from_value::<argonaut_protocol::Spending>(all).unwrap();

    h.send(json!({"do":"delete","chat":"aa"}));
    assert_eq!(look(&mut h, json!({}))["total"]["cost"], 3.);
    drop(h);
    // what was said is nowhere in it, and it is there after a restart
    let file = server.root.path().join("state/argonaut/spending.jsonl");
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(!text.contains("yes") && !text.contains("\"hi\""), "{text}");
    assert_eq!(
        look(&mut server.hub(), json!({}))["total"]["output"],
        200_000
    );
}

#[test]
fn nothing_new_begins_after_the_limit_of_a_month() {
    let server = priced();
    let mut h = server.hub();
    let all = look(&mut h, json!({"month":3.5}));
    assert_eq!((&all["limit"], &all["stop"]), (&json!(3.5), &json!(true)));
    let close = says(&server, &mut h);
    assert_eq!(close, "3.00 of the 3.5 for this month are spent");
    let past = says(&server, &mut h);
    assert_eq!(past, "The limit of this month is reached: 6.00 of 3.5");

    // the question comes back, and no server hears of it
    h.send(json!({"do":"send","chat":"aa","text":"one more"}));
    let back = h.wait("back");
    assert!(back.to_string().contains("one more"), "{back}");
    assert!(server.rx.try_recv().is_err());

    // only told, then none at all
    look(&mut h, json!({"stop":false}));
    says(&server, &mut h);
    let all = look(&mut h, json!({"month":null,"stop":true}));
    assert!(all["limit"].is_null());
    says(&server, &mut h);
}
