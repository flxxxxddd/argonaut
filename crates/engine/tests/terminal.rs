mod common;
use argonaut_engine::{list, s};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::time::Duration;

fn real(server: &Server) {
    // The fake bash of other tests writes calls down; here the real one runs.
    for tool in ["bash", "sleep", "cat"] {
        common::link(&server.root.path().join("bin"), tool)
    }
}
fn begin(command: &str) -> (Server, Hub, V) {
    let server = Server::new("anthropic");
    real(&server);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    server.json(json!({"content":[{"type":"tool_use","id":"c1","name":"run_command","input":{"command":command,"why":"w"}}],"stop_reason":"tool_use"}));
    h.send(json!({"do":"send","chat":"aa","text":"hi"}));
    let part = ask(&h);
    server.sent();
    (server, h, part)
}
fn screen(v: &V) -> String {
    list(&v["lines"])
        .iter()
        .map(|l| list(l).iter().map(|r| s(&r["t"])).collect::<String>() + "\n")
        .collect()
}
fn until(h: &Hub, word: &str) -> V {
    loop {
        let v = h.wait("terminal");
        if screen(&v).contains(word) {
            return v;
        }
    }
}
#[test]
fn a_chosen_command_gets_a_real_terminal() {
    let (server, mut h, part) = begin(
        r#"test -t 0 && echo tty; read -r a; echo "got $a"; read -rs b; echo "len ${#b}"; trap 'echo int; exit 7' INT; echo ready; while :; do sleep 0.1; done"#,
    );
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    until(&h, "tty");
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"abc\r"}));
    until(&h, "got abc");
    // What is typed without an echo stays between the user and the command.
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"hidden-words\r"}));
    until(&h, "ready");
    h.send(json!({"do":"terminal-size","step":part["id"],"cols":40,"rows":10}));
    assert_eq!(h.wait("terminal")["cols"], 40);
    // A window that opens later gets the same screen, and nothing runs twice.
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    assert!(screen(&h.wait("terminal")).contains("len 12"));
    server.json(answer("ok"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"\u{3}"}));
    let body = server.sent().to_string();
    assert!(body.contains("exit code 7") && body.contains("got abc") && body.contains("int"));
    assert!(!body.contains("hidden-words"));
    h.wait("message");
    let stored =
        std::fs::read_to_string(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    assert!(!stored.contains("hidden-words"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"x"}));
    h.wait("note");
}
#[test]
fn a_long_build_keeps_one_page_live_and_only_a_redacted_excerpt_after_eof() {
    let (server, mut h, part) = begin(
        r#"printf 'head-%s\ntoken=%s%s\n' marker private -value; for ((i=0;i<8000;i++)); do printf 'building object %06d done\n' "$i"; done; printf 'tail-%s\n' marker; read -r line || printf 'at-%s\n' eof"#,
    );
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    let last = until(&h, "tail-marker");
    assert!(last["first"].as_u64().unwrap() > 0);
    assert_eq!(
        last["bottom"].as_u64().unwrap() - last["first"].as_u64().unwrap(),
        5000
    );
    assert_eq!(last["top"], last["bottom"]);
    assert!(list(&last["lines"]).len() <= 24);
    assert_eq!(last["cwd"], server.root.path().to_str().unwrap());
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"],"top":last["first"]}));
    let page = loop {
        let v = h.wait("terminal");
        if !v["requested"].is_null() {
            break v;
        }
    };
    assert_eq!(page["top"], last["first"]);
    assert!(screen(&page).contains("building object") && !screen(&page).contains("tail-marker"));
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    let again = until(&h, "tail-marker");
    assert!(again["seq"].as_u64() > last["seq"].as_u64());
    assert_eq!(again["bottom"], last["bottom"]);
    assert_eq!(screen(&again), screen(&last));
    server.json(answer("ok"));
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"\u{4}"}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("head-marker") && body.contains("token=(hidden)"));
    assert!(body.contains("tail-marker") && body.contains("at-eof"));
    assert!(body.contains("middle is left out") && !body.contains("building object 004000"));
    assert!(!body.contains("private-value"));
    h.wait("message");
    let stored =
        std::fs::read_to_string(server.root.path().join("state/argonaut/chats/aa.json")).unwrap();
    assert!(!stored.contains("private-value"));
}
#[test]
fn stopping_takes_the_whole_session_along() {
    let (server, mut h, part) = begin("(sleep 1; echo late > \"$HOME/late\") & echo up; sleep 30");
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    until(&h, "up");
    h.send(json!({"do":"stop","chat":"aa"}));
    h.wait("message");
    std::thread::sleep(Duration::from_millis(1200));
    assert!(!server.root.path().join("late").exists());
    h.send(json!({"do":"terminal","chat":"aa","step":part["id"]}));
    loop {
        if h.wait("terminal")["ended"] == true {
            break;
        }
    }
}
#[test]
fn ordinary_output_is_seen_while_it_grows() {
    let (server, mut h, part) = begin("echo first; sleep 1; echo second");
    server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    loop {
        let live = h.wait("live");
        let p = list(&live["message"]["parts"]).last().unwrap().clone();
        assert_ne!(p["state"], "done", "the output came only at the end");
        if s(&p["output"]).contains("first") {
            assert!(!s(&p["output"]).contains("second"));
            assert!(
                p["began"]
                    .as_u64()
                    .is_some_and(|at| at <= argonaut_engine::millis())
            );
            break;
        }
    }
    let body = server.sent()["messages"].to_string();
    assert_eq!(
        body.matches("first").count(),
        2,
        "once in the command, once in its output"
    );
    // The wait for a yes does not count: only the second of work does.
    let m = h.wait("message")["message"].clone();
    let done = list(&m["parts"])
        .iter()
        .find(|p| p["type"] == "tool")
        .unwrap();
    assert_eq!(done["took"], 1);
}
/// The last message of the file of the chat.
fn last(server: &Server) -> V {
    let file = server.root.path().join("state/argonaut/chats/aa.json");
    let chat: V = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    list(&chat["messages"]).last().unwrap().clone()
}
#[test]
fn a_command_by_hand_is_run_at_once_and_told_with_the_next_question() {
    let server = Server::new("anthropic");
    real(&server);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    h.send(json!({"do":"shell","chat":"aa","command":"echo tok''en=private-value; echo hand made; exit 3"}));
    let part = loop {
        let m = h.wait("sync")["messages"][0].clone();
        assert_eq!(m["role"], "user");
        if m["parts"][0]["state"] == "done" {
            break m["parts"][0].clone();
        }
    };
    assert_eq!(part["code"], 3);
    assert!(s(&part["output"]).ends_with("hand made"));
    // nobody has asked a model
    assert!(server.rx.try_recv().is_err());
    assert!(
        !last(&server)["parts"][0]["output"]
            .to_string()
            .contains("private-value")
    );
    assert!(
        !last(&server)["context"]
            .to_string()
            .contains("output=private")
    );
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"and now?"}));
    let body = server.sent();
    let first = list(&body["messages"])[0].to_string();
    assert!(first.contains("by hand") && !first.contains("exit code 3\\nexit code"));
    assert!(first.contains("exit code 3") && first.contains("hand made"));
    while h.wait("message")["message"]["took"].is_null() {}

    // What still runs is told as far as it has come, and that stays so.
    h.send(json!({"do":"shell","chat":"aa","command":"echo half; read x; echo who''le"}));
    let step = h.wait("sync")["messages"][3]["parts"][0]["id"].clone();
    until(&h, "half");
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"see it?"}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("It still runs") && body.contains("half") && !body.contains("whole"));
    while h.wait("message")["message"]["took"].is_null() {}
    h.send(json!({"do":"terminal-input","chat":"aa","step":step,"data":"x\r"}));
    while h.wait("sync")["messages"][3]["parts"][0]["state"] != "done" {}
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"again"}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("It still runs") && !body.contains("whole"));
    while h.wait("message")["message"]["took"].is_null() {}

    // The first word of a new chat may be a command, and it goes with its chat.
    h.send(json!({"do":"shell","chat":"","command":"sleep 30; echo late > \"$HOME/late\""}));
    let d = h.wait("dialog");
    assert!(s(&d["title"]).is_empty() && d["messages"][0]["parts"][0]["state"] == "running");
    h.send(json!({"do":"delete","chat":d["id"]}));
    let step = &d["messages"][0]["parts"][0]["id"];
    h.send(json!({"do":"terminal","chat":d["id"],"step":step}));
    while h.wait("terminal")["ended"] != true {
        h.send(json!({"do":"terminal","chat":d["id"],"step":step}));
        std::thread::sleep(Duration::from_millis(50));
    }
}
#[test]
fn a_shell_beside_the_chats_stays_and_is_given_along() {
    let server = Server::new("anthropic");
    real(&server);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    let at = server.root.path().join("cfg");
    h.send(json!({"do":"shell-open","id":"ab","at":at,"cols":70,"rows":12}));
    let first = h.wait("terminal");
    assert_eq!((&first["cols"], &first["rows"]), (&json!(70), &json!(12)));
    assert_eq!(first["chat"], "");
    let say = |h: &mut Hub, text: &str| {
        h.send(json!({"do":"terminal-input","chat":"","step":"ab","data":text}))
    };
    // it is asked who it is, and answers; it has a name, and goes from folder to folder
    say(
        &mut h,
        "printf '\\033[c'; read -r -s -d c who; cd /usr; echo \"is ${who#*[}\"; printf '\\033]2;own name\\007'; read x\r",
    );
    let v = loop {
        let v = until(&h, "is ?62;22");
        if v["title"] == "own name" {
            break v;
        }
    };
    assert_eq!(
        (&v["title"], &v["cwd"]),
        (&json!("own name"), &json!("/usr"))
    );
    // the window comes back
    h.send(json!({"do":"shell-open","id":"ab","at":at,"cols":70,"rows":12}));
    until(&h, "is ?62;22");
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"look","with":["shell:ab"]}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("terminal the user has open") && body.contains("is ?62;22"));
    while h.wait("message")["message"]["took"].is_null() {}
    // what is typed is on the screen too, and has to look different from what comes of it
    say(&mut h, "\rsleep 50 & echo pid $! en\\d\r");
    let v = until(&h, " end");
    let text = screen(&v);
    let pid = text
        .split("pid ")
        .last()
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    let pid: i32 = pid.parse().unwrap();
    h.send(json!({"do":"shell-close","id":"ab"}));
    while h.wait("terminal")["ended"] != true {}
    std::thread::sleep(Duration::from_millis(300));
    let there = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None);
    assert!(there.is_err(), "what it had started is gone with it");
}

/// Each shell that is there says it in its own way, and keeps the settings of the user.
#[test]
fn a_shell_tells_what_has_failed() {
    for name in ["bash", "zsh", "fish"] {
        let shell = format!("/usr/bin/{name}");
        let shell = if std::path::Path::new(&shell).exists() {
            shell
        } else if std::path::Path::new(&format!("/bin/{name}")).exists() {
            format!("/bin/{name}")
        } else {
            continue;
        };
        // the one of a Mac is from 2007 and can not say when a command begins
        let new = std::process::Command::new(&shell)
            .args(["-c", "[ \"$BASH_VERSINFO\" -ge 5 ]"])
            .status();
        if name == "bash" && !new.unwrap().success() {
            continue;
        }
        let server = Server::new("anthropic");
        let root = server.root.path();
        std::fs::write(root.join(".zshenv"), "OWN=kept\n").unwrap();
        std::fs::write(root.join(".zshrc"), "PROMPT='> '\n").unwrap();
        std::fs::write(root.join(".bash_profile"), "OWN=kept\n").unwrap();
        std::fs::create_dir_all(root.join("cfg/fish")).unwrap();
        std::fs::write(root.join("cfg/fish/config.fish"), "set OWN kept\n").unwrap();
        let mut h = Hub::with(
            std::process::Command::new(env!("CARGO_BIN_EXE_argonaut-engine")),
            root,
            &[("SHELL", &shell), ("PATH", "/usr/bin:/bin")],
        );
        h.wait("draft");
        h.send(json!({"do":"shell-open","id":"ab","at":root,"cols":70,"rows":12}));
        h.wait("terminal");
        let say = |h: &mut Hub, text: &str| {
            h.send(json!({"do":"terminal-input","chat":"","step":"ab","data":text}))
        };
        let over = |h: &Hub, n: u64| loop {
            let v = h.wait("terminal");
            if v["over"]["n"] == n {
                break v["over"].clone();
            }
        };
        // some print their first line late, and what is typed before it waits
        std::thread::sleep(Duration::from_millis(400));
        say(&mut h, "echo not this\r");
        assert_eq!(over(&h, 1)["bad"], false, "{name}");
        say(&mut h, "echo got $OWN; sh -c 'exit 7'\r");
        let o = over(&h, 2);
        assert_eq!((&o["code"], &o["bad"]), (&json!(7), &json!(true)), "{name}");
        assert_eq!(o["command"], "echo got $OWN; sh -c 'exit 7'", "{name}");

        server.json(answer("ok"));
        h.send(json!({"do":"send","chat":"aa","text":"fix it","with":["failed:ab"]}));
        let body = server.sent()["messages"].to_string();
        assert!(body.contains("got kept"), "{name}: {body}");
        assert!(
            body.contains("exit code 7") && !body.contains("not this"),
            "{name}: {body}"
        );
        h.send(json!({"do":"shell-close","id":"ab"}));
        while h.wait("terminal")["ended"] != true {}
    }
}
