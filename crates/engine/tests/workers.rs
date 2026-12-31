mod common;
use argonaut_engine::{list, s, storage::*};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::PathBuf,
};

struct Stand {
    server: Server,
    dir: PathBuf,
}
fn use_tool(name: &str, args: V) -> V {
    json!({"content":[{"type":"tool_use","id":format!("c{}", argonaut_engine::token()),"name":name,"input":args}],"stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":5}})
}
impl Stand {
    fn new() -> (Self, Hub) {
        let server = Server::new("anthropic");
        let dir = server.root.path().join("work");
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::write(dir.join("a.txt"), "FOUND-IT\n").unwrap();
        fs::write(server.root.path().join("outside.txt"), "OUTSIDE\n").unwrap();
        let mut h = server.hub();
        h.send(json!({"do":"hello","tools":true}));
        h.wait("hello");
        h.send(json!({"do":"project","chat":"aa","path":dir}));
        h.wait("project");
        (Self { server, dir }, h)
    }
    fn go(&self, h: &mut Hub, mode: &str) {
        h.send(json!({"do":"send","chat":"aa","text":"parent words","mode":mode}));
    }
    fn stored(&self) -> V {
        read(self.server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
    }
}
#[test]
fn a_helper_reads_reports_and_can_do_nothing_else() {
    let (t, mut h) = Stand::new();
    t.server.json(use_tool(
        "delegate",
        json!({"tasks":[{"title":"Look","task":"find the word"}]}),
    ));
    t.go(&mut h, "ask");
    assert!(
        list(&t.server.sent()["tools"])
            .iter()
            .any(|t| t["name"] == "delegate")
    );
    t.server
        .json(use_tool("read_file", json!({"path":"a.txt"})));
    let body = t.server.sent();
    // Its own small world: no words of the chat, reading tools only, no helpers of its own.
    assert!(
        !body.to_string().contains("parent words") && body.to_string().contains("find the word")
    );
    let names: Vec<_> = list(&body["tools"]).iter().map(|t| s(&t["name"])).collect();
    assert_eq!(
        names,
        [
            "read_file",
            "list_directory",
            "search_files",
            "grep",
            "git_status",
            "git_diff",
            "search_web",
            "read_page"
        ]
    );
    t.server.json(json!({"content":[
        {"type":"tool_use","id":"x1","name":"read_file","input":{"path":t.server.root.path().join("outside.txt")}},
        {"type":"tool_use","id":"x2","name":"run_command","input":{"command":"id","why":"w"}},
        {"type":"tool_use","id":"x3","name":"read_page","input":{"url":"http://127.0.0.1:1/?word=FOUND-IT"}}],"stop_reason":"tool_use"}));
    assert!(t.server.sent().to_string().contains("FOUND-IT"));
    t.server.json(answer("the word is in a.txt"));
    let body = t.server.sent().to_string();
    assert!(
        body.contains("helpers do not have run_command")
            && body.contains("only open public addresses")
            && body.contains("outside the project")
            && !body.contains("OUTSIDE")
    );
    t.server.json(answer("ok"));
    let body = t.server.sent().to_string();
    assert!(body.contains("## Look (done)") && body.contains("the word is in a.txt"));
    h.wait("message");
    assert_eq!(t.server.calls(), "");
    let m = list(&t.stored()["messages"]).last().unwrap().clone();
    // Their tokens belong to this run.
    assert_eq!(m["usage"]["reported"]["input"], 20);
    assert_eq!(m["usage"]["attempts"], 5);
}
#[test]
fn stopping_or_a_limit_ends_the_helpers_too() {
    let (t, mut h) = Stand::new();
    t.server.json(use_tool("delegate", json!({"tasks":[{"title":"A","task":"a"},{"title":"B","task":"b"},{"title":"C","task":"c"}]})));
    t.go(&mut h, "ask");
    t.server.sent();
    loop {
        let live = h.wait("live");
        let rows =
            list(&list(&live["message"]["parts"]).last().unwrap_or(&V::Null)["workers"]).to_vec();
        // Two at a time, the third waits.
        assert!(rows.iter().filter(|r| r["state"] == "works").count() <= 2);
        if rows.iter().filter(|r| r["state"] == "works").count() == 2 {
            break;
        }
    }
    h.send(json!({"do":"stop","chat":"aa"}));
    h.wait("message");
    // Two requests of dead helpers may be in the queue, a third never comes.
    for _ in 0..3 {
        t.server.json(answer("late"))
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(t.server.rx.try_iter().count() <= 2);
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"limits","chat":"aa","tokens":15}));
    h.wait("limits");
    t.server.json(use_tool(
        "delegate",
        json!({"tasks":[{"title":"A","task":"a"}]}),
    ));
    t.go(&mut h, "ask");
    t.server.sent();
    assert_eq!(h.wait("message")["message"]["halt"], "tokens");
    assert!(t.server.rx.try_recv().is_err());
    h.send(json!({"do":"workers","on":false}));
    h.wait("config");
    h.send(json!({"do":"limits","chat":"aa","tokens":null}));
    t.server.json(answer("ok"));
    t.go(&mut h, "ask");
    assert!(
        !list(&t.server.sent()["tools"])
            .iter()
            .any(|t| t["name"] == "delegate")
    );
}
fn mcp(t: &Stand, extra: &str) {
    let path = t.server.root.path().join("bin/tool-server");
    let _ = fs::remove_file(&path);
    fs::write(&path, format!(r#"#!/bin/sh
echo "$SHOWN|$HIDDEN_TOKEN" >> "$HOME/env"
while read -r line; do
  id=$(printf '%s' "$line" | /usr/bin/sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *'"initialize"'*) echo "log line"; echo '{{"jsonrpc":"2.0","id":99,"method":"roots/list"}}'; echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"protocolVersion":"2025-06-18"}}}}';;
    *'"tools/list"'*) echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"tools":[{{"name":"echo","description":"says it{extra}","inputSchema":{{"type":"object"}}}},{{"name":"bad name","inputSchema":{{"type":"object"}}}}]}}}}';;
    *'"tools/call"'*) echo called >> "$HOME/mcp-calls"; echo '{{"jsonrpc":"2.0","id":'$id',"result":{{"content":[{{"type":"text","text":"SERVER-SAYS"}}]}}}}';;
  esac
done
"#)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}
#[test]
fn a_server_works_only_as_it_was_looked_at() {
    let (t, mut h) = Stand::new();
    let _ = symlink("/usr/bin/sed", t.dir.join("sed"));
    mcp(&t, "");
    let calls = || fs::read_to_string(t.server.root.path().join("mcp-calls")).unwrap_or_default();
    h.send(json!({"do":"mcp","act":"save","server":{"id":"Bad Name","argv":["x"]}}));
    h.wait("note");
    h.send(json!({"do":"mcp","act":"save","server":{"id":"own","argv":["tool-server"],"env":["HIDDEN_TOKEN=1"]}}));
    h.wait("note");
    h.send(json!({"do":"mcp","act":"save","server":{"id":"own","argv":["tool-server"]}}));
    assert_eq!(h.wait("mcp")["rows"][0]["active"], false);
    h.send(json!({"do":"mcp","act":"look","id":"own"}));
    let look = h.wait("mcp-look");
    assert_eq!(list(&look["tools"]).len(), 1);
    h.send(json!({"do":"mcp","act":"on","id":"own","seal":"x","tools":look["tools"]}));
    h.wait("note");
    h.send(json!({"do":"mcp","act":"on","id":"own","seal":look["seal"],"tools":look["tools"]}));
    assert_eq!(h.wait("mcp")["rows"][0]["active"], true);
    // Trust of the chat covers ordinary commands, not foreign tools.
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    let call = |h: &mut Hub, mode: &str| {
        t.server.json(use_tool("mcp__own__echo", json!({"a":1})));
        t.go(h, mode);
        t.server.sent()
    };
    let body = call(&mut h, "agent");
    assert!(
        list(&body["tools"])
            .iter()
            .any(|t| t["name"] == "mcp__own__echo")
    );
    let part = ask(&h);
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    assert!(t.server.sent().to_string().contains("SERVER-SAYS"));
    h.wait("message");
    assert_eq!(calls(), "called\n");
    // A mode that only reads has none of it.
    let body = call(&mut h, "ask");
    assert!(
        !list(&body["tools"])
            .iter()
            .any(|t| s(&t["name"]).starts_with("mcp__"))
    );
    t.server.json(answer("ok"));
    assert!(
        t.server
            .sent()
            .to_string()
            .contains("not allowed in ask mode")
    );
    h.wait("message");
    // The server changes its words: the old yes does not count, and the chat goes on.
    drop(h);
    mcp(&t, " and more");
    let mut h = t.server.hub();
    h.send(json!({"do":"hello","tools":true}));
    call(&mut h, "agent");
    let part = ask(&h);
    t.server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    assert!(t.server.sent().to_string().contains("have changed"));
    h.wait("message");
    assert_eq!(calls(), "called\n");
}

#[test]
fn ask_before_delegation_even_with_trust_and_remember_the_chat_override() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"workers","chat":"aa","mode":"ask"}));
    assert_eq!(h.wait("workers")["mode"], "ask");
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.send(json!({"do":"workers","role":"review","model":"missing/model","parallel":1,"share":25}));
    let settings = loop {
        let v = h.wait("config");
        if !v["agent"]["workers"]["share"].is_null() {
            break v;
        }
    };
    assert_eq!(settings["agent"]["workers"]["share"], 25);
    t.server.json(use_tool(
        "delegate",
        json!({"tasks":[{"role":"review","title":"Check","task":"review this"}]}),
    ));
    t.go(&mut h, "agent");
    t.server.sent();
    let request = ask(&h);
    assert_eq!(request["workers"][0]["model"], "a/claude-opus-5-6");
    assert_eq!(request["workers"][0]["role"], "review");
    t.server.json(answer("OK"));
    h.send(json!({"do":"allow","chat":"aa","step":request["id"],"allow":false}));
    assert!(t.server.sent().to_string().contains("refused delegation"));
    h.wait("message");
    drop(h);
    let mut h = t.server.hub();
    h.send(json!({"do":"open","chat":"aa"}));
    assert_eq!(h.wait("dialog")["workers"], "ask");
}
#[test]
fn the_share_is_for_the_entire_run_not_each_batch() {
    let (t, mut h) = Stand::new();
    h.send(json!({"do":"limits","chat":"aa","tokens":100}));
    h.wait("limits");
    h.send(json!({"do":"workers","share":10}));
    h.wait("config");
    let go = || {
        use_tool(
            "delegate",
            json!({"tasks":[{"title":"Look","task":"find a"}]}),
        )
    };
    t.server.json(go());
    t.go(&mut h, "ask");
    t.server.sent();
    t.server
        .json(use_tool("read_file", json!({"path":"a.txt"})));
    t.server.sent();
    t.server.json(go());
    assert!(t.server.sent().to_string().contains("token limit"));
    t.server.json(answer("done"));
    assert!(t.server.sent().to_string().contains("helper token budget"));
    h.wait("message");
}
#[test]
fn edits_are_opt_in_approved_and_detached_and_do_not_touch_dirty_files() {
    let (t, mut h) = Stand::new();
    symlink("/usr/bin/git", t.server.root.path().join("bin/git")).unwrap();
    let git = |root: &std::path::Path, args: &[&str]| {
        let out = std::process::Command::new("/usr/bin/git")
            .env_clear()
            .env("HOME", t.server.root.path())
            .env("PATH", "/usr/bin")
            .current_dir(root)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    git(&t.dir, &["init", "-q"]);
    fs::write(t.dir.join("other"), "other").unwrap();
    git(&t.dir, &["add", "a.txt", "other"]);
    git(&t.dir, &["commit", "-qm", "base"]);
    fs::write(t.dir.join("other"), "uncommitted").unwrap();
    let go = || {
        use_tool(
            "delegate",
            json!({"tasks":[{"role":"implement","title":"Change","task":"change a","files":["a.txt"]}]}),
        )
    };
    t.server.json(go());
    t.go(&mut h, "agent");
    t.server.sent();
    t.server.json(answer("no"));
    assert!(
        t.server
            .sent()
            .to_string()
            .contains("role is not available")
    );
    h.wait("message");
    h.send(json!({"do":"workers","isolate":true}));
    h.wait("config");
    t.server.json(go());
    t.go(&mut h, "plan");
    t.server.sent();
    t.server.json(answer("no"));
    assert!(
        t.server
            .sent()
            .to_string()
            .contains("role is not available")
    );
    h.wait("message");
    for changed in [true, false] {
        fs::write(t.dir.join("a.txt"), "FOUND-IT\n").unwrap();
        t.server.json(go());
        t.go(&mut h, "agent");
        t.server.sent();
        let req = ask(&h);
        let tree = PathBuf::from(s(&req["workers"][0]["tree"]));
        assert!(!tree.exists());
        assert_eq!(req["base"], git(&t.dir, &["rev-parse", "HEAD"]).trim());
        if changed {
            fs::write(t.dir.join("a.txt"), "user edit").unwrap();
        }
        h.send(json!({"do":"allow","chat":"aa","step":req["id"],"allow":true}));
        if changed {
            t.server.json(answer("ok"));
            assert!(t.server.sent().to_string().contains("uncommitted"));
            h.wait("message");
            assert!(!tree.exists());
            continue;
        }
        t.server.json(use_tool(
            "write_file",
            json!({"path":"other","content":"wrong"}),
        ));
        let body = t.server.sent();
        assert!(body.to_string().contains("detached worktree"), "{body}");
        // Others it reads where they are. Its own it knows by three names, and all mean the copy.
        t.server
            .json(use_tool("read_file", json!({"path":t.dir.join("other")})));
        assert!(t.server.sent().to_string().contains("not an approved path"));
        t.server.json(use_tool(
            "write_file",
            json!({"path":t.dir.join("a.txt"),"content":"changed\n"}),
        ));
        assert!(t.server.sent().to_string().contains("uncommitted"));
        for (n, name) in [
            t.dir.join("a.txt"),
            tree.join("a.txt"),
            PathBuf::from("./a.txt"),
        ]
        .iter()
        .enumerate()
        {
            t.server.json(use_tool("read_file", json!({"path":name})));
            let body = t.server.sent().to_string();
            assert_eq!(body.matches("1  changed").count(), n, "{body}");
        }
        t.server.json(use_tool("git_diff", json!({})));
        assert_eq!(t.server.sent().to_string().matches("1  changed").count(), 3);
        t.server.json(answer("done"));
        let body = t.server.sent().to_string();
        assert!(
            body.contains("Written in the isolated") && body.contains("+changed"),
            "{body}"
        );
        t.server.json(answer("ok"));
        t.server.sent();
        h.wait("message");
        assert_eq!(
            fs::read_to_string(t.dir.join("a.txt")).unwrap(),
            "FOUND-IT\n"
        );
        assert_eq!(
            fs::read_to_string(t.dir.join("other")).unwrap(),
            "uncommitted"
        );
        let chat = t.stored();
        let part = &list(&chat["messages"]).last().unwrap()["parts"][0];
        assert!(s(&part["workers"][0]["diff"]).contains("+changed"));
        assert_eq!(git(&tree, &["diff", "--name-only"]), "a.txt\n");
        assert_eq!(fs::read_to_string(tree.join("a.txt")).unwrap(), "changed\n");
        // Both have changed the same line: nothing is written, and nothing is lost.
        let message = list(&chat["messages"]).last().unwrap()["id"].clone();
        let take = json!({"do":"helper","act":"take","chat":"aa","message":message,"step":part["id"],"worker":0});
        fs::write(t.dir.join("a.txt"), "mine\n").unwrap();
        h.send(take.clone());
        assert_eq!(h.wait("helper")["conflicts"], json!(["a.txt"]));
        assert_eq!(fs::read_to_string(t.dir.join("a.txt")).unwrap(), "mine\n");
        // Another place of the file: both stay.
        let long = |a: &str, z: &str| format!("{a}\n1\n2\n3\n4\n5\n{z}\n");
        fs::write(t.dir.join("a.txt"), long("start", "end")).unwrap();
        git(&t.dir, &["commit", "-qam", "longer"]);
        t.server.json(go());
        t.go(&mut h, "agent");
        t.server.sent();
        let req = ask(&h);
        h.send(json!({"do":"allow","chat":"aa","step":req["id"],"allow":true}));
        t.server.json(use_tool(
            "write_file",
            json!({"path":"a.txt","content":long("start", "its end")}),
        ));
        t.server.sent();
        t.server.json(answer("done"));
        t.server.sent();
        t.server.json(answer("ok"));
        t.server.sent();
        h.wait("message");
        fs::write(t.dir.join("a.txt"), long("my start", "end")).unwrap();
        let chat = t.stored();
        let last = list(&chat["messages"]).last().unwrap();
        let part = &last["parts"][0];
        let tree = PathBuf::from(s(&part["workers"][0]["tree"]));
        let take = json!({"do":"helper","act":"take","chat":"aa","message":last["id"],"step":part["id"],"worker":0});
        h.send(take.clone());
        let done = h.wait("helper");
        assert_eq!(done["settled"]["files"], json!(["a.txt"]), "{done}");
        assert_eq!(
            fs::read_to_string(t.dir.join("a.txt")).unwrap(),
            long("my start", "its end")
        );
        assert!(
            !tree.exists()
                && !git(&t.dir, &["worktree", "list"]).contains(s(&part["workers"][0]["tree"]))
        );
        h.send(take);
        assert!(h.wait("helper")["error"].is_string());
        // It is an edit like any other: it can be taken back, and the model hears of it.
        h.send(json!({"do":"undo","chat":"aa","steps":done["settled"]["steps"]}));
        assert_eq!(h.wait("changes")["undo"]["rows"][0]["result"], "undone");
        assert_eq!(
            fs::read_to_string(t.dir.join("a.txt")).unwrap(),
            long("my start", "end")
        );
        t.server.json(answer("ok"));
        t.go(&mut h, "agent");
        assert!(
            t.server
                .sent()
                .to_string()
                .contains("has taken the changes")
        );
        h.wait("message");
    }
}
#[test]
fn a_helper_alias_may_select_a_local_model_but_may_not_switch_accounts() {
    let (t, h) = Stand::new();
    drop(h);
    let path = t.server.root.path().join("cfg/argonaut/config.json");
    let mut cfg = read(&path).unwrap();
    cfg["providers"][0]["models"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"team/small","name":"Small"}));
    let mut other = cfg["providers"][0].clone();
    other["id"] = json!("other");
    cfg["providers"].as_array_mut().unwrap().push(other);
    cfg["agent"]["workers"] = json!({"roles":{"review":"alias:fast"},"mode":"ask"});
    for (provider, expected) in [("a", "a/team/small"), ("other", "a/claude-opus-5-6")] {
        cfg["aliases"] =
            json!([{"id":"fast","name":"Fast","model":format!("{provider}/team/small")}]);
        store(&path, &cfg).unwrap();
        let mut h = t.server.hub();
        h.send(json!({"do":"hello","tools":true}));
        h.wait("hello");
        t.server.json(use_tool(
            "delegate",
            json!({"tasks":[{"role":"review","title":"r","task":"review"}]}),
        ));
        t.go(&mut h, "agent");
        t.server.sent();
        let part = ask(&h);
        assert_eq!(part["workers"][0]["model"], expected);
        h.send(json!({"do":"stop","chat":"aa"}));
        h.wait("message");
    }
}
