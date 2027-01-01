//! One question to several models, and what becomes of their answers.
mod common;
use argonaut_engine::{fence, list, s, storage::*};
use common::{Hub, link};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

fn say(text: &str) -> V {
    json!({"content":[{"type":"text","text":text}],"stop_reason":"end_turn","usage":{"input_tokens":10,"output_tokens":5}})
}
fn tool(name: &str, input: V) -> V {
    json!({"content":[{"type":"tool_use","id":"c1","name":name,"input":input}],"stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":5}})
}
/// Each model says something else, so it does not matter who asks first.
type Says = Box<dyn Fn(&str, &V) -> V + Send + Sync>;
struct Stand {
    root: tempfile::TempDir,
    asked: Arc<Mutex<Vec<V>>>,
}
impl Stand {
    fn new(says: Says) -> (Self, Hub) {
        let around = fs::canonicalize(std::env::temp_dir()).unwrap();
        let root = tempfile::tempdir_in(around).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let models = json!([{"id":"one"},{"id":"two"},{"id":"three"}]);
        let provider =
            json!({"id":"a","type":"anthropic","url":url,"key":"sk-fixture","models":models});
        store(
            &root.path().join("cfg/argonaut/config.json"),
            &json!({"model":"a/one","providers":[provider]}),
        )
        .unwrap();
        fs::create_dir(root.path().join("bin")).unwrap();
        for tool in ["sh", "bash", "cat", "git", "timeout", "rm", "bwrap"] {
            link(&root.path().join("bin"), tool)
        }
        let asked = Arc::new(Mutex::new(vec![]));
        let (seen, says) = (asked.clone(), Arc::new(says));
        std::thread::spawn(move || {
            for socket in server.incoming().map_while(Result::ok) {
                let (seen, says) = (seen.clone(), says.clone());
                std::thread::spawn(move || {
                    let mut buf = BufReader::new(&socket);
                    let (mut len, mut counts) = (0, false);
                    for line in buf.by_ref().lines().map_while(Result::ok) {
                        if line.is_empty() {
                            break;
                        }
                        counts |= line.contains("count_tokens");
                        if let Some(n) = line.to_lowercase().strip_prefix("content-length: ") {
                            len = n.parse().unwrap()
                        }
                    }
                    let mut body = vec![0; len];
                    let whole = buf.read_exact(&mut body).is_ok();
                    let Some::<V>(body) =
                        whole.then(|| serde_json::from_slice(&body).ok()).flatten()
                    else {
                        return;
                    };
                    let (status, text) = if counts {
                        (404, json!({}))
                    } else {
                        seen.lock().unwrap().push(body.clone());
                        (200, says(s(&body["model"]), &body))
                    };
                    let text = text.to_string();
                    let _ = write!(
                        &socket,
                        "HTTP/1.1 {status} test\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                        text.len()
                    );
                });
            }
        });
        let mut h = Hub::start(root.path());
        h.wait("draft");
        h.send(json!({"do":"hello","tools":true}));
        assert_eq!(h.wait("hello")["race"], true);
        (Self { root, asked }, h)
    }
    fn at(&self, path: &str) -> PathBuf {
        self.root.path().join(path)
    }
    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=a", "-c", "user.email=a@b"])
            .args(args)
            .current_dir(self.at("work"))
            .env("HOME", self.root.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap()
    }
    fn project(&self) -> PathBuf {
        let dir = self.at("work");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("a.txt"), "old\n").unwrap();
        self.git(&["init", "-q"]);
        self.git(&["add", "."]);
        self.git(&["commit", "-qm", "first"]);
        dir
    }
    fn chat(&self, id: &str) -> V {
        read(self.at(&format!("state/argonaut/chats/{id}.json"))).unwrap_or_default()
    }
    fn chats(&self) -> usize {
        fs::read_dir(self.at("state/argonaut/chats"))
            .unwrap()
            .count()
    }
    /// Until all of them have answered.
    fn done(&self, h: &Hub, chats: &[String]) {
        let end = Instant::now() + common::LONG;
        while Instant::now() < end {
            let rows = h.wait("chats");
            let busy = |r: &V| r["busy"] == true && chats.iter().any(|c| *c == s(&r["id"]));
            if !list(&rows).iter().any(busy) {
                return;
            }
        }
        panic!("they still work")
    }
    fn nothing_left(&self) {
        let (end, dir) = (
            Instant::now() + common::LONG,
            self.at("state/argonaut-races"),
        );
        while fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some()) {
            assert!(Instant::now() < end, "the copies are still there");
            std::thread::sleep(Duration::from_millis(10))
        }
    }
}
fn ids(v: &V) -> Vec<String> {
    list(v).iter().map(|c| s(c).to_owned()).collect()
}
/// How often a model has had the word.
fn turns(body: &V) -> usize {
    list(&body["messages"])
        .iter()
        .filter(|m| m["role"] == "assistant")
        .count()
}
fn last(chat: &V) -> &V {
    list(&chat["messages"]).last().unwrap()
}

#[test]
fn the_answer_that_is_taken_is_the_chat_from_then_on() {
    let (t, mut h) = Stand::new(Box::new(|model, _| say(&format!("I am {model}"))));
    h.send(json!({"do":"send","chat":"","text":"first words","model":"a/one","mode":"agent"}));
    let of = s(&h.wait("dialog")["id"]).to_owned();
    t.done(&h, std::slice::from_ref(&of));
    h.send(json!({"do":"rename","chat":of,"title":"My own name"}));
    h.send(json!({"do":"pin","chat":of,"on":true}));

    let shot = t.at("shot.txt");
    fs::write(&shot, "a file\n").unwrap();
    h.send(json!({"do":"race","act":"start","chat":of,"models":["a/two","a/three"],"text":"who are you?",
        "files":[shot],"with":[],"mode":"agent"}));
    let race = h.wait("race");
    let chats = ids(&race["chats"]);
    assert_eq!((chats.len(), s(&race["of"])), (2, of.as_str()));
    t.done(&h, &chats);
    for (id, model) in chats.iter().zip(["two", "three"]) {
        let c = t.chat(id);
        assert_eq!(
            list(&c["messages"]).len(),
            4,
            "what was said before is there"
        );
        assert_eq!(last(&c)["parts"][0]["text"], format!("I am {model}"));
        // each has the file for itself
        let file = Path::new(s(&c["messages"][2]["files"][0]["path"]));
        assert!(file.parent().unwrap().ends_with(id) && file.exists());
    }
    // the question can be looked at, and goes on only once there is an answer
    h.send(json!({"do":"open","chat":chats[1]}));
    let d = h.wait("dialog");
    assert_eq!(
        (&d["race"]["at"], &d["race"]["copy"]),
        (&json!(1), &json!(false))
    );
    h.send(json!({"do":"send","chat":chats[1],"text":"more"}));
    assert_eq!(h.wait("back")["text"], "more");

    h.send(json!({"do":"race","act":"take","chat":chats[1]}));
    let took = h.wait("race");
    assert_eq!(
        (s(&took["took"]), s(&took["was"])),
        (chats[1].as_str(), of.as_str())
    );
    assert_eq!(ids(&took["gone"]), [chats[0].clone()]);
    let c = t.chat(&chats[1]);
    assert_eq!(
        (t.chats(), &c["title"], &c["pinned"]),
        (1, &json!("My own name"), &json!(true))
    );
    assert_eq!((&c["model"], &c["race"]), (&json!("a/three"), &V::Null));
    assert_eq!(c["messages"][2]["beat"][0]["model"], "a/two");
    h.send(json!({"do":"send","chat":chats[1],"text":"go on"}));
    h.wait("dialog");
    t.done(&h, &chats[1..]);
    assert_eq!(list(&t.chat(&chats[1])["messages"]).len(), 6);
    // all three answers were paid, and each is counted once
    h.send(json!({"do":"spending"}));
    let all = h.wait("spending");
    assert_eq!(all["total"]["answers"], 4, "{all}");
    assert_eq!(
        all["chats"][0]["answers"], 3,
        "two of them in the chat that goes on"
    );
}
#[test]
fn what_can_not_be_asked_comes_back() {
    let (t, mut h) = Stand::new(Box::new(|_, _| say("yes")));
    let ask = |models: V, text: &str| json!({"do":"race","act":"start","chat":"","models":models,"text":text,"files":[],"with":[]});
    for models in [
        json!(["a/one"]),
        json!(["a/one", "a/one"]),
        json!(["a/one", "b/none"]),
        json!(["a/one", "a/two", "a/three", "a/four", "a/five"]),
    ] {
        h.send(ask(models, "words"));
        assert_eq!(h.wait("back")["text"], "words");
    }
    // one goes, then the last one, and the words come back
    h.send(ask(json!(["a/one", "a/two"]), "words"));
    let chats = ids(&h.wait("race")["chats"]);
    t.done(&h, &chats);
    assert_eq!(t.chat(&chats[0])["title"], "words");
    h.send(json!({"do":"race","act":"drop","chat":chats[0]}));
    let said = h.wait("race");
    assert_eq!(
        (&said["took"], ids(&said["gone"])),
        (&V::Null, vec![chats[0].clone()])
    );
    h.send(json!({"do":"race","act":"end","chat":chats[1]}));
    let said = h.wait("race");
    assert_eq!(
        (&said["took"], &said["text"]),
        (&json!(""), &json!("words"))
    );
    assert_eq!(t.chats(), 0);
}
/// Each writes its own name into the same file, one with a tool and one with a command.
fn writers(model: &str, body: &V) -> V {
    match (model, turns(body)) {
        ("one", 0) => tool(
            "edit_file",
            json!({"path":"a.txt","old":"old","new":"one","why":"w"}),
        ),
        ("two", 0) => tool(
            "run_command",
            json!({"command":"echo two > a.txt; echo more > b.txt","why":"w"}),
        ),
        _ => say("done"),
    }
}
#[test]
fn each_works_in_a_copy_and_one_comes_into_the_project() {
    if fence::missing().is_some() {
        return eprintln!("skipped: {:?}", fence::missing());
    }
    let (t, mut h) = Stand::new(Box::new(writers));
    let dir = t.project();
    let start = json!({"do":"race","act":"start","chat":"","project":dir,"models":["a/one","a/two"],"text":"write",
        "files":[],"with":[],"mode":"agent"});
    h.send(start.clone());
    let chats = ids(&h.wait("race")["chats"]);
    t.done(&h, &chats);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "old\n");
    assert!(!dir.join("b.txt").exists());
    let two = t.chat(&chats[1]);
    assert_eq!(
        two["project"],
        json!(dir),
        "for its owner it is the project"
    );
    assert_eq!(
        last(&two)["parts"][0]["state"],
        "done",
        "nobody was asked: {two}"
    );
    let told = t.asked.lock().unwrap()[0]["system"].to_string();
    assert!(told.contains("argonaut-races") && told.contains("a copy of"));

    h.send(json!({"do":"race","act":"take","chat":chats[0]}));
    let took = h.wait("race");
    assert_eq!(took["files"], json!(["a.txt"]), "{took}");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "one\n");
    let c = t.chat(&chats[0]);
    assert!(
        !c.to_string().contains("argonaut-races"),
        "no word of the copy is left: {c}"
    );
    assert_eq!(c["messages"][0]["mode"], "agent");
    // its step can be taken back like any other
    let step = last(&c)["parts"][0]["id"].clone();
    h.send(json!({"do":"undo","chat":chats[0],"steps":[step]}));
    assert_eq!(h.wait("changes")["undo"]["rows"][0]["result"], "undone");
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "old\n");
    t.nothing_left();
    assert_eq!(t.git(&["worktree", "list"]).lines().count(), 1);

    // somebody has changed the same line meanwhile
    h.send(start);
    let chats = ids(&h.wait("race")["chats"]);
    t.done(&h, &chats);
    fs::write(dir.join("a.txt"), "mine\n").unwrap();
    h.send(json!({"do":"race","act":"take","chat":chats[1]}));
    assert_eq!(h.wait("race")["conflicts"], json!(["a.txt"]));
    assert!(!dir.join("b.txt").exists(), "all of it or nothing");
    h.send(json!({"do":"race","act":"take","chat":chats[1],"files":false}));
    assert_eq!(h.wait("race")["took"], json!(chats[1]));
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "mine\n");
    let c = t.chat(&chats[1]);
    assert!(
        s(&list(&c["messages"][0]["context"]).last().unwrap()["text"])
            .contains("without its files")
    );
    t.nothing_left();
}
#[test]
fn without_a_fence_a_command_is_asked_for() {
    let (t, mut h) = Stand::new(Box::new(writers));
    let dir = t.project();
    h.send(json!({"do":"fence","on":false}));
    h.wait("config");
    h.send(json!({"do":"race","act":"start","chat":"","project":dir,"models":["a/one","a/two"],"text":"write",
        "files":[],"with":[],"mode":"agent"}));
    let chats = ids(&h.wait("race")["chats"]);
    // an edit of the copy is no loss, and a command reaches everything
    loop {
        let rows = h.wait("chats");
        let is = |id: &str, k: &str| {
            list(&rows)
                .iter()
                .any(|r| s(&r["id"]) == id && r[k] == true)
        };
        assert!(!is(&chats[0], "asks"), "{rows}");
        if is(&chats[1], "asks") && !is(&chats[0], "busy") {
            break;
        }
    }
    let (one, two) = (t.chat(&chats[0]), t.chat(&chats[1]));
    assert_eq!(last(&one)["parts"][0]["state"], "done", "{one}");
    assert_eq!(last(&two)["parts"][0]["state"], "ask", "{two}");
    assert!(one["trusted"] != true && two["trusted"] != true);
    assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "old\n");
    let step = last(&two)["parts"][0]["id"].clone();
    h.send(json!({"do":"allow","chat":chats[1],"step":step,"allow":false}));
    t.done(&h, &chats);
    h.send(json!({"do":"race","act":"end","chat":chats[0]}));
    assert_eq!(h.wait("race")["text"], "write");
    t.nothing_left();
}
#[test]
fn a_plan_is_taken_before_it_is_approved() {
    let (t, mut h) = Stand::new(Box::new(|model, body| match turns(body) {
        0 => tool(
            "propose_plan",
            json!({"goal":format!("as {model} sees it"),"steps":[{"id":"1","text":"do it"}]}),
        ),
        _ => say("as you like"),
    }));
    let dir = t.project();
    h.send(json!({"do":"race","act":"start","chat":"","project":dir,"models":["a/one","a/two"],"text":"plan it",
        "files":[],"with":[],"mode":"plan"}));
    let chats = ids(&h.wait("race")["chats"]);
    let waits = |h: &Hub| loop {
        let rows = h.wait("chats");
        if list(&rows).iter().filter(|r| r["asks"] == true).count() == 2 {
            return;
        }
    };
    waits(&h);
    assert!(
        !t.at("state/argonaut-races").exists(),
        "a plan changes nothing, so there is no copy"
    );
    let part = last(&t.chat(&chats[0]))["parts"][0].clone();
    let yes = json!({"do":"plan","chat":chats[0],"step":part["id"],"revision":part["args"]["revision"],"digest":part["args"]["digest"],"choice":"approve"});
    h.send(yes.clone());
    assert!(s(&h.wait("note")).contains("Take one"));
    h.send(json!({"do":"race","act":"take","chat":chats[0]}));
    assert_eq!(h.wait("race")["took"], json!(chats[0]));
    h.send(yes);
    h.wait("decided");
    t.done(&h, &chats);
    assert_eq!(t.chats(), 1);
}
