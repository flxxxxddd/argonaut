//! A file that is named with an `@` goes along with the question.
mod common;
use argonaut_engine::storage::read;
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::fs;

#[test]
fn a_file_that_is_named_goes_along() {
    let server = Server::new("anthropic");
    let root = server.root.path().join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "one\ntwo\nthree\n").unwrap();
    fs::write(root.join("notes.md"), "the plan\n").unwrap();
    fs::write(root.join(".env"), "KEY=private\n").unwrap();
    let outside = server.root.path().join("far.txt");
    fs::write(&outside, "far away\n").unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"project","chat":"aa","path":root}));
    h.wait("project");

    // the first answer waits for the list, the next one has it
    for _ in 0..2 {
        h.send(json!({"do":"paths","chat":"aa","q":"mai"}));
        let p = h.wait("paths");
        assert_eq!(p["q"], "mai");
        assert_eq!(p["found"], json!([{"path":"src/main.rs","near":false}]));
    }
    h.send(json!({"do":"paths","chat":"aa","q":"../fa"}));
    assert_eq!(
        h.wait("paths")["found"],
        json!([{"path":"../far.txt","outside":true}])
    );

    let say = |h: &mut Hub, c: V| {
        server.json(answer("yes"));
        h.send(c);
        h.wait("message");
        server.sent()["messages"].to_string()
    };
    let text = "see @src/main.rs:2, @.env and @../far.txt";
    let sent = say(&mut h, json!({"do":"send","chat":"aa","text":text}));
    assert!(sent.contains("two") && !sent.contains("three"), "{sent}");
    assert!(
        !sent.contains("private") && !sent.contains("far away"),
        "{sent}"
    );
    let sent = say(
        &mut h,
        json!({"do":"send","chat":"aa","text":text,"named":["../far.txt"]}),
    );
    assert!(sent.contains("far away"), "{sent}");

    // what it is changed to counts
    let stored = read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    let id = stored["messages"][2]["id"].clone();
    assert!(stored["messages"][2]["context"][0]["at"].is_string());
    let sent = say(
        &mut h,
        json!({"do":"edit","chat":"aa","id":id,"text":"and @notes.md with @../far.txt?"}),
    );
    assert!(
        sent.contains("the plan") && sent.contains("far away"),
        "{sent}"
    );
}
