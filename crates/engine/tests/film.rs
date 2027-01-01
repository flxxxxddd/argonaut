//! The way the files have gone in a chat, and the way back to any moment of it.
mod common;
use argonaut_engine::{list, s};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, path::PathBuf, process::Command};

struct Stand {
    server: Server,
    dir: PathBuf,
}
fn tool(name: &str, args: V) -> V {
    json!({"content":[{"type":"text","text":format!("now {name}")},
        {"type":"tool_use","id":format!("c{}", argonaut_engine::token()),"name":name,"input":args}],"stop_reason":"tool_use"})
}
fn names(shot: &V) -> Vec<(&str, &str)> {
    let all = list(&shot["files"]).iter();
    all.map(|f| (s(&f["path"]), s(&f["state"]))).collect()
}
impl Stand {
    /// A chat in which everything goes by itself.
    fn new() -> (Self, Hub) {
        let server = Server::new("anthropic");
        let dir = server.root.path().join("work");
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/a.txt"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
        for args in [&["init", "-q"][..], &["add", "."]] {
            let mut git = Command::new("git");
            assert!(git.args(args).current_dir(&dir).status().unwrap().success())
        }
        for name in ["git", "bash", "sed", "mv", "mkdir", "false", "timeout"] {
            common::link(&server.root.path().join("bin"), name)
        }
        let mut h = server.hub();
        h.send(json!({"do":"hello","deltas":false,"tools":true}));
        assert_eq!(h.wait("hello")["film"], true);
        h.send(json!({"do":"fence","on":false}));
        h.wait("config");
        h.send(json!({"do":"project","chat":"aa","path":dir}));
        h.wait("project");
        h.send(json!({"do":"trust","chat":"aa","on":true}));
        h.wait("trusted");
        (Self { server, dir }, h)
    }
    fn ask(&self, h: &mut Hub, text: &str, steps: &[(&str, V)]) -> V {
        for (name, args) in steps {
            self.server.json(tool(name, args.clone()))
        }
        self.server.json(answer("done"));
        h.send(json!({"do":"send","chat":"aa","text":text,"mode":"agent"}));
        let m = h.wait("message")["message"].clone();
        for _ in 0..steps.len() {
            self.server.sent();
        }
        m
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap()
    }
}
fn film(h: &mut Hub, more: V) -> V {
    let mut c = json!({"do":"film","chat":"aa"});
    c.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    h.send(c);
    h.wait("film")
}

#[test]
fn every_step_is_shown_and_any_of_them_can_be_gone_back_to() {
    let (t, mut h) = Stand::new();
    let edit = |old: &str, new: &str| json!({"path":"src/a.txt","old":old,"new":new,"why":"w"});
    let m = t.ask(
        &mut h,
        "change it",
        &[
            ("edit_file", edit("one", "1")),
            (
                "run_command",
                json!({"command":"sed s/two/2/ src/a.txt > a && mv a src/a.txt; mkdir new; echo b > new/b.txt; echo said",
                    "why":"c"}),
            ),
            ("read_file", json!({"path":"src/a.txt"})),
            ("run_command", json!({"command":"false","why":"it fails"})),
        ],
    );
    // the command tells what it has left
    let left = &m["parts"][3]["changed"];
    assert_eq!(left["count"], 2, "{m}");
    assert_eq!(left["files"][0]["path"], "new/b.txt");
    t.server.sent();
    t.ask(&mut h, "and more", &[("edit_file", edit("three", "3"))]);
    t.server.sent();

    let all = film(&mut h, json!({}));
    let shots = list(&all["shots"]);
    let kinds: Vec<_> = shots.iter().map(|x| s(&x["kind"])).collect();
    assert_eq!(kinds, ["edit", "command", "command", "edit"], "{all}");
    assert_eq!(names(&shots[0]), [("src/a.txt", "changed")]);
    assert_eq!(
        names(&shots[1]),
        [("new/b.txt", "new"), ("src/a.txt", "changed")]
    );
    assert_eq!(shots[1]["output"], "said");
    assert_eq!(shots[1]["say"], "now run_command");
    assert_eq!((&shots[2]["code"], names(&shots[2]).len()), (&json!(1), 0));
    let asks: Vec<_> = list(&all["asks"]).iter().map(|a| s(&a["text"])).collect();
    assert_eq!(asks, ["change it", "and more"]);
    assert!(shots[3]["at"].as_u64() >= all["asks"][1]["at"].as_u64());

    // a frame has the whole file, before and after
    let id = &shots[1]["files"][1]["id"];
    let got = film(&mut h, json!({"frames":[id, "ffff"]}));
    assert!(got["shots"].is_null());
    let diff = s(&got["frames"][0]["diff"]);
    assert!(
        diff.contains(" 1\n-two\n+2\n three\n four\n five\n"),
        "{diff}"
    );
    assert!(!s(&got["frames"][1]["problem"]).is_empty());

    // somebody writes in another place of it, and one goes back to after the first step
    fs::write(t.dir.join("src/a.txt"), "1\n2\n3\nfour\nfive, mine\n").unwrap();
    let to = &shots[0]["id"];
    let plan = film(&mut h, json!({"back":to,"preview":true}))["back"].clone();
    let how = |v: &V| -> Vec<(String, String)> {
        let all = list(&v["files"]).iter();
        all.map(|f| (s(&f["path"]).into(), s(&f["how"]).into()))
            .collect()
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        how(&plan),
        [pair("new/b.txt", "goes"), pair("src/a.txt", "joined")]
    );
    assert_eq!((&plan["done"], &plan["stay"]), (&json!(false), &json!(0)));
    assert!(t.dir.join("new/b.txt").exists(), "it was only looked at");
    let went = film(&mut h, json!({"back":to}));
    assert_eq!(went["back"]["done"], true, "{went}");
    assert_eq!(t.read("src/a.txt"), "1\ntwo\nthree\nfour\nfive, mine\n");
    assert!(!t.dir.join("new").exists(), "its folder is empty and goes");

    // that is a step too, and there is a way forward again
    let shots = list(&went["shots"]);
    assert_eq!(shots.len(), 5);
    assert_eq!((&shots[4]["kind"], &shots[4]["to"]), (&json!("back"), to));
    let end = film(&mut h, json!({"back":shots[3]["id"]}));
    assert_eq!(end["back"]["done"], true, "{end}");
    assert_eq!(t.read("src/a.txt"), "1\n2\n3\nfour\nfive, mine\n");
    assert_eq!(t.read("new/b.txt"), "b\n");

    // whoever worked there hears of it, once
    for more in [true, false] {
        t.ask(&mut h, "go on", &[]);
        let body = t.server.sent().to_string();
        let last = body.rfind("go on").unwrap();
        let first = body.find("put these files back").is_some();
        assert!(first, "{body}");
        assert_eq!(
            body[..last].matches("put these files back").count()
                + body[last..].matches("put these files back").count(),
            1,
            "{more}"
        );
    }
}
#[test]
fn what_was_written_in_between_goes_only_when_it_has_to() {
    let (t, mut h) = Stand::new();
    let edit = |old: &str, new: &str| {
        [(
            "edit_file",
            json!({"path":"src/a.txt","old":old,"new":new,"why":"w"}),
        )]
    };
    t.ask(&mut h, "one", &edit("one", "1"));
    t.server.sent();
    // the line of the agent is written anew by hand, and the agent goes on from there
    fs::write(t.dir.join("src/a.txt"), "ONE\ntwo\nthree\nfour\nfive\n").unwrap();
    t.ask(&mut h, "two", &edit("five", "5"));
    let back = film(&mut h, json!({"back":"","preview":true}))["back"].clone();
    assert_eq!(back["files"][0]["how"], "over", "{back}");
    let went = film(&mut h, json!({"back":""}));
    assert_eq!(t.read("src/a.txt"), "one\ntwo\nthree\nfour\nfive\n");
    // it is not lost
    let shots = list(&went["shots"]);
    film(&mut h, json!({"back":shots[1]["id"]}));
    assert_eq!(t.read("src/a.txt"), "ONE\ntwo\nthree\nfour\n5\n");
}
#[test]
fn what_can_not_go_back_is_said_before() {
    let (t, mut h) = Stand::new();
    t.ask(
        &mut h,
        "change it",
        &[
            (
                "edit_file",
                json!({"path":"src/a.txt","old":"one","new":"1","why":"w"}),
            ),
            (
                "write_file",
                json!({"path":"b.txt","content":"b\n","why":"w"}),
            ),
        ],
    );
    t.server.sent();
    // the very same line was changed
    fs::write(t.dir.join("src/a.txt"), "mine\ntwo\nthree\nfour\nfive\n").unwrap();
    let back = film(&mut h, json!({"back":""}))["back"].clone();
    assert_eq!((&back["done"], &back["stay"]), (&json!(false), &json!(1)));
    assert!(t.dir.join("b.txt").exists(), "nothing was done yet");
    let back = film(&mut h, json!({"back":"","leave":true}))["back"].clone();
    assert_eq!(back["done"], true);
    assert!(!t.dir.join("b.txt").exists());
    assert!(t.read("src/a.txt").starts_with("mine\n"));
    // an edit that was taken back has a moment of its own
    let back = film(&mut h, json!({"back":"no such one"}))["back"].clone();
    assert!(!s(&back["problem"]).is_empty());
}
#[test]
fn a_step_that_was_taken_back_is_a_step_as_well() {
    let (t, mut h) = Stand::new();
    t.ask(
        &mut h,
        "change it",
        &[(
            "edit_file",
            json!({"path":"src/a.txt","old":"one","new":"1","why":"w"}),
        )],
    );
    t.server.sent();
    let shots = film(&mut h, json!({}))["shots"].clone();
    h.send(json!({"do":"undo","chat":"aa","steps":[shots[0]["id"]]}));
    h.wait("changes");
    let all = film(&mut h, json!({}));
    let shots = list(&all["shots"]);
    assert_eq!(shots.len(), 2);
    assert_eq!(shots[1]["kind"], "undo");
    let id = &shots[1]["files"][0]["id"];
    let got = film(&mut h, json!({"frames":[id]}));
    assert!(s(&got["frames"][0]["diff"]).contains("-1\n+one\n"), "{got}");
    // and forward again, to after the edit
    let went = film(&mut h, json!({"back":shots[0]["id"]}));
    assert_eq!(went["back"]["done"], true, "{went}");
    assert!(t.read("src/a.txt").starts_with("1\n"));
}
