mod common;
use argonaut_engine::{list, millis, s, storage::*};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Agent(Child);
impl Agent {
    fn start(root: &Path) -> Self {
        let agent = Self(Self::spawn(root));
        let sock = root.join("run/argonaut/agent.sock");
        for _ in 0..200 {
            if UnixStream::connect(&sock).is_ok() {
                return agent;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
        panic!("no socket")
    }
    fn spawn(root: &Path) -> Child {
        Command::new(env!("CARGO_BIN_EXE_argonaut-engine"))
            .env_clear()
            .env("HOME", root)
            .env("PATH", root.join("bin"))
            .env("XDG_CONFIG_HOME", root.join("cfg"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("XDG_RUNTIME_DIR", root.join("run"))
            .env("NO_PROXY", "*")
            .arg("daemon")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
}
impl Drop for Agent {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn window(server: &Server) -> Hub {
    let mut h = Hub::start(server.root.path());
    assert_eq!(h.wait("engine"), 1);
    h.send(json!({"do":"hello","deltas":false,"tools":true}));
    assert_eq!(h.wait("hello")["v"], 1);
    h
}
fn script(server: &Server, name: &str, body: &str) {
    let path = server.root.path().join("bin").join(name);
    let _ = fs::remove_file(&path);
    fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap()
}
fn real(server: &Server) {
    for tool in ["bash", "sleep"] {
        let at = server.root.path().join("bin").join(tool);
        let _ = fs::remove_file(&at);
        std::os::unix::fs::symlink(format!("/usr/bin/{tool}"), at).unwrap()
    }
}
fn stored(server: &Server) -> V {
    read(server.root.path().join("state/argonaut/chats/aa.json")).unwrap()
}
fn until(what: &str, f: impl Fn() -> bool) {
    for _ in 0..250 {
        if f() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20))
    }
    panic!("never: {what}")
}
fn tool(command: &str) -> V {
    json!({"content":[{"type":"tool_use","id":"c1","name":"run_command","input":{"command":command,"why":"w"}}],"stop_reason":"tool_use"})
}
#[test]
fn a_run_outlives_its_window_and_happens_once() {
    let server = Server::new("anthropic");
    real(&server);
    let _agent = Agent::start(server.root.path());
    let run = server.root.path().join("run/argonaut");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&run), mode(&run.join("agent.sock"))), (0o700, 0o600));
    let mut a = window(&server);
    let mut b = window(&server);
    b.send(json!({"do":"open","chat":"aa"}));
    b.wait("dialog");
    server.json(tool("echo x >> \"$HOME/once\"; sleep 1; echo end"));
    a.send(json!({"do":"send","chat":"aa","text":"hi","req":7}));
    a.wait("dialog");
    server.sent();
    // The other window sees it work, but nobody opens a chat for it.
    let part = ask(&b);
    b.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    until("started", || server.root.path().join("once").exists());
    drop(a);
    drop(b);
    server.json(answer("done"));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("exit code 0"));
    until("saved", || {
        !list(&stored(&server)["messages"]).last().unwrap()["took"].is_null()
    });
    let mut c = window(&server);
    c.send(json!({"do":"open","chat":"aa"}));
    let shown = c.wait("dialog");
    assert_eq!(
        list(&list(&shown["messages"]).last().unwrap()["parts"])
            .last()
            .unwrap()["text"],
        "done"
    );
    assert_eq!(
        fs::read_to_string(server.root.path().join("once")).unwrap(),
        "x\n"
    );
    // One writer only.
    assert!(!Agent::spawn(server.root.path()).wait().unwrap().success());
}
#[test]
fn a_question_waits_without_a_window_and_after_a_crash() {
    let server = Server::new("anthropic");
    let agent = Agent::start(server.root.path());
    let mut a = window(&server);
    server.json(json!({"content":[{"type":"tool_use","id":"q1","name":"ask_user","input":{"questions":[{"id":"x","type":"text","title":"Which one?"}]}}],"stop_reason":"tool_use"}));
    a.send(json!({"do":"send","chat":"aa","text":"hi"}));
    server.sent();
    until("asked", || {
        stored(&server)
            .to_string()
            .contains("\"state\":\"question\"")
    });
    drop(a);
    let mut b = window(&server);
    b.send(json!({"do":"open","chat":"aa"}));
    let shown = b.wait("dialog");
    let part = list(&list(&shown["messages"]).last().unwrap()["parts"])
        .last()
        .unwrap()
        .clone();
    assert_eq!(part["state"], "question");
    // Now the agent itself dies. Without it the old way still works.
    drop(b);
    drop(agent);
    let mut c = server.hub();
    c.send(json!({"do":"hello","tools":true}));
    assert!(c.wait("hello").get("v").is_none());
    server.json(answer("ok"));
    c.send(json!({"do":"answer","chat":"aa","step":part["id"],"revision":1,"answers":[{"id":"x","other":"this"}]}));
    assert!(server.sent()["messages"].to_string().contains("this"));
    c.wait("message");
}
#[test]
fn a_crash_after_a_command_does_not_repeat_it() {
    let server = Server::new("anthropic");
    real(&server);
    let agent = Agent::start(server.root.path());
    let mut a = window(&server);
    server.json(tool("echo x >> \"$HOME/once\""));
    a.send(json!({"do":"send","chat":"aa","text":"hi"}));
    let part = ask(&a);
    server.sent();
    a.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    // The result is on its way to the model when everything stops.
    until("done", || {
        let m = list(&stored(&server)["messages"]).last().unwrap().clone();
        list(&m["parts"]).iter().any(|p| p["state"] == "done")
    });
    drop(agent);
    drop(a);
    let _agent = Agent::start(server.root.path());
    let mut b = window(&server);
    b.send(json!({"do":"open","chat":"aa"}));
    let m = list(&b.wait("dialog")["messages"]).last().unwrap().clone();
    assert_eq!(m["cut"], true);
    assert_eq!(
        list(&m["parts"])
            .iter()
            .filter(|p| p["state"] == "done")
            .count(),
        1
    );
    // The request of the dead agent may still stand in the queue of the server.
    server.json(answer("ok"));
    server.json(answer("ok"));
    b.send(json!({"do":"resume","chat":"aa"}));
    let body = server.sent()["messages"].to_string();
    assert!(body.contains("exit code 0"));
    b.wait("message");
    assert_eq!(
        fs::read_to_string(server.root.path().join("once")).unwrap(),
        "x\n"
    );
}
#[test]
fn a_window_catches_up_or_is_told_to_look_again() {
    let server = Server::new("anthropic");
    let _agent = Agent::start(server.root.path());
    let connect = |hello: V| {
        let mut to =
            UnixStream::connect(server.root.path().join("run/argonaut/agent.sock")).unwrap();
        to.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        writeln!(to, "{hello}").unwrap();
        let from = BufReader::new(to.try_clone().unwrap());
        (to, from)
    };
    let next = |from: &mut BufReader<UnixStream>, key: &str| loop {
        let mut line = String::new();
        assert!(from.read_line(&mut line).unwrap() > 0);
        let v: V = serde_json::from_str(&line).unwrap();
        if v.get(key).is_some() {
            return v;
        }
    };
    let (mut one, mut from) = connect(json!({"do":"hello","deltas":true,"tools":true}));
    let at = next(&mut from, "hello")["hello"]["at"].clone();
    assert_eq!(at["gap"], true);
    // Junk is dropped, an oversized word is no command, and the reply names its request.
    writeln!(
        one,
        "junk\n{{\"do\":5}}\n{}",
        json!({"do":"rename","chat":"aa","title":"New name","req":"r1"})
    )
    .unwrap();
    assert_eq!(next(&mut from, "ack")["ack"], "r1");
    let (_two, mut again) = connect(
        json!({"do":"hello","deltas":true,"tools":true,"epoch":at["epoch"],"since":at["seq"]}),
    );
    // What was missed comes before the answer to hello.
    let mut seen = false;
    loop {
        let mut line = String::new();
        again.read_line(&mut line).unwrap();
        let v: V = serde_json::from_str(&line).unwrap();
        seen |= v["chats"].to_string().contains("New name");
        if let Some(h) = v.get("hello") {
            assert_eq!(h["at"]["gap"], false);
            break;
        }
    }
    assert!(seen);
    let (_three, mut other) = connect(json!({"do":"hello","epoch":"old","since":1}));
    assert_eq!(next(&mut other, "hello")["hello"]["at"]["gap"], true);
}
#[test]
fn planned_questions_run_once_read_only_and_only_as_approved() {
    let server = Server::new("anthropic");
    let file = server.root.path().join("state/argonaut/schedules.json");
    let id = {
        let _agent = Agent::start(server.root.path());
        let mut a = window(&server);
        a.send(json!({"do":"schedules","act":"save","job":{"title":"Morning","prompt":"look around","when":{"kind":"daily","time":"09:00"}}}));
        let row = list(&a.wait("schedules")["rows"])[0].clone();
        assert!(row["preview"].as_u64().unwrap() > millis());
        assert!(row["on"].is_null());
        a.send(json!({"do":"schedules","act":"run","id":row["id"]}));
        a.wait("note");
        a.send(json!({"do":"schedules","act":"on","id":row["id"],"seal":row["seal"]}));
        assert_eq!(a.wait("schedules")["rows"][0]["on"], true);
        row["id"].clone()
    };
    let due = |ago: u64| {
        let mut all = read(&file).unwrap();
        all[0]["next"] = json!(millis() - ago);
        store(&file, &all).unwrap()
    };
    due(1000);
    let kept = fs::read_to_string(&file).unwrap();
    server.json(answer("all fine"));
    {
        let _agent = Agent::start(server.root.path());
        let body = server.sent();
        assert!(body["messages"].to_string().contains("look around"));
        assert!(
            !list(&body["tools"])
                .iter()
                .any(|t| matches!(s(&t["name"]), "run_command" | "edit_file" | "write_file"))
        );
        until("ended", || {
            read(&file).unwrap()[0]["last"]["state"] == "ready"
        });
    }
    // The same occurrence again, as after a crash or a clock set back: it stays done.
    let ran = read(&file).unwrap();
    let mut again: V = serde_json::from_str(&kept).unwrap();
    again[0]["seen"] = ran[0]["seen"].clone();
    store(&file, &again).unwrap();
    {
        let _agent = Agent::start(server.root.path());
        std::thread::sleep(Duration::from_millis(300));
        assert!(server.rx.try_recv().is_err());
    }
    due(3_600_000);
    let _agent = Agent::start(server.root.path());
    until("missed", || {
        read(&file).unwrap()[0]["last"]["state"] == "missed"
    });
    assert!(server.rx.try_recv().is_err());
    // Another text needs another yes.
    let mut a = window(&server);
    a.send(json!({"do":"schedules","act":"save","job":{"id":id,"title":"Morning","prompt":"something else","when":{"kind":"daily","time":"09:00"}}}));
    assert!(a.wait("schedules")["rows"][0]["on"].is_null());
}
#[test]
fn notices_say_nothing_private_and_only_when_nobody_looks() {
    let server = Server::new("anthropic");
    script(
        &server,
        "notify-send",
        "echo \"$@\" >> \"$HOME/notices\"\necho open\n",
    );
    let _agent = Agent::start(server.root.path());
    let mut a = window(&server);
    let notices = || fs::read_to_string(server.root.path().join("notices")).unwrap_or_default();
    let round = |a: &mut Hub| {
        server.json(answer("private answer"));
        a.send(json!({"do":"send","chat":"aa","text":"private question"}));
        server.sent();
        a.wait("message")
    };
    a.send(json!({"do":"watch","chat":"aa","visible":true}));
    round(&mut a);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(notices(), "");
    a.send(json!({"do":"watch","chat":"aa","visible":false}));
    round(&mut a);
    assert_eq!(a.wait("show")["chat"], "aa");
    assert!(notices().contains("An answer is ready") && !notices().contains("private"));
    // Many at once are one.
    round(&mut a);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(notices().lines().count(), 1);
}
#[test]
fn a_notice_opens_the_window_that_was_looked_at_last() {
    let server = Server::new("anthropic");
    script(&server, "notify-send", "echo open\n");
    let _agent = Agent::start(server.root.path());
    let (mut shell, mut own) = (window(&server), window(&server));
    let look = |w: &mut Hub, visible: bool| {
        w.send(json!({"do":"watch","chat":"","visible":visible}));
        // a question of its own, so that it has been heard
        w.send(json!({"do":"find","q":"nothing"}));
        w.wait("found");
    };
    look(&mut shell, true);
    look(&mut own, true);
    look(&mut own, false);
    look(&mut shell, false);
    server.json(answer("done"));
    shell.send(json!({"do":"send","chat":"aa","text":"question"}));
    server.sent();
    assert_eq!(own.wait("show")["chat"], "aa");
    shell.send(json!({"do":"find","q":"nothing"}));
    loop {
        let event = shell.next();
        assert!(event.get("show").is_none(), "{event}");
        if event.get("found").is_some() {
            break;
        }
    }
    // when that one is closed, it is the other one's turn
    drop(own);
    server.json(answer("done"));
    shell.send(json!({"do":"send","chat":"bb","text":"question"}));
    server.sent();
    assert_eq!(shell.wait("show")["chat"], "bb");
}
#[test]
fn a_reconnected_client_cannot_replay_an_acknowledged_command() {
    let server = Server::new("anthropic");
    let _agent = Agent::start(server.root.path());
    let mut a = window(&server);
    let req = json!({"do":"rename","chat":"aa","title":"before","req":"qs:fixture:1"});
    a.send(req.clone());
    assert_eq!(a.wait("ack"), "qs:fixture:1");
    a.send(json!({"do":"rename","chat":"aa","title":"after","req":"qs:fixture:2"}));
    a.wait("ack");
    drop(a);
    let mut b = window(&server);
    b.send(req);
    assert_eq!(b.wait("ignored"), true);
    assert_eq!(stored(&server)["title"], "after");
}
#[test]
fn a_schedule_is_bound_to_a_read_only_profile_and_exact_account() {
    let server = Server::new("anthropic");
    let _agent = Agent::start(server.root.path());
    let mut h = window(&server);
    let mut job = json!({"title":"review","prompt":"inspect","profile":"review","tools":["write_file"],"when":{"kind":"daily","time":"11:00","zone":"UTC"}});
    h.send(json!({"do":"schedules","act":"save","job":job}));
    assert!(s(&h.wait("note")).contains("read tools"));
    job["tools"] = json!(["git_status"]);
    h.send(json!({"do":"schedules","act":"save","job":job}));
    let row = h.wait("schedules")["rows"][0].clone();
    assert!(row.get("binding").is_none());
    assert_eq!(row["resolved"], "a/claude-opus-5-6");
    let act = |a: &str| json!({"do":"schedules","act":a,"seal":row["seal"],"id":row["id"]});
    h.send(act("on"));
    h.wait("schedules");
    h.send(json!({"do":"profile-save","profile":{"id":"review","name":"changed","mode":"ask","tools":["git_diff"]}}));
    h.wait("profiles");
    h.send(act("run"));
    assert!(s(&h.wait("note")).contains("changed"));
    assert!(server.rx.try_recv().is_err());
}
#[test]
fn quiet_clients_and_muted_chats_suppress_notifications() {
    let server = Server::new("anthropic");
    script(&server, "notify-send", "echo notice >> \"$HOME/notices\"");
    let _agent = Agent::start(server.root.path());
    let mut h = window(&server);
    for quiet in [true, false] {
        h.send(json!({"do":"watch","chat":"aa","visible":false,"quiet":quiet}));
        h.send(json!({"do":"mute","chat":"aa","on":!quiet}));
        assert_eq!(h.wait("mute")["on"], !quiet);
        server.json(answer("ok"));
        h.send(json!({"do":"send","chat":"aa","text":"hi"}));
        server.sent();
        h.wait("message");
    }
    std::thread::sleep(Duration::from_millis(150));
    assert!(!server.root.path().join("notices").exists());
}
