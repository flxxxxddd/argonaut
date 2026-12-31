use argonaut_sync::{Config, Limits, Server, Store, app};
use reqwest::{Client, Response, StatusCode};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const SPACE: &str = "0123456789abcdef0123456789abcdef";
struct At {
    url: String,
    http: Client,
    dir: tempfile::TempDir,
}
fn hash(v: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, v.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
async fn serve(dir: tempfile::TempDir, invite: Option<&str>, limits: Limits) -> At {
    let store = Store::open(&dir.path().join("sync.db"), limits).unwrap();
    let config = Config {
        invite: invite.map(Into::into),
        wait: Duration::from_secs(5),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/api/v1", listener.local_addr().unwrap());
    let app = app(Server::new(store, config));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    At {
        url,
        http: Client::new(),
        dir,
    }
}
async fn up() -> At {
    let at = serve(tempfile::tempdir().unwrap(), None, Limits::default()).await;
    assert_eq!(at.make("").await.status(), StatusCode::CREATED);
    at
}
impl At {
    async fn make(&self, invite: &str) -> Response {
        let body = json!({"id":SPACE,"token_hash":hash("key"),"invite":invite});
        let to = format!("{}/spaces", self.url);
        self.http.post(to).json(&body).send().await.unwrap()
    }
    async fn get(&self, path: &str) -> Response {
        let to = format!("{}/spaces/{SPACE}{path}", self.url);
        self.http.get(to).bearer_auth("key").send().await.unwrap()
    }
    async fn put(&self, id: &str, seen: i64, data: &[u8]) -> Response {
        self.http
            .put(format!("{}/spaces/{SPACE}/boxes/{id}", self.url))
            .bearer_auth("key")
            .header("if-match", format!("\"{seen}\""))
            .body(data.to_vec())
            .send()
            .await
            .unwrap()
    }
}
async fn body(r: Response) -> Value {
    r.json().await.unwrap()
}
#[tokio::test]
async fn a_box_is_kept_and_only_changed_on_top_of_what_was_seen() {
    let at = up().await;
    let r = at.put("chat0001", 0, b"one").await;
    assert_eq!(body(r).await, json!({"rev":1,"seq":1}));
    let r = at.put("chat0001", 1, b"two").await;
    assert_eq!(body(r).await, json!({"rev":2,"seq":2}));
    // Who has not seen the second one does not write over it.
    for seen in [0, 1, 3] {
        let r = at.put("chat0001", seen, b"lost").await;
        assert_eq!(r.status(), StatusCode::CONFLICT);
        let e = body(r).await;
        assert_eq!(e["error"]["code"], "conflict");
        assert_eq!(e["error"]["details"]["rev"], 2);
    }
    let r = at.get("/boxes/chat0001").await;
    assert_eq!(r.headers()["etag"], "\"2\"");
    assert_eq!(r.bytes().await.unwrap().as_ref(), b"two");
    assert_eq!(at.get("/boxes/none0000").await.status(), 404);
    let r = at
        .http
        .put(format!("{}/spaces/{SPACE}/boxes/chat0001", at.url))
        .bearer_auth("key")
        .body("x")
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::PRECONDITION_REQUIRED);
}
#[tokio::test]
async fn changes_come_in_order_and_each_box_once() {
    let at = up().await;
    for (id, seen) in [("chat0001", 0), ("chat0002", 0), ("chat0001", 1)] {
        assert_eq!(at.put(id, seen, b"abc").await.status(), 200);
    }
    let v = body(at.get("/changes").await).await;
    let ids: Vec<_> = v["boxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["id"])
        .collect();
    assert_eq!(ids, ["chat0002", "chat0001"]);
    assert_eq!(v["boxes"][1]["rev"], 2);
    assert_eq!((&v["seq"], &v["more"]), (&json!(3), &json!(false)));
    let v = body(at.get("/changes?after=2").await).await;
    assert_eq!(v["boxes"].as_array().unwrap().len(), 1);
    let v = body(at.get("/changes?after=3").await).await;
    assert_eq!(v["boxes"], json!([]));
}
#[tokio::test]
async fn a_long_list_comes_in_parts() {
    let at = up().await;
    for n in 0..510 {
        assert_eq!(at.put(&format!("chat{n:04}"), 0, b"x").await.status(), 200);
    }
    let v = body(at.get("/changes").await).await;
    assert_eq!((&v["seq"], &v["more"]), (&json!(500), &json!(true)));
    let v = body(at.get("/changes?after=500").await).await;
    assert_eq!(v["boxes"].as_array().unwrap().len(), 10);
    assert_eq!((&v["seq"], &v["more"]), (&json!(510), &json!(false)));
}
#[tokio::test]
async fn who_waits_hears_of_a_change_at_once() {
    let at = up().await;
    let since = Instant::now();
    let (v, _) = tokio::join!(
        async { body(at.get("/changes?wait=5").await).await },
        async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            at.put("chat0001", 0, b"new").await
        }
    );
    assert_eq!(v["boxes"][0]["id"], "chat0001");
    assert!(since.elapsed() < Duration::from_secs(2), "{since:?}");
    // Nothing new: the wait ends with an empty list.
    let since = Instant::now();
    let v = body(at.get("/changes?after=1&wait=1").await).await;
    assert_eq!(v["boxes"], json!([]));
    assert!(since.elapsed() >= Duration::from_secs(1));
}
#[tokio::test]
async fn nobody_gets_in_without_the_key() {
    let at = up().await;
    at.put("chat0001", 0, b"mine").await;
    for path in ["", "/changes", "/boxes/chat0001"] {
        let to = format!("{}/spaces/{SPACE}{path}", at.url);
        for key in ["", "wrong", &hash("key")] {
            let r = at.http.get(&to).bearer_auth(key).send().await.unwrap();
            assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{path} {key}");
        }
        assert_eq!(at.http.get(&to).send().await.unwrap().status(), 401);
    }
    let r = at.http.delete(format!("{}/spaces/{SPACE}", at.url));
    assert_eq!(r.send().await.unwrap().status(), 401);
    // What a stranger sends is not even read.
    let r = at
        .http
        .put(format!("{}/spaces/{SPACE}/boxes/chat0002", at.url));
    let r = r
        .header("if-match", "0")
        .body(vec![0; 40 << 20])
        .send()
        .await;
    assert!(r.is_err() || r.unwrap().status() == 401);
    let other = SPACE.replace('0', "f");
    let r = at.http.get(format!("{}/spaces/{other}", at.url));
    assert_eq!(r.bearer_auth("key").send().await.unwrap().status(), 404);
    // Nobody takes a space over by making it again.
    assert_eq!(at.make("").await.status(), StatusCode::CONFLICT);
}
#[tokio::test]
async fn a_server_can_ask_for_an_invite() {
    let at = serve(
        tempfile::tempdir().unwrap(),
        Some("friends"),
        Limits::default(),
    )
    .await;
    for wrong in ["", "Friends"] {
        let r = at.make(wrong).await;
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        assert_eq!(body(r).await["error"]["code"], "invite_needed");
    }
    assert_eq!(at.make("friends").await.status(), StatusCode::CREATED);
    let r = at
        .http
        .get(format!("{}/meta", at.url))
        .send()
        .await
        .unwrap();
    assert_eq!(body(r).await["invite"], true);
}
#[tokio::test]
async fn a_full_space_can_be_emptied() {
    let limits = Limits {
        one: 60,
        space: 100,
        boxes: 3,
    };
    let at = serve(tempfile::tempdir().unwrap(), None, limits).await;
    at.make("").await;
    assert_eq!(at.put("chat0001", 0, &[1; 61]).await.status(), 413);
    assert_eq!(at.put("chat0001", 0, &[1; 60]).await.status(), 200);
    let r = at.put("chat0002", 0, &[1; 41]).await;
    assert_eq!(r.status(), StatusCode::INSUFFICIENT_STORAGE);
    assert_eq!(body(r).await["error"]["code"], "full");
    assert_eq!(at.put("chat0001", 1, &[1; 10]).await.status(), 200);
    assert_eq!(at.put("chat0002", 0, &[1; 41]).await.status(), 200);
    assert_eq!(at.put("chat0003", 0, &[1; 1]).await.status(), 200);
    assert_eq!(at.put("chat0004", 0, &[1; 1]).await.status(), 507);
    let to = format!("{}/spaces/{SPACE}/boxes/chat0002", at.url);
    let r = at.http.delete(to).bearer_auth("key").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let v = body(at.get("").await).await;
    assert_eq!((&v["bytes"], &v["boxes"]), (&json!(11), &json!(2)));
    assert_eq!(at.put("chat0004", 0, &[1; 1]).await.status(), 200);
}
#[tokio::test]
async fn it_is_all_there_after_a_restart_and_gone_after_an_erase() {
    let at = up().await;
    at.put("chat0001", 0, b"kept").await;
    let epoch = body(at.get("").await).await["epoch"].clone();
    let at = serve(at.dir, None, Limits::default()).await;
    let v = body(at.get("").await).await;
    assert_eq!((&v["epoch"], &v["seq"]), (&epoch, &json!(1)));
    let r = at.get("/boxes/chat0001").await;
    assert_eq!(r.bytes().await.unwrap().as_ref(), b"kept");
    let to = format!("{}/spaces/{SPACE}", at.url);
    let r = at.http.delete(to).bearer_auth("key").send().await.unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    assert_eq!(at.get("").await.status(), 404);
    // So is one that was put back from a backup, or a new one under the same name.
    at.make("").await;
    let v = body(at.get("").await).await;
    assert_ne!(v["epoch"], epoch);
    assert_eq!(v["boxes"], 0);
}
