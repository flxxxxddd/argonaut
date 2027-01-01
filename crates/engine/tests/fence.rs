mod common;
use argonaut_engine::{fence, list, s};
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, path::PathBuf, process::Command};

fn git(root: &std::path::Path, args: &[&str]) {
    assert!(
        Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-C"])
            .arg(root)
            .args(args)
            .status()
            .unwrap()
            .success()
    )
}
/// A project next to things nobody has shown: keys, a neighbour, the settings of the shell.
fn place() -> (Server, Hub, PathBuf) {
    let server = Server::new("anthropic");
    let bin = server.root.path().join("bin");
    for tool in ["bash", "bwrap", "cat"] {
        common::link(&bin, tool)
    }
    let home = server.root.path();
    let project = home.join("project");
    fs::create_dir_all(home.join(".ssh")).unwrap();
    fs::write(home.join(".ssh/id"), "private-key").unwrap();
    fs::create_dir(&project).unwrap();
    fs::write(project.join("a.txt"), "mine\n").unwrap();
    git(&project, &["init", "-q"]);
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "first"]);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    h.send(json!({"do":"project","chat":"aa","path":project}));
    h.wait("project");
    (server, h, project)
}
fn call(server: &Server, input: V) {
    server.json(json!({"content":[{"type":"tool_use","id":"c1","name":"run_command","input":input}],"stop_reason":"tool_use"}))
}
fn say(h: &mut Hub) {
    h.send(json!({"do":"send","chat":"aa","text":"go"}))
}
fn told(body: &V) -> String {
    s(&list(&body["messages"]).last().unwrap()["content"][0]["content"]).into()
}
/// One command from the question to what the model hears.
fn run(server: &Server, h: &mut Hub, input: V, trusted: bool) -> (V, String) {
    call(server, input);
    say(h);
    let mut part = V::Null;
    let first = server.sent();
    if !trusted {
        part = ask(h);
        h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true}));
    }
    server.json(answer("ok"));
    let out = told(&server.sent());
    while h.wait("message")["message"]["took"].is_null() {}
    if part.is_null() {
        part = first
    }
    (part, out)
}
#[test]
fn a_command_sees_its_project_and_nothing_else() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (server, mut h, project) = place();
    let home = server.root.path().display().to_string();
    // One system hides what is around, the other one only refuses it.
    let (word, more, rest) = if cfg!(target_os = "macos") {
        (
            "not permitted",
            "for d in /Users /Volumes ~/..; do ls $d; done 2>/dev/null | wc -l | tr -d ' '; /usr/bin/pbpaste 2>/dev/null | wc -c | tr -d ' '",
            "0\n0",
        )
    } else {
        // on some systems the names of the net are in /run, and that one file is there on purpose
        (
            "No such file",
            "find /run /home ! -type d 2>/dev/null | grep -vc 'resolv.conf$'; unshare -U true 2>/dev/null || echo no second room",
            "0\nno second room",
        )
    };
    let script = format!(
        r#"pwd; cat a.txt; echo new > b.txt; echo "home:$(ls -A ~ | tr '\n' ' ')"
cat {home}/.ssh/id {home}/cfg/argonaut/config.json 2>&1 | grep -c '{word}'
(echo x > {home}/stray) 2>/dev/null; echo kept > ~/cache
(echo evil > .git/hooks/pre-commit) 2>/dev/null || echo hooks closed
mv .git old 2>/dev/null || echo git stays
git log --format=%s; echo "bus:$DBUS_SESSION_BUS_ADDRESS$XDG_RUNTIME_DIR"
{more}"#
    );
    let (part, out) = run(&server, &mut h, json!({"command":script,"why":"w"}), false);
    assert_eq!(part["place"], "inside");
    assert!(
        out.starts_with(&format!("exit code 0\n{}\nmine\n", project.display())),
        "{out}"
    );
    let line = format!("\n2\nhooks closed\ngit stays\nfirst\nbus:\n{rest}");
    assert!(
        out.contains(&line) && out.contains("home:"),
        "{line:?} is not in\n{out}"
    );
    assert!(!out.contains("private-key") && !out.contains("sk-fixture"));
    assert_eq!(fs::read_to_string(project.join("b.txt")).unwrap(), "new\n");
    assert!(
        !server.root.path().join("stray").exists() && !server.root.path().join("cache").exists()
    );
    // The home of the project is kept, so caches are not made anew each time.
    let (_, out) = run(
        &server,
        &mut h,
        json!({"command":"cat ~/cache","why":"w"}),
        false,
    );
    assert_eq!(out, "exit code 0\nkept");
}
#[test]
fn outside_is_asked_for_even_in_a_trusted_chat() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (server, mut h, _) = place();
    h.send(json!({"do":"trust","chat":"aa","on":true}));
    h.wait("trusted");
    let (request, out) = run(
        &server,
        &mut h,
        json!({"command":"echo in","why":"w"}),
        true,
    );
    assert_eq!(out, "exit code 0\nin");
    let system = request["system"].to_string();
    assert!(system.contains("behind a fence") && system.contains("set outside to true"));
    let (part, out) = run(
        &server,
        &mut h,
        json!({"command":"cat ../.ssh/id","why":"w","outside":true}),
        false,
    );
    assert_eq!(
        (&part["place"], s(&part["unfenced"])),
        (&json!("outside"), "it asks for it")
    );
    assert_eq!(out, "exit code 0\nprivate-key");
    // The network and other folders are the user's to give.
    let folder = server.root.path().join("other");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("x"), "seen\n").unwrap();
    h.send(json!({"do":"fence","open":folder,"net":false}));
    assert_eq!(h.wait("fence")["error"], V::Null);
    h.send(json!({"do":"fence","open":"~/"}));
    assert!(h.wait("fence")["error"].is_string());
    h.send(json!({"do":"fence","open":server.root.path().join("cfg/argonaut")}));
    assert!(h.wait("fence")["error"].is_string());
    // Without a network there is only the way to itself, or not even that one.
    let net = if cfg!(target_os = "macos") {
        "(echo > /dev/tcp/127.0.0.1/9) 2>&1 | grep -q 'not permitted' && echo 1"
    } else {
        "ls /sys/class/net 2>/dev/null; cat /proc/net/dev | grep -c :"
    };
    let (_, out) = run(
        &server,
        &mut h,
        json!({"command":format!("cat ../other/x; touch ../other/y 2>/dev/null || echo to read; {net}"),"why":"w"}),
        true,
    );
    assert_eq!(out, "exit code 0\nseen\nto read\n1");
}
#[test]
fn a_terminal_behind_the_fence_keeps_its_keys() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (server, mut h, _) = place();
    call(
        &server,
        json!({"command":"trap 'echo caught; exit 7' INT; ls -A ~ | wc -l; echo ready; while :; do sleep 0.1; done","why":"w"}),
    );
    say(&mut h);
    let part = ask(&h);
    server.sent();
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":true,"terminal":true}));
    loop {
        if h.wait("terminal").to_string().contains("ready") {
            break;
        }
    }
    h.send(json!({"do":"terminal-input","step":part["id"],"data":"\u{3}"}));
    server.json(answer("ok"));
    let out = told(&server.sent());
    assert!(
        out.starts_with("exit code 7") && out.contains("caught"),
        "{out}"
    );
}
/// The X server listens on such a socket, and no mount hides it.
#[cfg(target_os = "linux")]
#[test]
fn sockets_without_a_file_are_shut() {
    use std::os::{linux::net::SocketAddrExt, unix::net};
    if fence::missing().is_some() || !std::path::Path::new("/usr/bin/python3").exists() {
        return eprintln!("skipped");
    }
    let (server, mut h, _) = place();
    let name = format!("argonaut-{}", std::process::id());
    let _open =
        net::UnixListener::bind_addr(&net::SocketAddr::from_abstract_name(&name).unwrap()).unwrap();
    let knock = format!(
        r#"/usr/bin/python3 -c 'import socket; socket.socket(socket.AF_UNIX).connect("\0{name}"); print("in")' 2>&1 | tail -1"#
    );
    let (_, out) = run(&server, &mut h, json!({"command":knock,"why":"w"}), false);
    assert!(out.contains("PermissionError"), "{out}");
}
/// A worktree reads the folder of its repository, and only when that one points back.
#[test]
fn a_worktree_finds_its_git_and_a_made_up_one_does_not() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (server, mut h, project) = place();
    let tree = server.root.path().join("tree");
    git(&project, &["worktree", "add", "-q", tree.to_str().unwrap()]);
    h.send(json!({"do":"project","chat":"aa","path":tree}));
    h.wait("project");
    let ask = json!({"command":"git log --format=%s","why":"w"});
    assert_eq!(run(&server, &mut h, ask, false).1, "exit code 0\nfirst");
    let far = server.root.path().join(".ssh");
    fs::write(tree.join(".git"), format!("gitdir: {}\n", far.display())).unwrap();
    let ask = json!({"command":format!("cat {}/id", far.display()),"why":"w"});
    assert!(
        run(&server, &mut h, ask, false)
            .1
            .starts_with("exit code 1")
    );
}
/// One step of free mode, without a hand on a button. What the chat shows of it, and what the model hears.
fn alone(server: &Server, h: &mut Hub, name: &str, input: V) -> (V, String) {
    server.json(json!({"content":[{"type":"tool_use","id":"c1","name":name,"input":input}],"stop_reason":"tool_use"}));
    server.json(answer("ok"));
    h.send(json!({"do":"send","chat":"aa","text":"go","mode":"free"}));
    server.sent();
    let out = told(&server.sent());
    while h.wait("message")["message"]["took"].is_null() {}
    let chat = read_chat(server);
    let message = list(&chat["messages"]).last().unwrap();
    (message["parts"][0].clone(), out)
}
#[test]
fn free_mode_asks_nothing_and_goes_nowhere() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (server, mut h, project) = place();
    let free = |chat: &str| json!({"do":"send","chat":chat,"text":"go","mode":"free"});
    // There has to be a project, and the fence around it.
    h.send(free("bb"));
    assert_eq!(h.wait("back")["text"], "go");
    h.send(json!({"do":"fence","on":false}));
    h.wait("fence");
    h.send(free("aa"));
    h.wait("back");
    h.send(json!({"do":"mode","chat":"aa","mode":"free"}));
    assert_eq!(h.wait("dialog")["mode"], V::Null);
    h.send(json!({"do":"fence","on":true}));
    h.wait("fence");

    let (part, out) = alone(
        &server,
        &mut h,
        "run_command",
        json!({"command":"echo in > c.txt; cat c.txt","why":"w"}),
    );
    assert_eq!((s(&part["place"]), s(&part["state"])), ("inside", "done"));
    assert_eq!(out, "exit code 0\nin");
    let (part, _) = alone(
        &server,
        &mut h,
        "write_file",
        json!({"path":"d.txt","content":"new\n","why":"w"}),
    );
    assert_eq!(part["state"], "done");
    assert_eq!(fs::read_to_string(project.join("d.txt")).unwrap(), "new\n");
    // An address nobody has named. That nothing answers there is another matter.
    let (part, _) = alone(
        &server,
        &mut h,
        "read_page",
        json!({"url":"http://127.0.0.1:1/x"}),
    );
    assert_eq!(part["state"], "done");
    for (name, input) in [
        (
            "run_command",
            json!({"command":"cat ../.ssh/id","why":"w","outside":true}),
        ),
        ("read_file", json!({"path":"../.ssh/id"})),
        (
            "write_file",
            json!({"path":"../stray","content":"x","why":"w"}),
        ),
    ] {
        let (part, out) = alone(&server, &mut h, name, input);
        assert_eq!(part["state"], "refused", "{name}");
        assert!(out.contains("free mode") && !out.contains("private-key"));
    }
    assert!(!server.root.path().join("stray").exists());

    // Root has its question, and the window of the system after it.
    call(
        &server,
        json!({"command":"id","why":"w","root":true,"outside":true}),
    );
    h.send(free("aa"));
    let system = server.sent()["system"].to_string();
    assert!(system.contains("free mode") && !system.contains("set outside to true"));
    let part = ask(&h);
    server.json(answer("ok"));
    h.send(json!({"do":"allow","chat":"aa","step":part["id"],"allow":false}));
    server.sent();
    while h.wait("message")["message"]["took"].is_null() {}

    // Another mode ends it at once, and the same switch lets a waiting step go.
    let file = server.root.path().join("state/argonaut/chats/aa.json");
    let kept: V = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(kept.get("free"), None);
    call(&server, json!({"command":"echo later","why":"w"}));
    h.send(json!({"do":"send","chat":"aa","text":"go","mode":"agent"}));
    server.sent();
    ask(&h);
    server.json(answer("ok"));
    h.send(json!({"do":"mode","chat":"aa","mode":"free"}));
    assert_eq!(told(&server.sent()), "exit code 0\nlater");
    while h.wait("message")["message"]["took"].is_null() {}

    // It is not in the file of the chat: an engine that does not find the grant of this login asks again.
    let open = |h: &mut Hub| {
        h.send(json!({"do":"open","chat":"aa"}));
        s(&h.wait("dialog")["mode"]).to_owned()
    };
    assert_eq!(open(&mut h), "free");
    drop(h);
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    assert_eq!(open(&mut h), "free");
    drop(h);
    let dir = walk(server.root.path(), "aa.free").expect("the grant");
    fs::remove_file(dir).unwrap();
    let mut h = server.hub();
    h.send(json!({"do":"hello","tools":true}));
    h.wait("hello");
    assert_eq!(open(&mut h), "agent");
    call(&server, json!({"command":"echo x","why":"w"}));
    h.send(json!({"do":"retry","chat":"aa","id":list(&read_chat(&server)["messages"]).last().unwrap()["id"]}));
    server.sent();
    ask(&h);
}
fn read_chat(server: &Server) -> V {
    let file = server.root.path().join("state/argonaut/chats/aa.json");
    serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap()
}
fn walk(at: &std::path::Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(at).ok()?.flatten().find_map(|e| {
        let p = e.path();
        match p.is_dir() && !p.is_symlink() {
            true => walk(&p, name),
            false => p.ends_with(name).then_some(p),
        }
    })
}
