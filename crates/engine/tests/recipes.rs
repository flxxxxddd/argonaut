//! Questions that are kept: their files, those of a project, and those of Claude Code.
mod common;
use common::server::*;
use serde_json::{Value as V, json};
use std::fs;

fn names(v: &V) -> Vec<(&str, &str)> {
    let rows = v["rows"].as_array().unwrap().iter();
    rows.map(|r| (r["name"].as_str().unwrap(), r["from"].as_str().unwrap()))
        .collect()
}
#[test]
fn a_question_is_kept_by_its_name() {
    let server = Server::new("anthropic");
    let home = server.root.path();
    let root = home.join("project");
    fs::create_dir_all(root.join(".claude/commands/more")).unwrap();
    fs::write(
        root.join(".claude/commands/review.md"),
        "---\ndescription: look at it\nargument-hint: [file]\n---\nReview $ARGUMENTS",
    )
    .unwrap();
    fs::write(root.join(".claude/commands/more/ship.md"), "Ship it").unwrap();
    fs::write(home.join("private.md"), "not yours").unwrap();
    std::os::unix::fs::symlink(
        home.join("private.md"),
        root.join(".claude/commands/out.md"),
    )
    .unwrap();
    let mut h = server.hub();
    let ask = |more: V| {
        let mut c = json!({"do":"recipes","chat":"","project":root});
        c.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        c
    };
    h.send(ask(json!({})));
    let r = h.wait("recipes");
    assert_eq!(names(&r), [("review", "project"), ("ship", "project")]);
    assert_eq!(r["rows"][0]["text"], "Review {file}");
    assert_eq!(r["rows"][0]["about"], "look at it");

    // one of the user counts more than one of the project
    let text = "Look at {file} for {what}";
    h.send(ask(
        json!({"act":"save","was":"","name":"Review","text":text,"fresh":true}),
    ));
    let r = h.wait("recipes");
    assert_eq!((&r["saved"], &r["problem"]), (&json!("review"), &json!("")));
    assert_eq!(names(&r), [("review", "yours"), ("ship", "project")]);
    assert_eq!(r["rows"][0]["text"], text);
    assert_eq!(r["rows"][0]["fresh"], true);
    let file = r["rows"][0]["path"].as_str().unwrap();
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        format!("---\nchat: new\n---\n{text}\n")
    );

    // a name is there once, and another name leaves nothing behind
    h.send(ask(
        json!({"act":"save","was":"","name":"review","text":"x"}),
    ));
    assert!(
        h.wait("recipes")["problem"]
            .as_str()
            .unwrap()
            .contains("already")
    );
    h.send(ask(
        json!({"act":"save","was":"review","name":"look","text":"x"}),
    ));
    let r = h.wait("recipes");
    assert_eq!(names(&r)[0], ("look", "yours"));
    assert_eq!(r["rows"][0]["fresh"], false);
    assert!(!fs::exists(file).unwrap());
    h.send(ask(json!({"act":"drop","name":"look"})));
    assert_eq!(names(&h.wait("recipes")).len(), 2);
    h.send(ask(json!({"act":"drop","name":"../config"})));
    assert!(!h.wait("recipes")["problem"].as_str().unwrap().is_empty());
}
