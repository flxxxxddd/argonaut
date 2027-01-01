//! Changes and every step from them to a server, in a repository that is there.
mod common;
use common::{Hub, server::*};
use serde_json::{Value as V, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

fn git(at: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(at)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
/// A project with a server, and with a change of every kind.
fn project(server: &Server) -> std::path::PathBuf {
    common::link(&server.root.path().join("bin"), "git");
    let far = server.root.path().join("far.git");
    let root = server.root.path().join("project");
    fs::create_dir_all(root.join("src")).unwrap();
    git(server.root.path(), &["init", "-q", "--bare", "far.git"]);
    git(&root, &["init", "-q", "-b", "main"]);
    for (k, v) in [
        ("user.name", "A tester"),
        ("user.email", "test@example.org"),
        ("commit.gpgsign", "false"),
    ] {
        git(&root, &["config", k, v]);
    }
    for (name, text) in [
        ("src/one.rs", "fn one() {\n    1\n}\n"),
        ("gone.txt", "away\n"),
        ("old name.txt", "the same words\nstand here\nas before\n"),
        ("kept.txt", "kept\n"),
    ] {
        fs::write(root.join(name), text).unwrap()
    }
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "feat: the first one"]);
    git(&root, &["remote", "add", "origin", far.to_str().unwrap()]);
    git(&root, &["push", "-qu", "origin", "main"]);
    root
}
struct Page {
    h: Hub,
    root: std::path::PathBuf,
}
impl Page {
    fn say(&mut self, more: V) {
        let mut c = json!({"do":"git","chat":"","project":self.root,"against":"work"});
        c.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        self.h.send(c)
    }
    fn look(&mut self) -> V {
        self.say(json!({}));
        self.h.wait("git")
    }
    /// A step, what it has said, and how things are then.
    fn act(&mut self, c: V) -> (V, V) {
        self.say(c);
        (self.h.wait("gitSaid"), self.h.wait("git"))
    }
    fn diff(&mut self, path: &str) -> V {
        self.say(json!({"act":"diff","path":path,"from":"","whole":false}));
        self.h.wait("gitDiff")
    }
}
fn states(v: &V) -> Vec<(&str, &str)> {
    let all = v["files"].as_array().unwrap().iter();
    all.map(|f| (f["path"].as_str().unwrap(), f["state"].as_str().unwrap()))
        .collect()
}
fn file<'a>(v: &'a V, path: &str) -> &'a V {
    let all = v["files"].as_array().unwrap();
    all.iter().find(|f| f["path"] == path).unwrap()
}

#[test]
fn a_change_goes_to_the_server() {
    let server = Server::new("anthropic");
    let root = project(&server);
    let mut p = Page {
        h: server.hub(),
        root: root.clone(),
    };
    let v = p.look();
    assert_eq!(
        (&v["branch"], &v["upstream"]),
        (&json!("main"), &json!("origin/main"))
    );
    assert!(states(&v).is_empty());
    assert_eq!(v["log"][0]["title"], "feat: the first one");
    assert_eq!(v["log"][0]["pushed"], true);

    fs::write(root.join("src/one.rs"), "fn one() {\n    2\n}\n").unwrap();
    fs::write(root.join("src/two.rs"), "fn two() {}\n").unwrap();
    fs::write(root.join("bits.bin"), b"a\0b").unwrap();
    fs::remove_file(root.join("gone.txt")).unwrap();
    fs::write(root.join("kept.txt"), "another\n").unwrap();
    git(&root, &["mv", "old name.txt", "new name.txt"]);
    let v = p.look();
    assert_eq!(
        states(&v),
        [
            ("bits.bin", "new"),
            ("gone.txt", "gone"),
            ("kept.txt", "changed"),
            ("new name.txt", "moved"),
            ("src/one.rs", "changed"),
            ("src/two.rs", "new"),
        ]
    );
    assert_eq!(file(&v, "bits.bin")["binary"], true);
    assert_eq!(file(&v, "new name.txt")["from"], "old name.txt");
    let one = file(&v, "src/one.rs");
    assert_eq!((&one["added"], &one["removed"]), (&json!(1), &json!(1)));
    let d = p.diff("src/one.rs");
    assert!(
        d["diff"].as_str().unwrap().contains("-    1\n+    2\n"),
        "{d}"
    );
    let d = p.diff("src/two.rs");
    assert!(d["diff"].as_str().unwrap().contains("+fn two() {}"), "{d}");
    assert_eq!(p.diff("bits.bin")["binary"], true);
    assert!(p.diff("../secret")["problem"].is_string());

    // one that somebody has written since is looked at again first
    let stale = file(&v, "src/one.rs").clone();
    fs::write(root.join("src/one.rs"), "fn one() {\n    33\n}\n").unwrap();
    let (said, v) = p.act(json!({"act":"commit","files":[stale],"message":"x"}));
    assert_eq!(said["ok"], false);
    assert!(
        said["text"].as_str().unwrap().contains("has changed"),
        "{said}"
    );

    // only what was chosen, what is new, gone and moved as well
    let chosen: Vec<V> = ["gone.txt", "new name.txt", "src/one.rs", "src/two.rs"]
        .iter()
        .map(|p| file(&v, p).clone())
        .collect();
    let message = "fix: a few things\n\nWith \"quotes\" and $words.";
    let (said, v) = p.act(json!({"act":"commit","files":chosen,"message":message}));
    assert_eq!(said["ok"], true, "{said}");
    assert!(
        said["text"]
            .as_str()
            .unwrap()
            .ends_with("fix: a few things")
    );
    assert_eq!(states(&v), [("bits.bin", "new"), ("kept.txt", "changed")]);
    assert_eq!(
        (&v["ahead"], &v["log"][0]["pushed"]),
        (&json!(1), &json!(false))
    );
    assert_eq!(git(&root, &["log", "-1", "--format=%B"]).trim(), message);

    // a hook has the last word, and is heard
    let hook = root.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'not today'\nexit 1\n").unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o700)).unwrap();
    let kept = json!([file(&v, "kept.txt")]);
    let (said, v) = p.act(json!({"act":"commit","files":kept,"message":"x"}));
    assert_eq!(
        (&said["ok"], &said["text"]),
        (&json!(false), &json!("not today"))
    );
    assert_eq!(v["ahead"], 1);
    fs::remove_file(hook).unwrap();

    let (said, v) = p.act(json!({"act":"push"}));
    assert_eq!(said["ok"], true, "{said}");
    assert_eq!(v["ahead"], 0);
    assert_eq!(v["log"][0]["pushed"], true);

    // a branch of its own, and what is new in it
    let (said, v) = p.act(json!({"act":"switch","name":"work","new":true}));
    assert_eq!((&said["ok"], &v["branch"]), (&json!(true), &json!("work")));
    let (said, _) = p.act(json!({"act":"switch","name":"--orphan","new":false}));
    assert_eq!(said["ok"], false);
    let kept = json!([file(&v, "kept.txt")]);
    p.act(json!({"act":"commit","files":kept,"message":"feat: another word"}));
    p.say(json!({"against":"branch"}));
    let v = p.h.wait("git");
    assert_eq!(states(&v), [("kept.txt", "changed")]);
    assert_eq!(
        (&v["base"], &v["waiting"]),
        (&json!("origin/main"), &json!(1))
    );
    let (said, v) = p.act(json!({"act":"push"}));
    assert_eq!(
        (&said["ok"], &v["upstream"]),
        (&json!(true), &json!("origin/work"))
    );

    // a server without pages has none to go to
    p.say(json!({"act":"request","title":"a","body":"b"}));
    assert_eq!(p.h.wait("gitSaid")["ok"], false);
    git(
        &root,
        &[
            "remote",
            "set-url",
            "origin",
            "git@gitlab.example.org:group/it.git",
        ],
    );
    p.say(json!({"act":"request","title":"a & b","body":"c"}));
    let url = p.h.wait("gitSaid")["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with("https://gitlab.example.org/group/it/-/merge_requests/new?"));
    assert!(
        url.contains("=work") && url.contains("=main") && url.contains("=a+%26+b"),
        "{url}"
    );
}
#[test]
fn a_repository_may_be_empty_or_not_there() {
    let server = Server::new("anthropic");
    common::link(&server.root.path().join("bin"), "git");
    let root = server.root.path().join("new");
    fs::create_dir(&root).unwrap();
    let mut p = Page {
        h: server.hub(),
        root: root.clone(),
    };
    assert_eq!(p.look()["none"], true);
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["config", "user.name", "A tester"]);
    git(&root, &["config", "user.email", "test@example.org"]);
    fs::write(root.join("a.txt"), "one\ntwo").unwrap();
    let v = p.look();
    assert_eq!(
        (&v["born"], states(&v)),
        (&json!(false), vec![("a.txt", "new")])
    );
    assert!(p.diff("a.txt")["diff"].as_str().unwrap().contains("+two"));
    let files = json!([file(&v, "a.txt")]);
    let (said, v) = p.act(json!({"act":"commit","files":files,"message":"first"}));
    assert_eq!(
        (&said["ok"], &v["born"]),
        (&json!(true), &json!(true)),
        "{said}"
    );
    let (said, _) = p.act(json!({"act":"push"}));
    assert_eq!(said["ok"], false);
}
#[test]
fn the_quick_model_finds_the_words() {
    let server = Server::new("anthropic");
    let config = server.root.path().join("cfg/argonaut/config.json");
    let mut c = argonaut_engine::storage::read(&config).unwrap();
    c["providers"][0]["models"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"quick","name":"quick"}));
    c["aliases"] = json!([{"id":"fast","name":"fast","model":"a/quick"}]);
    argonaut_engine::storage::store(&config, &c).unwrap();
    *server.quick.lock().unwrap() = Some(answer("```\nfix: one is two\n```"));
    let root = project(&server);
    fs::write(root.join("src/one.rs"), "fn one() {\n    2\n}\n").unwrap();
    fs::write(root.join(".env"), "TOKEN=private-thing\n").unwrap();
    let mut p = Page {
        h: server.hub(),
        root,
    };
    let v = p.look();
    p.say(json!({"act":"word","files":v["files"],"request":false}));
    let said = p.h.wait("gitSaid");
    assert_eq!(
        (&said["ok"], &said["text"]),
        (&json!(true), &json!("fix: one is two"))
    );
    let asked = server
        .asides
        .recv_timeout(common::LONG)
        .unwrap()
        .to_string();
    assert!(
        asked.contains("feat: the first one") && asked.contains("+    2"),
        "{asked}"
    );
    assert!(
        asked.contains(".env") && !asked.contains("private-thing"),
        "{asked}"
    );
}
