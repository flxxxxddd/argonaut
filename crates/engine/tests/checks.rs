mod common;
use argonaut_engine::{list, s, verify};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, path::PathBuf, process::Command, time::Duration};

struct Stand {
    server: Server,
    dir: PathBuf,
}
fn use_tool(name: &str, args: V) -> V {
    json!({"content":[{"type":"tool_use","id":format!("c{}", argonaut_engine::token()),"name":name,"input":args}],"stop_reason":"tool_use"})
}
impl Stand {
    fn new() -> (Self, Hub) {
        let server = Server::new("anthropic");
        let dir = server.root.path().join("work");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "").unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["add", "."],
            vec![
                "-c",
                "user.email=t@t",
                "-c",
                "user.name=t",
                "commit",
                "-qm",
                "x",
            ],
        ] {
            assert!(
                Command::new("git")
                    .args(args)
                    .current_dir(&dir)
                    .status()
                    .unwrap()
                    .success()
            )
        }
        std::os::unix::fs::symlink("/usr/bin/git", server.root.path().join("bin/git")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":dir}));
        h.wait("project");
        (Self { server, dir }, h)
    }
    /// Save a check and give its id.
    fn check(&self, h: &mut Hub, label: &str, argv: V) -> V {
        h.send(json!({"do":"verify","chat":"aa","act":"save","check":{"label":label,"argv":argv,"timeout":20}}));
        let rows = h.wait("verify");
        list(&rows["rows"])
            .iter()
            .find(|r| r["label"] == label)
            .unwrap()["id"]
            .clone()
    }
    fn result(&self, h: &Hub, id: &V) -> V {
        loop {
            let v = h.wait("verify");
            let rows = list(&v["rows"]);
            let last = rows.iter().find(|r| r["id"] == *id).unwrap()["last"].clone();
            if rows.iter().all(|r| r["running"] == false) && !last.is_null() {
                return last;
            }
        }
    }
}
#[test]
fn a_check_says_what_state_it_saw() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"verify","chat":"aa"}));
    let v = h.wait("verify");
    // Ideas only: nothing is saved and nothing has run.
    assert!(list(&v["rows"]).is_empty());
    assert!(
        list(&v["offers"])
            .iter()
            .any(|o| o["argv"] == json!(["cargo", "test", "--locked"]))
    );
    let good = t.check(&mut h, "good", json!(["/bin/sh", "-c", "echo fine"]));
    let bad = t.check(
        &mut h,
        "bad",
        json!(["/bin/sh", "-c", "echo broken >&2; exit 3"]),
    );
    h.send(json!({"do":"verify","chat":"aa","act":"run","ids":[good, bad]}));
    let r = t.result(&h, &bad);
    assert_eq!((&r["state"], &r["code"]), (&json!("failed"), &json!(3)));
    assert!(s(&r["output"]).contains("broken"));
    h.send(json!({"do":"verify","chat":"aa"}));
    let fresh = t.result(&h, &good);
    assert_eq!(
        (&fresh["state"], fresh.get("stale")),
        (&json!("passed"), None)
    );
    fs::write(t.dir.join("new.rs"), "x").unwrap();
    h.send(json!({"do":"verify","chat":"aa"}));
    assert_eq!(t.result(&h, &good)["stale"], true);
    // A check that writes although it should not proves nothing about what is there now.
    let writes = t.check(
        &mut h,
        "writes",
        json!(["/bin/sh", "-c", "echo y >> Cargo.toml"]),
    );
    h.send(json!({"do":"verify","chat":"aa","act":"run","ids":[writes]}));
    let r = t.result(&h, &writes);
    assert_eq!((&r["stale"], &r["changed"]), (&json!(true), &json!(true)));
}
#[test]
fn checks_stop_with_their_children_and_respect_plan_mode() {
    let (t, mut h) = Stand::new();
    let mark = t.dir.join("late");
    let slow = t.check(
        &mut h,
        "slow",
        json!([
            "/bin/sh",
            "-c",
            format!("(/bin/sleep 1; echo x > {}) & wait", mark.display())
        ]),
    );
    h.send(json!({"do":"verify","chat":"aa","act":"run","ids":[slow]}));
    h.wait("verify");
    std::thread::sleep(Duration::from_millis(150));
    h.send(json!({"do":"verify","chat":"aa","act":"stop"}));
    assert_eq!(t.result(&h, &slow)["state"], "stopped");
    std::thread::sleep(Duration::from_millis(1100));
    assert!(!mark.exists());
    h.send(json!({"do":"mode","chat":"aa","mode":"plan"}));
    h.send(json!({"do":"verify","chat":"aa","act":"run","ids":[slow]}));
    assert!(s(&h.wait("note")).contains("plan mode"));
    for bad in [
        json!({"label":"x","argv":["sudo","ls"]}),
        json!({"label":"x","argv":"ls"}),
        json!({"label":"x","argv":["ls"],"dir":".."}),
    ] {
        h.send(json!({"do":"verify","chat":"aa","act":"save","check":bad}));
        h.wait("note");
    }
    assert!(verify::revision(t.server.root.path()).is_none());
}
#[test]
fn a_hook_can_stop_a_step_but_not_allow_one() {
    let (t, mut h) = Stand::new();
    let seen = t.dir.join("../seen");
    let save = |h: &mut Hub, event: &str, script: &str, blocking: bool| {
        h.send(json!({"do":"hooks","act":"save","hook":{"event":event,"argv":["/bin/sh","-c",script],"blocking":blocking,"tools":["run_command"]}}));
        list(&h.wait("hooks")["rows"]).last().unwrap().clone()
    };
    let log = format!("/bin/cat >> {}", seen.display());
    let after = save(&mut h, "after_tool", &log, false);
    // Written down only: it does not run yet.
    assert_eq!(after["state"], "review");
    let round = |h: &mut Hub, allow: bool| {
        t.server.json(use_tool(
            "run_command",
            json!({"command":"echo private-words","why":"w"}),
        ));
        h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
        t.server.sent();
        t.server.json(answer("ok"));
        if allow {
            let part = ask(h);
            h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
        }
        let body = t.server.sent().to_string();
        h.wait("message");
        body
    };
    round(&mut h, true);
    assert!(!seen.exists());
    h.send(json!({"do":"hooks","act":"on","id":after["id"],"seal":"wrong"}));
    h.wait("note");
    h.send(json!({"do":"hooks","act":"on","id":after["id"],"seal":after["seal"]}));
    h.wait("hooks");
    // It still has to be allowed by the user, and the hook sees no command text.
    round(&mut h, true);
    let text = fs::read_to_string(&seen).unwrap();
    assert!(text.contains("\"tool\":\"run_command\"") && !text.contains("private-words"));
    let veto = save(&mut h, "before_tool", "exit 1", true);
    h.send(json!({"do":"hooks","act":"on","id":veto["id"],"seal":veto["seal"]}));
    h.wait("hooks");
    let before = t.server.calls();
    assert!(round(&mut h, false).contains("a rule of the user"));
    assert_eq!(t.server.calls(), before);
}
#[test]
fn one_place_of_an_edit_goes_back_and_the_rest_stays() {
    let (t, mut h) = Stand::new();
    let file = t.dir.join("a.txt");
    let lines = |f: &dyn Fn(usize) -> String| (1..=20).map(|n| f(n) + "\n").collect::<String>();
    let plain = lines(&|n| format!("line {n}"));
    fs::write(&file, &plain).unwrap();
    t.server.json(use_tool("write_file", json!({"path":"a.txt","why":"w","content":lines(&|n| if n == 2 || n == 18 { format!("new {n}") } else { format!("line {n}") })})));
    h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
    let part = ask(&h);
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    h.wait("message");
    h.send(json!({"do":"changes","chat":"aa","step":part["id"]}));
    let places = h.wait("changes");
    assert_eq!(list(&places["places"]["rows"]).len(), 2);
    // The user works on, far from the first place.
    let text = fs::read_to_string(&file)
        .unwrap()
        .replace("line 10", "mine");
    fs::write(&file, &text).unwrap();
    h.send(json!({"do":"undo","chat":"aa","step":part["id"],"places":[0],"preview":true}));
    assert_eq!(h.wait("changes")["places"]["undo"]["places"], 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    h.send(json!({"do":"undo","chat":"aa","step":part["id"],"places":[0]}));
    // Recorded as an edit of its own, so it can be taken back too.
    assert_eq!(list(&h.wait("changes")["rows"]).len(), 2);
    let now = fs::read_to_string(&file).unwrap();
    assert!(now.contains("line 2\n") && now.contains("new 18") && now.contains("mine"));
    h.send(json!({"do":"undo","chat":"aa","step":part["id"],"places":[0]}));
    assert!(s(&h.wait("note")).contains("has changed"));
    assert_eq!(fs::read_to_string(&file).unwrap(), now);
}
#[test]
fn only_a_successful_reviewed_recipe_can_be_learned_and_it_expires() {
    let (t, mut h) = Stand::new();
    std::os::unix::fs::symlink("/usr/bin/true", t.server.root.path().join("bin/cargo")).unwrap();
    let id = t.check(
        &mut h,
        "untrusted text is not the fact",
        json!(["cargo", "test", "--locked"]),
    );
    let run = |h: &mut Hub| h.send(json!({"do":"verify","chat":"aa","act":"run","ids":[id]}));
    let facts = |h: &mut Hub| {
        h.send(json!({"do":"memory","chat":"aa"}));
        h.wait("memory")["project"]["facts"].clone()
    };
    run(&mut h);
    let receipt = h.wait("learned");
    t.result(&h, &id);
    let rows = facts(&mut h);
    assert_eq!(rows[0]["id"], receipt["fact"]);
    assert_eq!(rows[0]["used"], true);
    assert!(
        s(&rows[0]["text"]).contains("cargo test --locked")
            && !rows.to_string().contains("untrusted text")
    );
    fs::write(t.dir.join("Cargo.toml"), "changed").unwrap();
    assert_eq!(facts(&mut h)[0]["used"], false);
    h.send(json!({"do":"memory","chat":"aa","act":"change","id":receipt["fact"],"drop":true}));
    h.wait("memory");
    run(&mut h);
    t.result(&h, &id);
    assert!(list(&facts(&mut h)).is_empty());
}
