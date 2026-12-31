//! How a chat gets its name.
mod common;
use argonaut_engine::{list, s};
use common::{Hub, server::*};
use serde_json::json;

fn title(h: &Hub, id: &str) -> String {
    let rows = h.wait("chats");
    let row = list(&rows).iter().find(|r| r["id"] == id).unwrap();
    s(&row["title"]).to_owned()
}
/// Until its name is this one: the list comes several times with each answer.
fn called(h: &Hub, id: &str, name: &str) {
    while title(h, id) != name {}
}
fn asked(t: &Server) -> String {
    let sent = t.sent();
    let text = &sent["messages"][0]["content"];
    text.as_str()
        .map_or_else(|| s(&text[0]["text"]).to_owned(), str::to_owned)
}
#[test]
fn a_greeting_is_no_subject_and_a_branch_has_a_name_of_its_own() {
    let t = Server::new("anthropic");
    let mut h = t.hub();
    t.json(answer("Hello!"));
    t.json(answer("-"));
    h.send(json!({"do":"send","chat":"","text":"yo"}));
    let id = s(&h.wait("dialog")["id"]).to_owned();
    t.sent();
    let first = asked(&t);
    assert!(first.contains("Question: yo") && first.contains("Answer: Hello!"));
    assert!(!first.contains("goes on from"));

    t.json(answer("The fan is dusty."));
    t.json(answer("\"Loud fans\""));
    h.send(json!({"do":"send","chat":id,"text":"why are my fans loud?"}));
    t.sent();
    let second = asked(&t);
    assert!(second.contains("Question: yo") && second.contains("Question: why are my fans loud?"));
    called(&h, &id, "Loud fans");

    // it has one now
    t.json(answer("With air."));
    h.send(json!({"do":"send","chat":id,"text":"how do I clean them?"}));
    let last = loop {
        let m = h.wait("message")["message"].clone();
        if list(&m["parts"]).iter().any(|p| p["text"] == "With air.") {
            break m;
        }
    };
    t.sent();
    h.send(json!({"do":"fork","chat":id,"id":last["id"]}));
    let new = s(&h.wait("dialog")["id"]).to_owned();
    called(&h, &new, "Loud fans, branch");
    t.json(answer("Then a larger one."));
    t.json(answer("A new cooler"));
    h.send(json!({"do":"send","chat":new,"text":"and if I buy a new cooler?"}));
    t.sent();
    let own = asked(&t);
    assert!(own.contains("another chat, \"Loud fans\""), "{own}");
    assert!(own.contains("Question: and if I buy") && !own.contains("why are my fans loud?"));
    called(&h, &new, "A new cooler");
    assert!(t.rx.try_recv().is_err(), "nobody asked for a name again");
}
#[test]
fn a_name_that_was_given_stays() {
    let t = Server::new("anthropic");
    let mut h = t.hub();
    t.json(answer("Hello!"));
    send(&mut h);
    h.wait("message");
    t.sent();
    assert!(
        t.rx.recv_timeout(std::time::Duration::from_millis(400))
            .is_err()
    );
}
