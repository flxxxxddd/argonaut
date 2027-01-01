mod common;
use argonaut_engine::{ask as asking, edits, export, list, policy::*, s, storage::*, typed};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
    process::Command,
};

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
        fs::create_dir_all(dir.join("src")).unwrap();
        for args in [
            vec!["init", "-q"],
            vec!["config", "user.email", "t@t"],
            vec!["config", "user.name", "t"],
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
        fs::write(dir.join("src/a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(dir.join(".env"), "KEY=private-value\n").unwrap();
        fs::write(server.root.path().join("outside.txt"), "outside\n").unwrap();
        symlink("../outside.txt", dir.join("link.txt")).unwrap();
        symlink("/usr/bin/git", server.root.path().join("bin/git")).unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","deltas":false,"tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":dir.join("src")}));
        // The nearest repository, not the folder that was clicked.
        assert_eq!(
            h.wait("project")["root"],
            json!(dir.canonicalize().unwrap())
        );
        (Self { server, dir }, h)
    }
    fn stored(&self) -> V {
        read(self.server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
    }
    fn go(&self, h: &mut Hub, mode: &str) {
        h.send(json!({"do":"send","chat":"aa","text":"hi","mode":mode}));
        h.wait("dialog");
    }
    /// What the model got back for its last call.
    fn told(&self) -> V {
        let body = self.server.sent();
        list(&body["messages"]).last().unwrap()["content"][0].clone()
    }
}
fn question(h: &Hub) -> V {
    loop {
        let live = h.wait("live");
        if let Some(p) = list(&live["message"]["parts"]).last()
            && p["state"] == "question"
        {
            return p.clone();
        }
    }
}
#[test]
fn reads_stay_in_the_project() {
    let (t, mut h) = Stand::new();
    for (name, args, part) in [
        (
            "read_file",
            json!({"path":"src/a.txt","offset":2,"limit":1}),
            "2  two",
        ),
        ("list_directory", json!({}), "src/"),
        ("search_files", json!({"pattern":"**/*.txt"}), "src/a.txt"),
        ("grep", json!({"pattern":"thr.e"}), "src/a.txt:3: three"),
        ("git_status", json!({}), "?? src/"),
    ] {
        t.server.json(use_tool(name, args));
        t.server.json(answer("ok"));
        t.go(&mut h, "ask");
        let m = h.wait("message")["message"].clone();
        assert_eq!(m["parts"][0]["name"], name);
        t.server.sent();
        let told = t.told();
        assert!(s(&told["content"]).contains(part), "{name} {told}");
        assert_eq!(told["is_error"], false);
    }
    // A search does not bring keys along, and a link does not lead out for free.
    assert!(
        !typed::read("grep", &json!({"pattern":"private-value"}), &t.dir)
            .unwrap()
            .contains("private-value")
    );
    for path in ["link.txt", "../outside.txt", ".env"] {
        t.server.json(use_tool("read_file", json!({"path":path})));
        t.go(&mut h, "ask");
        let part = ask(&h);
        t.server.json(answer("ok"));
        h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":false}));
        h.wait("message");
        t.server.sent();
        assert_eq!(t.told()["content"], "The user refused this.");
    }
    // Its own settings hold the keys. Nobody is even asked, also not by way of a link.
    let own = t.server.root.path().join("cfg/argonaut/config.json");
    let copy = own.with_file_name("config.json.old");
    fs::copy(&own, &copy).unwrap();
    symlink(&own, t.dir.join("plain.txt")).unwrap();
    for path in [own.to_str().unwrap(), copy.to_str().unwrap(), "plain.txt"] {
        for name in ["read_file", "grep"] {
            let args = json!({"path":path,"pattern":"key"});
            t.server.json(use_tool(name, args));
            t.server.json(answer("ok"));
            t.go(&mut h, "agent");
            h.wait("message");
            t.server.sent();
            let told = t.told();
            assert!(s(&told["content"]).starts_with("Refused"), "{path} {told}");
        }
    }
}
#[test]
fn what_is_trusted_does_not_flash_its_buttons() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    t.server.json(use_tool(
        "edit_file",
        json!({"path":"src/a.txt","old":"one","new":"x","why":"w"}),
    ));
    t.server.json(answer("ok"));
    t.go(&mut h, "agent");
    loop {
        let v = h.next();
        assert!(!v.to_string().contains(r#""state":"ask""#), "{v}");
        if v.get("message").is_some() {
            break;
        }
    }
    assert!(
        fs::read_to_string(t.dir.join("src/a.txt"))
            .unwrap()
            .contains('x')
    );
}
/// The button for it was there once, and pressing it did nothing.
#[test]
fn trust_goes_on_with_the_step_it_was_given_for() {
    let (t, mut h) = Stand::new();
    let root = t.server.root.path();
    let read = |h: &mut Hub, chat: &str, path: PathBuf| {
        t.server.json(use_tool("read_file", json!({"path":path})));
        h.send(json!({"do":"send","chat":chat,"text":"hi","mode":"agent"}));
        ask(h)
    };
    // A fence stands around the commands of a project: what is outside is asked for each time.
    let part = read(&mut h, "aa", root.join("outside.txt"));
    assert_eq!(
        (&part["reach"], &part["plain"]),
        (&json!("outside"), &V::Null)
    );
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    h.wait("message");
    t.server.sent();
    t.server.sent();

    // Without one the chat is trusted with its files as well, from this very step on.
    let part = read(&mut h, "bb", root.join("outside.txt"));
    assert_eq!(part["plain"], true);
    t.server.json(answer("ok"));
    h.send(json!({"do":"trust","chat":"bb","on":true}));
    assert!(h.wait("message")["message"]["error"].is_null());
    t.server.sent();
    assert!(s(&t.told()["content"]).contains("outside"));
    t.server.json(use_tool(
        "read_file",
        json!({"path":root.join("outside.txt")}),
    ));
    t.server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"bb","text":"again","mode":"agent"}));
    while h.wait("message")["message"]["took"].is_null() {}
    t.server.sent();
    t.server.sent();
    // Keys are not a thing of trust.
    let part = read(&mut h, "bb", t.dir.join(".env"));
    assert_eq!((&part["reach"], &part["plain"]), (&json!("keys"), &V::Null));
}
#[test]
fn a_folder_is_private_for_where_it_is_and_not_for_its_name() {
    for (path, is) in [
        ("/home/u/.config/argonaut/config.json", true),
        ("/home/u/.local/state/shell-ai/chats/a.json", true),
        ("/home/u/Projects/argonaut/install.json", false),
        ("/home/u/.ssh/known_hosts", true),
        ("/home/u/Projects/app/.env", true),
    ] {
        assert_eq!(sensitive(path.as_ref()), is, "{path}")
    }
}
#[test]
fn modes_hold_against_trust() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    for mode in ["ask", "plan", "chat"] {
        for (name, args) in [
            ("run_command", json!({"command":"touch x","why":"w"})),
            (
                "write_file",
                json!({"path":"new.txt","content":"x","why":"w"}),
            ),
            (
                "edit_file",
                json!({"path":"src/a.txt","old":"one","new":"x","why":"w"}),
            ),
        ] {
            t.server.json(use_tool(name, args));
            t.server.json(answer("ok"));
            t.go(&mut h, mode);
            let m = h.wait("message")["message"].clone();
            assert_eq!(m["parts"][0]["state"], "refused");
            let offered = t.server.sent();
            assert!(
                !list(&offered["tools"]).iter().any(|d| d["name"] == name),
                "{mode} {name}"
            );
            assert!(s(&t.told()["content"]).contains("not allowed"));
        }
    }
    assert_eq!(t.server.calls(), "");
    assert!(!t.dir.join("new.txt").exists());
    assert_eq!(
        fs::read_to_string(t.dir.join("src/a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    h.send(json!({"do":"send","chat":"aa","text":"alone","mode":"autonomous"}));
    assert_eq!(h.wait("back")["text"], "alone");
    // A legacy client cannot show these tools and is not offered them.
    drop(h);
    let mut h = t.server.hub();
    t.server.json(answer("ok"));
    t.go(&mut h, "agent");
    h.wait("message");
    assert_eq!(list(&t.server.sent()["tools"]).len(), 1);
}
#[test]
fn an_edit_is_what_was_shown_and_can_be_undone() {
    let (t, mut h) = Stand::new();
    let file = t.dir.join("src/a.txt");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let edit = || {
        use_tool(
            "edit_file",
            json!({"path":"src/a.txt","old":"two","new":"2","why":"w"}),
        )
    };
    t.server.json(edit());
    t.go(&mut h, "agent");
    let part = ask(&h);
    assert!(s(&part["diff"]).contains("-two\n+2\n"));
    assert_eq!(part["change"]["added"], 1);
    // Someone saves the file while the diff is on the screen.
    fs::write(&file, "one\ntwo\nmine\n").unwrap();
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    h.wait("message");
    t.server.sent();
    assert!(s(&t.told()["content"]).contains("Nothing was written"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\nmine\n");
    let mut steps = vec![];
    for (old, new) in [("two", "2"), ("mine", "3")] {
        t.server.json(use_tool(
            "edit_file",
            json!({"path":"src/a.txt","old":old,"new":new,"why":"w"}),
        ));
        t.server.json(answer("ok"));
        t.go(&mut h, "agent");
        let part = ask(&h);
        steps.push(part["id"].clone());
        h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
        h.wait("message");
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n2\n3\n");
    // all that this chat has written, as one change
    let git = |more: V| {
        let mut c = json!({"do":"git","chat":"aa","project":"","against":"chat"});
        let (all, more) = (c.as_object_mut().unwrap(), more.as_object().unwrap());
        all.extend(more.clone());
        c
    };
    h.send(git(json!({})));
    let files = h.wait("git")["files"].clone();
    assert_eq!(list(&files).len(), 1);
    assert_eq!(
        (&files[0]["path"], &files[0]["added"], &files[0]["removed"]),
        (&json!("src/a.txt"), &json!(2), &json!(2))
    );
    h.send(git(json!({"act":"diff","path":"src/a.txt"})));
    let diff = h.wait("gitDiff")["diff"].clone();
    assert!(s(&diff).contains(" one\n-two\n-mine\n+2\n+3\n"), "{diff}");
    h.send(git(json!({"act":"diff","path":"../outside.txt"})));
    assert!(h.wait("gitDiff")["problem"].is_string());
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let undo = |h: &mut Hub, steps: &V, preview: bool| {
        h.send(json!({"do":"undo","chat":"aa","steps":steps,"preview":preview}));
        list(&h.wait("changes")["undo"]["rows"])
            .iter()
            .map(|r| s(&r["result"]).to_owned())
            .collect::<Vec<_>>()
    };
    // Taking back only the older one would throw the newer one away.
    assert_eq!(undo(&mut h, &json!([steps[0]]), false), ["conflict"]);
    assert_eq!(undo(&mut h, &json!(steps), true), ["ready", "ready"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n2\n3\n");
    assert_eq!(undo(&mut h, &json!(steps), false), ["undone", "undone"]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\nmine\n");
    assert_eq!(undo(&mut h, &json!(steps), false), ["undone", "undone"]);
    // Files nobody has shown stay out of the repository.
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&t.dir)
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&status.stdout).contains("argonaut"));
}
#[test]
fn edits_refuse_what_is_unclear() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a");
    fs::write(&file, "x\r\nx\r\n").unwrap();
    let plan = |args: V| edits::Edit::plan("edit_file", &args, &file).map(|e| e.diff);
    assert!(
        plan(json!({"old":"x","new":"y"}))
            .unwrap_err()
            .contains("2 times")
    );
    assert!(
        plan(json!({"old":"nope","new":"y"}))
            .unwrap_err()
            .contains("not in the file")
    );
    // Line ends of the file win over those of the model.
    assert!(
        plan(json!({"old":"x\nx","new":"y\nz"}))
            .unwrap()
            .contains("+y\r\n+z\r\n")
    );
    fs::write(&file, [0, 159, 1]).unwrap();
    assert!(plan(json!({"old":"x","new":"y"})).is_err());
    // A new file under a link that leads outside is outside.
    let root = dir.path().join("p");
    fs::create_dir(&root).unwrap();
    symlink(dir.path(), root.join("up")).unwrap();
    let scope = Scope {
        root: Some(root.canonicalize().unwrap()),
        home: "/nonexistent".into(),
        settings: "/nonexistent/config.json".into(),
    };
    assert!(!scope.place("up/new.txt").unwrap().inside);
    assert!(scope.place("deep/../../new.txt").is_err());
    assert!(scope.place("deep/er/new.txt").unwrap().inside);
    assert!(Scope::project(dir.path(), dir.path()).is_err());
    assert!(sensitive(&root.join("id_ed25519")) && sensitive(&root.join(".env.local")));
    assert!(!sensitive(&root.join(".env.example")) && !sensitive(&root.join("main.rs")));
}
#[test]
fn questions_are_answered_once() {
    let (t, mut h) = Stand::new();
    let ask = json!({"why":"w","questions":[{"id":"scope","title":"Что обновить?","type":"multiple","max":2,"allow_other":true,"options":[{"id":"hub","label":"Hub","recommended":true},{"id":"quick","label":"Quick"}]},{"id":"name","title":"Name?","type":"text","required":false}]});
    t.server.json(use_tool("ask_user", ask.clone()));
    t.go(&mut h, "agent");
    let part = question(&h);
    // On the disk before the user sees it, and the model is not asked meanwhile.
    assert_eq!(t.stored()["messages"][1]["parts"][0]["state"], "question");
    t.server.sent();
    assert!(t.server.rx.try_recv().is_err());
    let reply = |rev: u64, sel: V| json!({"do":"answer","chat":"aa","step":part["id"],"revision":rev,"answers":[{"id":"scope","selected":sel}]});
    for bad in [
        reply(2, json!(["hub"])),
        reply(1, json!([])),
        reply(1, json!(["other"])),
        reply(1, json!(["hub", "hub"])),
    ] {
        h.send(bad);
        assert!(h.wait("decided")["error"].is_string());
    }
    // A follow-up is not an answer.
    h.send(json!({"do":"send","chat":"aa","text":"hub","followup":true}));
    while h.wait("live")["message"].get("queued").is_none() {}
    assert!(t.server.rx.try_recv().is_err());
    t.server.json(answer("ok"));
    h.send(reply(1, json!(["hub", "quick"])));
    assert!(h.wait("decided")["error"].is_null());
    h.send(reply(1, json!(["quick"])));
    assert!(h.wait("decided")["error"].is_string());
    h.wait("message");
    let body = t.server.sent();
    let texts = body.to_string();
    assert!(
        texts.contains("\\\"labels\\\":[\\\"Hub\\\",\\\"Quick\\\"]")
            && texts.contains("not a permission")
    );
    // Asked before a restart, answered after it.
    t.server.json(use_tool("ask_user", ask));
    t.go(&mut h, "agent");
    let part = question(&h);
    let draft = json!({"at":1,"rows":{"scope":{"selected":["hub"],"other":""},"name":{"selected":[],"other":"draft-only"}}});
    h.send(json!({"do":"reply-draft","chat":"aa","step":part["id"],"revision":1,"draft":draft}));
    drop(h);
    let mut h = t.server.hub();
    h.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(h.wait("dialog")["reply"]["draft"], draft);
    assert!(
        !export::render(&t.stored(), "json", true)
            .unwrap()
            .contains("draft-only")
    );
    t.server.sent();
    t.server.json(answer("ok"));
    h.send(json!({"do":"answer","chat":"aa","step":part["id"],"cancel":true}));
    h.wait("message");
    assert!(s(&t.told()["content"]).contains("not consent"));
    assert!(!t.stored().to_string().contains("draft-only"));
}
#[test]
fn malformed_questions_never_reach_the_screen() {
    let one = |q: V| asking::questions(&json!({"questions":[q]}));
    let opts = json!([{"id":"a","label":"A"},{"id":"b","label":"B"}]);
    assert!(one(json!({"id":"q","title":"t","type":"single","options":opts})).is_ok());
    for bad in [
        json!({"id":"q","title":"t","type":"single","options":[{"id":"a","label":"A"}]}),
        json!({"id":"q","title":"t","type":"single","options":[{"id":"a","label":"A"},{"id":"a","label":"B"}]}),
        json!({"id":"q","title":"t","type":"html","options":opts}),
        json!({"id":"q","title":"What is your API key?","type":"text"}),
        json!({"id":"q w","title":"t","type":"text"}),
        json!({"id":"q","title":"x".repeat(400),"type":"text"}),
    ] {
        assert!(one(bad.clone()).is_err(), "{bad}")
    }
    assert!(asking::questions(&json!({"questions":[]})).is_err());
    assert!(
        asking::plan(&json!({"goal":"g","steps":[{"id":"1","text":"t","after":["9"]}]})).is_err()
    );
}
#[test]
fn a_plan_runs_only_after_its_shown_revision_is_approved() {
    let (t, mut h) = Stand::new();
    let plan = json!({"goal":"rename","steps":[{"id":"1","text":"edit a","files":["src/a.txt"]},{"id":"2","text":"test","after":["1"]}],"verification":["cat"]});
    // Without its fence a trusted chat runs commands as it always did.
    h.send(json!({"do":"fence","on":false}));
    h.wait("fence");
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    t.server.json(use_tool("propose_plan", plan.clone()));
    t.go(&mut h, "plan");
    let part = question(&h);
    let choose = |c: &str, p: &V| json!({"do":"plan","chat":"aa","step":p["id"],"choice":c,"revision":p["args"]["revision"],"digest":p["args"]["digest"]});
    let mut edited = plan.clone();
    edited["steps"][0]["text"] = json!("edit a, carefully");
    let mut c = choose("edit", &part);
    c["plan"] = edited;
    h.send(c);
    let second = question(&h);
    assert_eq!(second["args"]["revision"], 2);
    assert_eq!(second["revisions"][0]["revision"], 1);
    h.send(choose("approve", &part));
    assert!(s(&h.wait("decided")["error"]).contains("has changed"));
    fs::write(t.dir.join("src/a.txt"), "changed\n").unwrap();
    h.send(choose("approve", &second));
    assert!(s(&h.wait("decided")["error"]).contains("Files of this plan"));
    fs::write(t.dir.join("src/a.txt"), "one\ntwo\nthree\n").unwrap();
    // Nothing ran up to here, whatever was clicked.
    assert_eq!(t.server.calls(), "");
    t.server.sent();
    assert!(t.server.rx.try_recv().is_err());
    t.server.json(use_tool(
        "run_command",
        json!({"command":"do it","why":"w"}),
    ));
    t.server.json(answer("done"));
    h.send(choose("approve", &second));
    h.send(choose("approve", &second));
    h.wait("message");
    let body = t.server.sent();
    let last = list(&body["messages"]).last().unwrap().to_string();
    assert!(last.contains("approved plan, revision 2") && last.contains("carefully"));
    assert!(
        list(&body["tools"])
            .iter()
            .any(|d| d["name"] == "edit_file")
    );
    assert_eq!(t.server.calls(), "do it\n");
    let messages = t.stored()["messages"].clone();
    assert_eq!(
        list(&messages).iter().filter(|m| m["auto"] == true).count(),
        1
    );
    assert_eq!(messages[2]["plan"]["digest"], second["args"]["digest"]);
}
#[test]
fn leaving_or_staying_runs_nothing() {
    let (t, mut h) = Stand::new();
    let plan = json!({"goal":"g","steps":[{"id":"1","text":"t"}]});
    for (choice, restart) in [("stay", false), ("exit", false), ("exit", true)] {
        t.server.json(use_tool("propose_plan", plan.clone()));
        t.go(&mut h, "plan");
        let part = question(&h);
        t.server.sent();
        if restart {
            drop(h);
            h = t.server.hub()
        }
        if choice == "stay" {
            t.server.json(answer("ok"))
        }
        h.send(json!({"do":"plan","chat":"aa","step":part["id"],"choice":choice,"text":"smaller","revision":1,"digest":part["args"]["digest"]}));
        if choice == "stay" {
            h.wait("message");
            let body = t.server.sent();
            assert!(body.to_string().contains("asks for changes: smaller"));
            assert!(
                !list(&body["tools"])
                    .iter()
                    .any(|d| d["name"] == "run_command")
            )
        } else {
            // The composer leaves plan mode too.
            assert_eq!(h.wait("dialog")["mode"], "agent");
            assert!(t.server.rx.try_recv().is_err());
            assert!(
                s(&list(&t.stored()["messages"]).last().unwrap()["note"])
                    .contains("nothing was run")
            )
        }
    }
    assert_eq!(t.server.calls(), "");
}
#[test]
fn a_branch_outlives_its_parent_and_an_export_hides_keys() {
    let (t, mut h) = Stand::new();
    let note = t.server.root.path().join("note.txt");
    fs::write(&note, "attached").unwrap();
    t.server
        .json(answer("use sk-abcdefghijklmnop1234 and password: hunter22"));
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.send(json!({"do":"send","chat":"aa","text":"hi","files":[note]}));
    let m = h.wait("message")["message"].clone();
    h.send(json!({"do":"fork","chat":"aa","id":m["id"]}));
    let new = h.wait("dialog");
    assert_eq!(new["trusted"], false);
    let path = s(&new["messages"][0]["files"][0]["path"]).to_owned();
    h.send(json!({"do":"delete","chat":"aa"}));
    h.wait("chats");
    assert_eq!(fs::read_to_string(&path).unwrap(), "attached");
    for format in ["md", "json"] {
        h.send(json!({"do":"export","chat":new["id"],"format":format}));
        let file = h.wait("exported")["path"].clone();
        let text = fs::read_to_string(s(&file)).unwrap();
        assert!(
            text.contains("(hidden)") && !text.contains("sk-abcdef") && !text.contains("hunter22")
        );
        assert!(!text.contains(&path));
        assert_eq!(
            fs::metadata(s(&file)).unwrap().permissions().mode() & 0o77,
            0
        );
    }
    assert_eq!(
        export::redact("a normal sentence about tokens"),
        "a normal sentence about tokens"
    );
}
#[test]
fn shortened_steps_can_be_looked_up() {
    let messages = json!([{"id":"u1","role":"user","text":"Порт сервера 8080"},{"id":"a1","role":"assistant","parts":[{"type":"tool","id":"d1","told":"the whole output"}]}]);
    let m = messages.as_array().unwrap();
    assert!(typed::history(m, "d1").contains("the whole output"));
    assert!(typed::history(m, "СЕРВЕРА порт").contains("8080"));
    assert!(typed::history(m, "absent").contains("nothing found"));
    // what a search has found is not found by the next one, but its id still leads there
    let again = json!([{"id":"a2","role":"assistant","parts":[{"type":"tool","id":"d2","name":"history_search","told":"Порт сервера 8080"}]}]);
    let all = || m.iter().chain(list(&again));
    assert_eq!(typed::history(all(), "порт").matches("8080").count(), 1);
    assert!(typed::history(all(), "d2").contains("8080"));
}
#[test]
fn the_composer_mode_belongs_to_its_chat() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"mode","chat":"aa","mode":"plan"}));
    drop(h);
    let mut h = t.server.hub();
    h.send(json!({"do":"open","chat":"aa"}));
    let shown = h.wait("dialog");
    assert_eq!(shown["mode"], "plan");
    assert_eq!(shown["project"], json!(t.dir.canonicalize().unwrap()));
    // Choosing a mode sends nothing.
    assert!(t.server.rx.try_recv().is_err());
}

fn checkpoint_store() -> (tempfile::TempDir, Paths) {
    let root = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: root.path().into(),
        config: root.path().join("cfg"),
        state: root.path().join("state"),
    };
    store(&paths.config, &json!({})).unwrap();
    (root, paths)
}
fn quota(paths: &Paths, value: V) {
    store(&paths.config, &json!({"agent":{"checkpointBytes":value}})).unwrap();
}
fn write_plan(paths: &Paths, name: &str, data: &str) -> edits::Edit {
    edits::Edit::plan(
        "write_file",
        &json!({"content":data}),
        &paths.home.join(name),
    )
    .unwrap()
}
#[test]
fn checkpoint_limit_is_rechecked_after_approval() {
    let (t, mut h) = Stand::new();
    t.server.json(use_tool(
        "edit_file",
        json!({"path":"src/a.txt","old":"two","new":"2","why":"w"}),
    ));
    t.go(&mut h, "agent");
    let part = ask(&h);
    let root = t.server.root.path();
    let config = root.join("cfg/argonaut/config.json");
    let mut cfg = read(&config).unwrap();
    cfg["agent"]["checkpointBytes"] = json!(0);
    store(&config, &cfg).unwrap();
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    h.wait("message");
    t.server.sent();
    let reply = t.told();
    assert_eq!(reply["is_error"], true);
    assert!(s(&reply["content"]).contains("Checkpoint limit"));
    assert_eq!(
        fs::read_to_string(t.dir.join("src/a.txt")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert!(!root.join("state/argonaut/checkpoints").exists());
    h.send(json!({"do":"copies"}));
    let report = h.wait("copies");
    assert_eq!(report["limitBytes"], 0);
    assert_eq!(report["bytes"], 0);
}
#[test]
fn checkpoint_limit_includes_orphans_and_atomic_metadata_across_chats() {
    let (_root, paths) = checkpoint_store();
    let report = || edits::copies(&paths, &|_| false, None);
    // Same-size paths, step IDs and content give the exact byte boundary of the next edit.
    write_plan(&paths, "one/file", "abc")
        .apply(&paths, "aa", "a1")
        .unwrap();
    let dir = edits::folder(&paths, "aa");
    let mut prepared = read(dir.join("a1.json")).unwrap();
    prepared["state"] = json!("prepared");
    let first = report()["bytes"].as_u64().unwrap();
    let peak = first + prepared.to_string().len() as u64;
    fs::write(dir.join("orphan.before"), [0; 31]).unwrap();
    fs::write(dir.join(".tmp"), [0; 23]).unwrap();
    let used = first + 54;
    assert_eq!(report()["bytes"], used);
    let edit = write_plan(&paths, "two/file", "abc");
    quota(&paths, json!(used + peak - 1));
    assert!(
        edit.apply(&paths, "bb", "b1")
            .unwrap_err()
            .contains("Checkpoint limit")
    );
    assert!(!paths.home.join("two").exists());
    assert!(!edits::folder(&paths, "bb").exists());
    assert_eq!(report()["bytes"], used);
    quota(&paths, json!(used + peak));
    edit.apply(&paths, "bb", "b1").unwrap();
    assert_eq!(report()["limitBytes"], used + peak);
    assert_eq!(report()["bytes"], used + first);
    assert_eq!(report()["count"], 2);
    assert_eq!(fs::read(dir.join("orphan.before")).unwrap(), [0; 31]);
}
#[test]
fn checkpoint_limit_serializes_competing_chats() {
    let (_root, paths) = checkpoint_store();
    quota(&paths, json!(10_000));
    let start = std::sync::Barrier::new(8);
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..8)
            .map(|i| {
                let (start, paths) = (&start, &paths);
                scope.spawn(move || {
                    let chat = format!("a{i}");
                    let edit = write_plan(paths, &chat, &"x".repeat(8192));
                    start.wait();
                    let result = edit.apply(paths, &chat, "aa");
                    if let Err(e) = &result {
                        assert!(e.contains("Checkpoint limit"), "{e}");
                        assert!(!edits::folder(paths, &chat).exists());
                    }
                    assert_eq!(edit.path.exists(), result.is_ok());
                    result.is_ok()
                })
            })
            .collect();
        assert_eq!(
            jobs.into_iter()
                .filter_map(|j| j.join().unwrap().then_some(()))
                .count(),
            1
        );
    });
    let report = edits::copies(&paths, &|_| false, None);
    assert_eq!(report["count"], 1);
    assert!(report["bytes"].as_u64().unwrap() <= 10_000);
}
#[test]
fn checkpoint_limit_blocks_hunks_and_entire_undo_selection_before_writes() {
    let (_root, paths) = checkpoint_store();
    let orig = "x".repeat(4096);
    for (name, step) in [("one", "a1"), ("two", "a2")] {
        fs::write(paths.home.join(name), &orig).unwrap();
        write_plan(&paths, name, "changed")
            .apply(&paths, "aa", step)
            .unwrap();
    }
    let usage = || {
        edits::copies(&paths, &|_| false, None)["bytes"]
            .as_u64()
            .unwrap()
    };
    let used = usage();
    let dir = edits::folder(&paths, "aa");
    // Enough to atomically mark one record undone, but not both in sequence.
    let mut marked = read(dir.join("a1.json")).unwrap();
    marked["state"] = json!("undone");
    marked["undone_at"] = json!(argonaut_engine::millis());
    quota(&paths, json!(used + marked.to_string().len() as u64));
    for dry in [true, false] {
        assert!(
            edits::undo_hunks(&paths, "aa", "a1", &[json!(0)], dry)
                .unwrap_err()
                .contains("Checkpoint limit")
        );
        let rows = edits::undo(&paths, "aa", &[json!("a1"), json!("a2")], dry);
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter()
                .all(|r| r["result"] == "failed" && s(&r["error"]).contains("Checkpoint limit"))
        );
        assert_eq!(usage(), used);
        for name in ["one", "two"] {
            assert_eq!(
                fs::read_to_string(paths.home.join(name)).unwrap(),
                "changed"
            );
        }
    }
    quota(&paths, V::Null);
    edits::undo_hunks(&paths, "aa", "a1", &[json!(0)], false).unwrap();
    assert_eq!(fs::read_to_string(paths.home.join("one")).unwrap(), orig);
    assert_eq!(edits::copies(&paths, &|_| false, None)["count"], 3);
}
#[test]
fn checkpoint_limit_fails_closed_on_invalid_config_and_unsafe_storage() {
    let (_root, paths) = checkpoint_store();
    let edit = write_plan(&paths, "file", "data");
    for bad in [json!(-1), json!("1000"), json!(1.5), json!(false), json!(0)] {
        quota(&paths, bad);
        assert!(edit.apply(&paths, "aa", "a1").is_err());
    }
    fs::remove_file(&paths.config).unwrap();
    assert!(edit.apply(&paths, "aa", "a1").is_err());
    assert!(!paths.state.join("checkpoints").exists());
    quota(&paths, json!(1_000_000));
    let dir = edits::folder(&paths, "bb");
    fs::create_dir_all(&dir).unwrap();
    symlink(&paths.home, dir.join("link")).unwrap();
    assert!(edit.apply(&paths, "aa", "a1").is_err());
    assert!(edits::copies(&paths, &|_| false, None)["error"].is_string());
    assert!(!edit.path.exists());
    assert!(!edits::folder(&paths, "aa").exists());
}
#[test]
fn copies_for_undo_go_only_when_told_and_only_old_ones() {
    let (_root, paths) = checkpoint_store();
    let put = |chat: &str, step: &str, at: u64| {
        let dir = argonaut_engine::edits::folder(&paths, chat);
        std::fs::create_dir_all(&dir).unwrap();
        argonaut_engine::storage::store(
            &dir.join(format!("{step}.json")),
            &json!({"step":step,"at":at}),
        )
        .unwrap();
        std::fs::write(dir.join(format!("{step}.before")), "old").unwrap();
    };
    put("aa", "a1", 1);
    put("aa", "a2", 100);
    put("bb", "b1", 1);
    let copies = |before| argonaut_engine::edits::copies(&paths, &|id| id == "bb", before);
    assert_eq!(copies(None)["count"], 3);
    let done = copies(Some(50));
    // The chat that works right now keeps all of its own.
    assert_eq!((&done["count"], &done["gone"]), (&json!(2), &json!(1)));
    let dir = argonaut_engine::edits::folder(&paths, "aa");
    assert!(!dir.join("a1.before").exists() && dir.join("a2.before").exists());
}
#[test]
fn checkpoint_settings_never_combine_a_limit_and_a_purge() {
    let (_t, mut h) = Stand::new();
    h.send(json!({"do":"copies","limitBytes":0}));
    assert_eq!(h.wait("copies")["limitBytes"], 0);
    h.send(json!({"do":"copies","days":1,"limitBytes":1000}));
    h.wait("note");
    h.send(json!({"do":"copies"}));
    assert_eq!(h.wait("copies")["limitBytes"], 0);
    h.send(json!({"do":"copies","limitBytes":null}));
    assert!(h.wait("copies")["limitBytes"].is_null());
}
#[test]
fn a_plan_cannot_escape_its_scope_or_reask_an_unchanged_proposal() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    let proposal = |step: &str, n: u64| {
        use_tool(
            "propose_exit_plan",
            json!({"revision":n,"rationale":"ready","next":"change a","plan":{"goal":"rename","steps":[{"id":"a","text":step,"files":["src/a.txt"]}]}}),
        )
    };
    t.server.json(proposal("first", 1));
    t.go(&mut h, "plan");
    t.server.sent();
    let first = question(&h);
    assert_eq!(first["args"]["scope"], json!(t.dir));
    assert!(first["args"]["run"].is_string());
    let choose = |p: &V, choice: &str| json!({"do":"plan","chat":"aa","step":p["id"],"choice":choice,"revision":p["args"]["revision"],"digest":p["args"]["digest"]});
    t.server.json(proposal("first", 2));
    h.send(choose(&first, "stay"));
    t.server.sent();
    t.server.json(proposal("revised", 2));
    assert!(t.server.sent().to_string().contains("declined"));
    let next = question(&h);
    assert_eq!(first["args"]["planId"], next["args"]["planId"]);
    t.server.json(use_tool(
        "write_file",
        json!({"path":"unapproved.txt","content":"wrong"}),
    ));
    h.send(choose(&next, "approve"));
    assert_eq!(h.wait("message")["message"]["halt"], "scope");
    assert!(!t.dir.join("unapproved.txt").exists());
    h.send(json!({"do":"resume","chat":"aa"}));
    assert!(s(&h.wait("note")).contains("revised plan"));
}
#[test]
fn export_preview_is_read_only_redacted_and_bound_to_the_reviewed_content() {
    let (t, mut h) = Stand::new();
    t.server
        .json(answer(&format!("password: secret12 {}", "я".repeat(5000))));
    t.go(&mut h, "agent");
    h.wait("message");
    h.send(json!({"do":"export","chat":"aa","format":"json","preview":true}));
    let a = h.wait("exportPreview");
    assert!(!s(&a["text"]).contains("secret12"));
    assert!(a["end"].as_u64() < a["bytes"].as_u64());
    h.send(json!({"do":"export","chat":"aa","format":"json","preview":true,"seal":a["seal"],"offset":a["end"]}));
    let b = h.wait("exportPreview");
    let full = format!("{}{}", s(&a["text"]), s(&b["text"]));
    assert!(serde_json::from_str::<V>(&full).is_ok());
    h.send(json!({"do":"rename","chat":"aa","title":"updated"}));
    h.send(json!({"do":"export","chat":"aa","format":"json","seal":a["seal"]}));
    assert!(s(&h.wait("note")).contains("changed"));
    assert!(!t.server.root.path().join("state/argonaut/exports").exists());
    let data = json!({"messages":[{"role":"assistant","parts":[{"type":"thinking","text":"internal"},{"type":"tool","args":{"password":"raw"},"output":"private"}]}]});
    let rendered = export::render(&data, "json", false).unwrap();
    for key in ["internal", "raw", "private"] {
        assert!(!rendered.contains(key));
    }
}
