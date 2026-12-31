//! Two computers and the real sync server between them.
mod common;
use argonaut_engine::{
    link::{
        Keys, Place,
        doc::{self, Join},
    },
    list, s,
    storage::{self, Paths},
};
use argonaut_sync::{Config, Limits, Server as Sync, Store, app};
use common::{
    Hub,
    server::{Server, answer},
};
use serde_json::{Value as V, json};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

struct Middle {
    url: String,
    dir: tempfile::TempDir,
    rt: Option<tokio::runtime::Runtime>,
    port: u16,
}
impl Middle {
    fn new() -> Self {
        let mut m = Self {
            url: String::new(),
            dir: tempfile::tempdir().unwrap(),
            rt: None,
            port: 0,
        };
        m.up();
        m.url = format!("http://127.0.0.1:{}", m.port);
        m
    }
    fn up(&mut self) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let store = Store::open(&self.dir.path().join("sync.db"), Limits::default()).unwrap();
        let sync = Sync::new(
            store,
            Config {
                invite: Some("friends".into()),
                wait: Duration::from_secs(3),
            },
        );
        let at = ("127.0.0.1", self.port);
        let listener = rt.block_on(tokio::net::TcpListener::bind(at)).unwrap();
        self.port = listener.local_addr().unwrap().port();
        rt.spawn(async move { axum::serve(listener, app(sync)).await.unwrap() });
        self.rt = Some(rt);
    }
    fn down(&mut self) {
        self.rt.take().unwrap().shutdown_background();
    }
}
fn until(h: &Hub, what: &str, fits: impl Fn(&V) -> bool) -> V {
    let end = Instant::now() + Duration::from_secs(10);
    let mut seen = vec![];
    while Instant::now() < end {
        let Ok(v) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| h.next())) else {
            break;
        };
        if fits(&v) {
            return v;
        }
        seen.push(v.to_string().chars().take(300).collect::<String>())
    }
    panic!("no {what} in {seen:#?}")
}
fn in_step(h: &Hub) -> V {
    until(h, "link ok", |v| v["link"]["state"] == "ok")["link"].clone()
}
fn row<'a>(v: &'a V, id: &str) -> Option<&'a V> {
    list(&v["chats"]).iter().find(|c| c["id"] == id)
}
fn chat(root: &Path, id: &str) -> Option<V> {
    storage::read(root.join(format!("state/argonaut/chats/{id}.json"))).ok()
}
fn soon(what: &str, fits: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !fits() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20))
    }
}
/// The second computer has nothing yet.
fn empty() -> Server {
    let s = Server::new("anthropic");
    fs::remove_dir_all(s.root.path().join("state/argonaut/chats")).unwrap();
    s
}
fn ask(server: &Server, h: &mut Hub, id: &str, text: &str, said: &str) {
    server.json(answer(said));
    h.send(json!({"do":"send","chat":id,"text":text,"files":[]}));
    server.sent();
    until(h, said, |v| {
        let m = if v["live"].is_object() {
            &v["live"]["message"]
        } else {
            &v["message"]["message"]
        };
        m["role"] == "assistant" && m.get("took").is_some()
    });
}
fn pair(m: &Middle) -> (Server, Hub, Server, Hub) {
    let (a, b) = (Server::new("anthropic"), empty());
    let (mut ha, mut hb) = (a.hub(), b.hub());
    ha.send(json!({"do":"link","act":"start","server":m.url,"invite":"friends","name":"desk"}));
    in_step(&ha);
    ha.send(json!({"do":"link","act":"code"}));
    let code = until(&ha, "code", |v| v["linking"]["code"].is_string());
    hb.send(json!({"do":"link","act":"join","code":code["linking"]["code"],"name":"lap"}));
    in_step(&hb);
    (a, ha, b, hb)
}
#[test]
fn a_chat_goes_there_and_back() {
    let m = Middle::new();
    let (a, mut ha, b, mut hb) = pair(&m);
    assert!(chat(b.root.path(), "aa").is_some());
    // Both know of each other.
    let v = until(&ha, "both", |v| list(&v["link"]["devices"]).len() == 2);
    assert_eq!(v["link"]["devices"][0]["name"], "desk");
    assert_eq!(v["link"]["devices"][0]["here"], true);
    assert_eq!(v["link"]["devices"][1]["name"], "lap");
    hb.send(json!({"do":"open","chat":"aa"}));
    ask(&a, &mut ha, "aa", "hello from the desk", "the first answer");
    let v = until(&hb, "sync", |v| v["sync"]["chat"] == "aa");
    assert_eq!(v["sync"]["messages"][0]["text"], "hello from the desk");
    let v = until(&hb, "row", |v| row(v, "aa").is_some());
    assert_eq!(row(&v, "aa").unwrap()["from"], "desk");
    ask(&b, &mut hb, "aa", "and on from here", "the second answer");
    let v = until(&ha, "sync", |v| v["sync"]["chat"] == "aa");
    assert_eq!(list(&v["sync"]["messages"]).len(), 4);
    soon("the same on both", || {
        let paths = |r: &Path| Paths {
            home: r.into(),
            config: r.join("cfg/argonaut/config.json"),
            state: r.join("state/argonaut"),
        };
        let at = |r: &Path| doc::hash(&doc::pack(&chat(r, "aa").unwrap(), &paths(r)));
        at(a.root.path()) == at(b.root.path())
    });
    // A name and an end travel too.
    ha.send(json!({"do":"rename","chat":"aa","title":"our talk"}));
    until(&hb, "name", |v| {
        row(v, "aa").is_some_and(|c| c["title"] == "our talk")
    });
    hb.send(json!({"do":"delete","chat":"aa"}));
    until(&ha, "end", |v| {
        v["chats"].is_array() && row(v, "aa").is_none()
    });
    assert!(chat(a.root.path(), "aa").is_none());
}
#[test]
fn the_server_sees_nothing_and_attachments_come_along() {
    let m = Middle::new();
    let (a, mut ha, b, hb) = pair(&m);
    let file = a.root.path().join("notes.txt");
    fs::write(&file, "the heron stands at the river").unwrap();
    a.json(answer("a secret answer about herons"));
    ha.send(json!({"do":"send","chat":"bb","text":"what is a heron","files":[file]}));
    a.sent();
    until(&hb, "sync", |v| v["sync"]["chat"] == "bb");
    let there = chat(b.root.path(), "bb").unwrap();
    let path = s(&there["messages"][0]["files"][0]["path"]);
    assert!(path.starts_with(b.root.path().to_str().unwrap()), "{path}");
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "the heron stands at the river"
    );
    for name in ["sync.db", "sync.db-wal"] {
        let raw = fs::read(m.dir.path().join(name)).unwrap_or_default();
        for word in ["heron", "desk", "messages", "bb\"", "notes"] {
            let found = raw.windows(word.len()).any(|w| w == word.as_bytes());
            assert!(!found, "{word} in {name}");
        }
    }
}
#[test]
fn what_both_have_said_alone_is_kept_from_both() {
    let mut m = Middle::new();
    let (a, mut ha, b, mut hb) = pair(&m);
    until(&ha, "both", |v| list(&v["link"]["devices"]).len() == 2);
    m.down();
    ask(&a, &mut ha, "aa", "only at the desk", "one");
    ask(&b, &mut hb, "aa", "only on the lap", "two");
    until(&ha, "away", |v| v["link"]["state"] == "away");
    until(&hb, "away", |v| v["link"]["state"] == "away");
    m.up();
    ha.send(json!({"do":"link","act":"now"}));
    in_step(&ha);
    hb.send(json!({"do":"link","act":"now"}));
    let texts = |root: &Path| {
        let mut all: Vec<String> = fs::read_dir(root.join("state/argonaut/chats"))
            .unwrap()
            .filter_map(|f| storage::read(f.unwrap().path()).ok())
            .filter_map(|c| c["messages"][0]["text"].as_str().map(str::to_owned))
            .collect();
        all.sort();
        all
    };
    for root in [a.root.path(), b.root.path()] {
        soon("both talks on both", || {
            texts(root) == ["only at the desk", "only on the lap"]
        });
    }
    assert_eq!(
        chat(b.root.path(), "aa").unwrap()["messages"][0]["text"],
        "only at the desk"
    );
}
#[test]
fn a_running_answer_is_not_disturbed() {
    let m = Middle::new();
    let (a, mut ha, b, mut hb) = pair(&m);
    until(&ha, "both", |v| list(&v["link"]["devices"]).len() == 2);
    // The lap waits for its answer while the desk is faster.
    hb.send(json!({"do":"send","chat":"aa","text":"slow question","files":[]}));
    until(&hb, "run", |v| {
        v["message"]["message"]["role"] == "assistant" || v["live"].is_object()
    });
    ask(&a, &mut ha, "aa", "quick question", "quick");
    std::thread::sleep(Duration::from_millis(500));
    let now = chat(b.root.path(), "aa").unwrap();
    assert_eq!(now["messages"][0]["text"], "slow question");
    b.json(answer("slow"));
    b.sent();
    // Then both are there: theirs under the old name, the own one as a copy.
    soon("a copy", || {
        fs::read_dir(b.root.path().join("state/argonaut/chats"))
            .unwrap()
            .count()
            == 3
    });
    soon("the copy goes back", || {
        fs::read_dir(a.root.path().join("state/argonaut/chats"))
            .unwrap()
            .count()
            == 3
    });
    let now = chat(b.root.path(), "aa").unwrap();
    assert_eq!(now["messages"][0]["text"], "quick question");
}
#[test]
fn an_invite_a_wrong_code_and_the_end() {
    let m = Middle::new();
    let a = Server::new("anthropic");
    let mut h = a.hub();
    h.send(json!({"do":"link"}));
    assert_eq!(h.wait("link")["on"], false);
    let fail = |h: &Hub| {
        let v = until(h, "error", |v| v["linking"]["error"].is_string());
        s(&v["linking"]["error"]).to_owned()
    };
    h.send(json!({"do":"link","act":"start","server":m.url,"invite":"enemies"}));
    assert_eq!(fail(&h), "this server wants its invite");
    h.send(json!({"do":"link","act":"start","server":"http://example.org"}));
    assert_eq!(fail(&h), "Use an address with https");
    h.send(json!({"do":"link","act":"join","code":"argonaut-link:x/abc"}));
    assert_eq!(fail(&h), "This is not a whole code");
    let stranger = Place::new(m.url.clone(), "x").unwrap().code();
    h.send(json!({"do":"link","act":"join","code":stranger}));
    assert!(fail(&h).contains("no longer there"));
    assert!(!a.root.path().join("cfg/argonaut/link.json").exists());
    h.send(json!({"do":"link","act":"start","server":m.url,"invite":"friends"}));
    assert_eq!(in_step(&h)["chats"], 2);
    let file = a.root.path().join("cfg/argonaut/link.json");
    let mode = std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&file).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    // It goes on by itself after a restart.
    drop(h);
    let mut h = a.hub();
    in_step(&h);
    h.send(json!({"do":"link","act":"erase"}));
    until(&h, "off", |v| v["link"]["on"] == false);
    assert!(!file.exists());
    assert!(chat(a.root.path(), "aa").is_some());
}
#[test]
fn a_server_that_was_set_back_gets_everything_again() {
    let mut m = Middle::new();
    let (a, mut ha, b, hb) = pair(&m);
    until(&ha, "both", |v| list(&v["link"]["devices"]).len() == 2);
    // A copy of the store from now, and more is said afterwards.
    m.down();
    std::thread::sleep(Duration::from_millis(100));
    let db = m.dir.path().join("sync.db");
    let wal = m.dir.path().join("sync.db-wal");
    let old = (fs::read(&db).unwrap(), fs::read(&wal).ok());
    m.up();
    ha.send(json!({"do":"link","act":"now"}));
    in_step(&ha);
    ask(&a, &mut ha, "aa", "after the copy", "yes");
    in_step(&ha);
    m.down();
    std::thread::sleep(Duration::from_millis(100));
    fs::write(&db, old.0).unwrap();
    let _ = fs::remove_file(m.dir.path().join("sync.db-shm"));
    match old.1 {
        Some(w) => fs::write(&wal, w).unwrap(),
        None => drop(fs::remove_file(&wal)),
    }
    m.up();
    let rows = |r: &Path| {
        fs::read_dir(r.join("state/argonaut/chats"))
            .unwrap()
            .count()
    };
    drop(hb);
    drop(ha);
    let ha = a.hub();
    in_step(&ha);
    let hb = b.hub();
    in_step(&hb);
    soon("it is on the lap", || {
        chat(b.root.path(), "aa").is_some_and(|c| c["messages"][0]["text"] == "after the copy")
    });
    // The older one has not won here, and nothing was made twice.
    let own = chat(a.root.path(), "aa").unwrap();
    assert_eq!(own["messages"][0]["text"], "after the copy");
    assert_eq!((rows(a.root.path()), rows(b.root.path())), (2, 2));
}
#[test]
fn a_box_opens_only_with_the_key_and_under_its_name() {
    let keys = Keys::of(&[7; 32]);
    let id = keys.name('c', "aa");
    assert!(id.starts_with('c') && id.len() == 33);
    assert_ne!(id, Keys::of(&[8; 32]).name('c', "aa"));
    let text = "words ".repeat(1000);
    let sealed = keys.seal(&id, text.as_bytes()).unwrap();
    assert!(sealed.len() < 200, "it is packed: {}", sealed.len());
    assert_ne!(sealed, keys.seal(&id, text.as_bytes()).unwrap());
    assert_eq!(keys.open(&id, &sealed).unwrap(), text.as_bytes());
    assert!(keys.open(&keys.name('c', "bb"), &sealed).is_err());
    assert!(Keys::of(&[8; 32]).open(&id, &sealed).is_err());
    for at in [1, 20, 40, sealed.len() - 1] {
        let mut bad = sealed.clone();
        bad[at] ^= 1;
        assert!(keys.open(&id, &bad).is_err(), "{at}");
    }
    for cut in [0, 1, 10, 33, 40] {
        assert!(keys.open(&id, &sealed[..cut]).is_err());
    }
    let mut newer = sealed.clone();
    newer[0] = 2;
    assert!(keys.open(&id, &newer).unwrap_err().contains("newer"));
}
#[test]
fn a_code_is_whole_or_refused() {
    let p = Place::new("https://sync.example.org".into(), "desk").unwrap();
    let code = p.code();
    assert!(code.starts_with("argonaut-link:sync.example.org/"));
    let q = Place::join(&format!(" {code}\n"), "lap").unwrap();
    assert!(q.root == p.root && q.server == p.server && q.device != p.device);
    let mut bad = code.clone().into_bytes();
    let at = bad.len() - 20;
    bad[at] = if bad[at] == b'A' { b'B' } else { b'A' };
    for bad in [
        String::from_utf8(bad).unwrap(),
        code[..code.len() - 3].into(),
        code.replace("argonaut-link:", ""),
        String::new(),
    ] {
        assert!(Place::join(&bad, "lap").is_err(), "{bad}");
    }
}
#[test]
fn a_chat_looks_the_same_after_the_way_there() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| {
        let home = dir.path().join(name);
        Paths {
            config: home.join(".config/argonaut/config.json"),
            state: home.join(".local/state/argonaut"),
            home,
        }
    };
    let (a, b) = (at("a"), at("b"));
    fs::create_dir_all(a.home.join("code/x")).unwrap();
    fs::create_dir_all(b.home.join("code/x")).unwrap();
    let own = a.state.join("files/aa");
    let chat = json!({
        "id":"aa","title":"t","trusted":true,"mute":true,"updated":5,"project":a.home.join("code/x"),
        "messages":[{"id":"1","role":"user","text":"x","files":[
            {"name":"a.png","kind":"image","path":own.join("q1.png")},
            {"name":"big.zip","kind":"other","path":"/data/big.zip"},
            {"name":"odd","kind":"image","path":"/etc/passwd"}
        ],"queued":[{"text":"y","files":[{"name":"b","kind":"text","path":own.join("q2.txt")}]}]}]
    });
    let doc = doc::pack(&chat, &a);
    assert_eq!(doc["project"], "~/code/x");
    assert!(doc.get("trusted").is_none() && doc.get("mute").is_none());
    assert_eq!(doc::attached(&doc), ["q1.png", "q2.txt"]);
    let there = doc::unpack(&doc, "desk", None, &b).unwrap();
    assert_eq!(there["project"], json!(b.home.join("code/x")));
    let files = &there["messages"][0]["files"];
    assert_eq!(files[0]["path"], json!(b.state.join("files/aa/q1.png")));
    assert_eq!(files[1]["path"], "/data/big.zip");
    // A picture is only ever read from our own copies.
    assert_eq!(files[2]["path"], "");
    // No such folder over there: the chat has none, and the first computer keeps its own.
    fs::remove_dir_all(b.home.join("code")).unwrap();
    let there = doc::unpack(&doc, "desk", Some(&json!({"trusted":true})), &b).unwrap();
    assert!(there.get("project").is_none() && there["trusted"] == true);
    let mut back = doc::pack(&there, &b);
    back["messages"][0]["files"][2]["path"] = json!("/etc/passwd");
    assert_eq!(doc::hash(&back), doc::hash(&doc));
    // Names that would leave the folder are no names.
    let bad = json!({"id":"aa","messages":[{"files":[{"kind":"image","path":"{files}/../../x"}]}]});
    assert!(doc::attached(&bad).is_empty());
    let there = doc::unpack(&bad, "", None, &b).unwrap();
    assert_eq!(there["messages"][0]["files"][0]["path"], "");
    assert!(doc::unpack(&json!({"id":"../x","messages":[]}), "", None, &b).is_none());
}
#[test]
fn whose_chat_it_is_now() {
    let c = |ids: &[&str], title: &str, updated: u64| {
        let m: Vec<_> = ids.iter().map(|i| json!({"id":i,"text":i})).collect();
        json!({"id":"aa","title":title,"updated":updated,"messages":m})
    };
    let base = c(&["1", "2"], "t", 1);
    let h = doc::hash(&base);
    let more = c(&["1", "2", "3"], "t", 2);
    let other = c(&["1", "2", "4"], "t", 3);
    let less = c(&["1"], "t", 4);
    for (mine, theirs, known, want) in [
        (None, None, None, Join::Same),
        (None, Some(&base), None, Join::Theirs),
        (Some(&base), Some(&base), None, Join::Same),
        // Only one side has changed since.
        (Some(&base), Some(&more), Some(&h), Join::Theirs),
        (Some(&base), Some(&less), Some(&h), Join::Theirs),
        (Some(&more), Some(&base), Some(&h), Join::Mine),
        (Some(&base), None, Some(&h), Join::Theirs),
        // Something was said here, there it was deleted.
        (Some(&more), None, Some(&h), Join::Mine),
        (Some(&more), Some(&other), Some(&h), Join::Both),
        // They have never met.
        (Some(&base), Some(&more), None, Join::Theirs),
        (Some(&more), Some(&base), None, Join::Mine),
        (Some(&more), Some(&other), None, Join::Both),
        (
            Some(&c(&["1"], "a", 9)),
            Some(&c(&["1"], "b", 8)),
            None,
            Join::Mine,
        ),
        (
            Some(&c(&["1"], "a", 7)),
            Some(&c(&["1"], "b", 8)),
            None,
            Join::Theirs,
        ),
    ] {
        let got = doc::join(mine, theirs, known.map(String::as_str));
        assert_eq!(got, want, "{mine:?} {theirs:?}");
    }
}
