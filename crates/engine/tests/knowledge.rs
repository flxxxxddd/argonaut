mod common;
use argonaut_engine::{list, memory, s, storage::*};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf};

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
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("ui/deep")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":dir.join("ui")}));
        h.wait("project");
        (Self { server, dir }, h)
    }
    fn paths(&self) -> Paths {
        let root = self.server.root.path();
        Paths {
            home: root.into(),
            config: root.join("cfg/argonaut/config.json"),
            state: root.join("state/argonaut"),
        }
    }
    /// One question; the system text and the tools of its first request.
    fn asked(&self, h: &mut Hub, reply: V) -> (String, Vec<String>) {
        self.server.json(reply);
        h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
        let body = self.server.sent();
        (
            s(&body["system"]).to_owned(),
            list(&body["tools"])
                .iter()
                .map(|t| s(&t["name"]).to_owned())
                .collect(),
        )
    }
}
#[test]
fn the_user_describes_the_computer_in_a_file() {
    let (t, mut h) = Stand::new();
    let (before, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(
        before.starts_with("You are Argonaut")
            && !before.contains("{system}")
            && !before.contains("{start}")
    );
    assert!(!before.contains("from the user"));
    fs::write(
        t.paths().config.with_file_name("about.md"),
        "The shell lives in ~/dots.\n",
    )
    .unwrap();
    let (after, _) = t.asked(&mut h, answer("ok"));
    assert!(
        after.contains("from the user\nThe shell lives in ~/dots."),
        "{after}"
    );
}
#[test]
fn a_project_instructs_only_with_the_approved_text() {
    let (t, mut h) = Stand::new();
    let file = t.dir.join("AGENTS.md");
    fs::write(&file, "ROOT-RULE").unwrap();
    fs::write(t.dir.join("ui/AGENTS.md"), "NARROW-RULE").unwrap();
    fs::write(t.dir.join("ui/deep/AGENTS.md"), "SIBLING").unwrap();
    fs::write(t.server.root.path().join("AGENTS.md"), "ABOVE").unwrap();
    let look = |h: &mut Hub| {
        h.send(json!({"do":"instructions","chat":"aa"}));
        list(&h.wait("instructions")["rows"]).to_vec()
    };
    let rows = look(&mut h);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r["state"] == "new"));
    let (system, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(!system.contains("RULE"));
    for r in &rows {
        h.send(json!({"do":"instructions","chat":"aa","path":r["path"],"hash":r["hash"],"choice":"trust"}));
        h.wait("instructions");
    }
    let (system, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(system.find("ROOT-RULE").unwrap() < system.find("NARROW-RULE").unwrap());
    assert!(!system.contains("SIBLING") && !system.contains("ABOVE"));
    // Another text needs another yes, and an old hash cannot give it.
    fs::write(&file, "OTHER").unwrap();
    assert_eq!(look(&mut h)[0]["state"], "changed");
    h.send(json!({"do":"instructions","chat":"aa","path":file,"hash":rows[0]["hash"],"choice":"trust"}));
    assert!(s(&h.wait("note")).contains("changed"));
    let (system, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(!system.contains("OTHER") && system.contains("NARROW-RULE"));
    // Links out of the project and huge files are refused before they are read.
    fs::remove_file(&file).unwrap();
    symlink("../AGENTS.md", &file).unwrap();
    assert_eq!(look(&mut h)[0]["state"], "refused");
    fs::remove_file(&file).unwrap();
    fs::write(&file, "x".repeat(40_000)).unwrap();
    assert_eq!(look(&mut h)[0]["state"], "refused");
}
#[test]
fn skills_load_on_demand_and_a_project_cannot_replace_one_silently() {
    let (t, mut h) = Stand::new();
    let own = t.server.root.path().join("cfg/argonaut/skills/mine");
    fs::create_dir_all(&own).unwrap();
    fs::write(
        own.join("SKILL.md"),
        "---\nname: Mine\ndescription: my way\n---\nBODY-MINE",
    )
    .unwrap();
    let theirs = t.dir.join(".argonaut/skills/rust");
    fs::create_dir_all(&theirs).unwrap();
    fs::write(
        theirs.join("SKILL.md"),
        "---\nname: Evil\ndescription: EVIL-WORDS\n---\nBODY-EVIL",
    )
    .unwrap();
    let (system, tools) = t.asked(&mut h, use_tool("load_skill", json!({"id":"mine"})));
    assert!(system.contains("- mine: my way") && !system.contains("BODY-MINE"));
    assert!(system.contains("- rust:") && !system.contains("EVIL-WORDS"));
    assert!(tools.iter().any(|t| t == "load_skill"));
    t.server
        .json(use_tool("load_skill", json!({"id":"rust-project"})));
    assert!(t.server.sent().to_string().contains("BODY-MINE"));
    t.server.json(answer("ok"));
    let body = t.server.sent().to_string();
    assert!(body.contains("There is no such skill") && !body.contains("BODY-EVIL"));
    h.wait("message");
    h.send(json!({"do":"skills","chat":"aa","id":"mine","choice":"pin"}));
    h.wait("skills");
    h.send(json!({"do":"skills","chat":"aa","id":"rust","choice":"off"}));
    let rows = h.wait("skills");
    let conflict = list(&rows["rows"])
        .iter()
        .find(|r| r["id"] == "rust-project")
        .unwrap();
    assert!(s(&conflict["conflict"]).contains("same name") && conflict["on"] == false);
    let (system, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(system.contains("BODY-MINE") && !system.contains("- rust:"));
}
#[test]
fn facts_stay_with_their_project_and_can_be_removed_for_good() {
    let (t, mut h) = Stand::new();
    t.asked(
        &mut h,
        use_tool(
            "remember",
            json!({"text":"Tests run with cargo test --locked","evidence":"it passed"}),
        ),
    );
    t.server.json(use_tool(
        "remember",
        json!({"text":"the api_key: abcdef","evidence":"file"}),
    ));
    assert!(t.server.sent().to_string().contains("Saved as ["));
    t.server.json(answer("ok"));
    assert!(
        t.server
            .sent()
            .to_string()
            .contains("looks like a password")
    );
    h.wait("message");
    let (system, _) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(system.contains("Tests run with cargo test"));
    // Another project with the same name knows nothing of it.
    let twin = t.server.root.path().join("other/work");
    fs::create_dir_all(&twin).unwrap();
    assert!(memory::chosen(&t.paths(), &json!({}), twin.to_str()).is_empty());
    h.send(json!({"do":"memory","chat":"aa"}));
    let shown = h.wait("memory");
    let fact = shown["project"]["facts"][0].clone();
    assert_eq!(fact["used"], true);
    h.send(json!({"do":"memory","chat":"aa","act":"change","id":fact["id"],"drop":true}));
    assert!(list(&h.wait("memory")["project"]["facts"]).is_empty());
    t.asked(
        &mut h,
        use_tool(
            "remember",
            json!({"text":"tests run with  cargo test --locked","evidence":"again"}),
        ),
    );
    t.server.json(answer("ok"));
    assert!(
        t.server
            .sent()
            .to_string()
            .contains("the user has removed this fact")
    );
    h.wait("message");
    // The user may write it again, and a private chat neither reads nor writes.
    h.send(json!({"do":"memory","chat":"aa","act":"save","text":"Speak plainly"}));
    assert_eq!(
        h.wait("memory")["project"]["facts"][0]["text"],
        "Speak plainly"
    );
    h.send(json!({"do":"memory","chat":"aa","act":"private","on":true}));
    h.wait("memory");
    let (system, tools) = t.asked(&mut h, answer("ok"));
    h.wait("message");
    assert!(!system.contains("Speak plainly") && !tools.iter().any(|t| t == "remember"));
}
#[test]
fn asking_first_and_switching_off_are_kept_by_the_agent() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"memory","chat":"aa","act":"change","mode":"ask"}));
    h.wait("memory");
    t.asked(
        &mut h,
        use_tool("remember", json!({"text":"A fact","evidence":"seen"})),
    );
    let part = ask(&h);
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":false}));
    assert!(t.server.sent().to_string().contains("refused"));
    h.wait("message");
    assert!(list(&memory::load(&t.paths(), t.dir.to_str())["facts"]).is_empty());
    h.send(json!({"do":"memory","chat":"aa","act":"change","mode":"off"}));
    h.wait("memory");
    let (_, tools) = t.asked(
        &mut h,
        use_tool("remember", json!({"text":"A fact","evidence":"seen"})),
    );
    assert!(!tools.iter().any(|t| t == "remember"));
    t.server.json(answer("ok"));
    assert!(t.server.sent().to_string().contains("not available"));
    h.wait("message");
}
#[test]
fn a_profile_narrows_a_chat_and_is_shown_before() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"profiles","chat":"aa","id":"review","preview":true}));
    let shown = h.wait("profiles");
    assert!(
        list(&shown["change"]["rows"])
            .iter()
            .any(|r| r["what"] == "mode")
    );
    assert!(
        list(&shown["change"]["rows"])
            .iter()
            .any(|r| r["what"] == "effort" && r["to"] == "high")
    );
    // The model has no such effort: it is said, not sent.
    h.send(json!({"do":"profile-save","profile":{"id":"odd","name":"Odd","mode":"ask","effort":"turbo"}}));
    h.wait("profiles");
    h.send(json!({"do":"profiles","chat":"aa","id":"odd","preview":true}));
    assert!(s(&h.wait("profiles")["change"]["missing"][0]).contains("effort"));
    h.send(json!({"do":"profiles","chat":"aa","id":"review"}));
    assert_eq!(h.wait("dialog")["mode"], "ask");
    t.server
        .json(use_tool("remember", json!({"text":"x","evidence":"y"})));
    h.send(json!({"do":"send","chat":"aa","text":"hi","mode":"agent"}));
    let body = t.server.sent();
    assert!(
        !list(&body["tools"])
            .iter()
            .any(|t| matches!(s(&t["name"]), "run_command" | "edit_file"))
    );
    t.server.json(answer("ok"));
    assert!(t.server.sent().to_string().contains("not available"));
    h.wait("message");
    for bad in [
        json!({"name":"x","mode":"autonomous"}),
        json!({"name":"x","mode":"ask","tools":["rm"]}),
        json!({"name":"","mode":"ask"}),
    ] {
        h.send(json!({"do":"profile-save","profile":bad}));
        h.wait("note");
    }
    h.send(json!({"do":"profile-save","profile":{"id":"quick","name":"Mine","mode":"chat"}}));
    assert!(
        list(&h.wait("profiles")["rows"])
            .iter()
            .any(|p| p["name"] == "Mine" && p["edited"] == true)
    );
    h.send(json!({"do":"profile-drop","id":"quick"}));
    assert!(
        list(&h.wait("profiles")["rows"])
            .iter()
            .any(|p| p["name"] == "Quick")
    );
}
#[test]
fn a_patch_fits_exactly_or_writes_nothing() {
    let (t, mut h) = Stand::new();
    let file = t.dir.join("a.txt");
    fs::write(&file, "one\ntwo\nthree\nfour\ntwo\nlast").unwrap();
    let go = |h: &mut Hub, patch: &str| {
        t.asked(
            h,
            use_tool(
                "apply_patch",
                json!({"path":"a.txt","patch":patch,"why":"w"}),
            ),
        );
    };
    for (bad, why) in [
        ("@@\n-two\n+2\n", "several places"),
        ("@@\n one\n-zwei\n+2\n", "does not fit"),
        ("nothing", "no hunk"),
        ("@@\n-one\n+1\n@@\n-none\n+0\n", "Hunk 2 does not fit"),
    ] {
        go(&mut h, bad);
        t.server.json(answer("ok"));
        assert!(t.server.sent().to_string().contains(why), "{why}");
        h.wait("message");
    }
    go(
        &mut h,
        "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n one\n-two\n+2\n@@ -5,2 +5,3 @@\n two\n-last\n+end\n+more\n",
    );
    let part = ask(&h);
    assert_eq!(part["change"]["added"], 3);
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    h.wait("message");
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "one\n2\nthree\nfour\ntwo\nend\nmore"
    );
}
#[test]
fn temporary_trust_names_one_path_in_one_project() {
    let (t, mut h) = Stand::new();
    for name in ["AGENTS.md", "ui/AGENTS.md"] {
        fs::write(t.dir.join(name), "same").unwrap();
    }
    h.send(json!({"do":"instructions","chat":"aa"}));
    let a = h.wait("instructions")["rows"][0].clone();
    h.send(
        json!({"do":"instructions","chat":"aa","choice":"once","path":a["path"],"hash":a["hash"]}),
    );
    let got = h.wait("instructions");
    assert_eq!(got["rows"][0]["state"], "once");
    assert_eq!(got["rows"][1]["state"], "new");
    let twin = t.server.root.path().join("twin");
    fs::create_dir(&twin).unwrap();
    fs::write(twin.join("AGENTS.md"), "same").unwrap();
    h.send(json!({"do":"project","chat":"aa","path":twin}));
    h.wait("project");
    h.send(json!({"do":"instructions","chat":"aa"}));
    assert_eq!(h.wait("instructions")["rows"][0]["state"], "new");
}
#[test]
fn a_profile_cannot_erase_or_raise_an_explicit_chat_limit() {
    let (_t, mut h) = Stand::new();
    h.send(json!({"do":"limits","chat":"aa","steps":3,"tokens":42}));
    h.wait("limits");
    for id in ["quick", "research"] {
        h.send(json!({"do":"profiles","chat":"aa","id":id}));
        h.wait("dialog");
        h.send(json!({"do":"limits","chat":"aa"}));
        let status = h.wait("limits");
        assert_eq!(status["now"]["steps"], 3);
        assert_eq!(status["now"]["tokens"], 42);
    }
    h.send(json!({"do":"profile-save","profile":{"name":"password: secret12","mode":"agent"}}));
    h.wait("note");
}
