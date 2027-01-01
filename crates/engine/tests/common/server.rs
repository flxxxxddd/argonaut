#![allow(dead_code)]
use super::{Hub, link};
use argonaut_engine::{list, storage::*};
use serde_json::{Value as V, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
pub struct Server {
    pub root: tempfile::TempDir,
    pub rx: mpsc::Receiver<V>,
    pub tx: mpsc::Sender<(u16, String, String)>,
    /// What this server says when asked to count tokens. 0: it does not know how to.
    pub count: Arc<AtomicU64>,
    /// What the model called quick says, out of turn, and what it was asked. Work beside an answer
    /// has no fixed place among the requests.
    pub quick: Arc<Mutex<Option<V>>>,
    pub asides: mpsc::Receiver<V>,
    /// The quick model takes its time until this is off.
    pub hold: Arc<AtomicBool>,
}
impl Server {
    pub fn new(api: &str) -> Self {
        // The engine names every folder without links in its path. The one of macOS has some.
        let around = fs::canonicalize(std::env::temp_dir()).unwrap();
        let root = tempfile::tempdir_in(around).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let provider = json!({"id":"a","type":api,"url":url,"key":"sk-fixture","models":[{"id":"claude-opus-5-6","name":"test"}]});
        store(
            &root.path().join("cfg/argonaut/config.json"),
            &json!({"model":"a/claude-opus-5-6","providers":[provider]}),
        )
        .unwrap();
        for id in ["aa", "bb"] {
            store(&root.path().join(format!("state/argonaut/chats/{id}.json")),&json!({"id":id,"title":"test","named":true,"model":"a/claude-opus-5-6","updated":1,"messages":[]})).unwrap()
        }
        let bin = root.path().join("bin");
        fs::create_dir(&bin).unwrap();
        for tool in ["sh", "timeout"] {
            link(&bin, tool)
        }
        fs::write(bin.join("bash"),"#!/bin/sh\n[ \"$1\" = -c ] || exit 5\nprintf '%s\\n' \"$2\" >> \"$HOME/calls\"\necho fixture\n").unwrap();
        fs::set_permissions(bin.join("bash"), fs::Permissions::from_mode(0o700)).unwrap();
        let (post, rx) = mpsc::channel();
        let (tx, answers) = mpsc::channel::<(u16, String, String)>();
        server.set_nonblocking(true).unwrap();
        let count = Arc::new(AtomicU64::new(0));
        let counts = count.clone();
        let quick = Arc::new(Mutex::new(None::<V>));
        let (aside, asides) = mpsc::channel();
        let says = quick.clone();
        let hold = Arc::new(AtomicBool::new(false));
        let held = hold.clone();
        std::thread::spawn(move || {
            let mut next = None;
            loop {
                let mut socket = loop {
                    if next.is_none() {
                        match answers.try_recv() {
                            Ok(v) => next = Some(v),
                            Err(mpsc::TryRecvError::Disconnected) => return,
                            _ => {}
                        }
                    }
                    if let Ok((sock, _)) = server.accept() {
                        break sock;
                    }
                    std::thread::sleep(Duration::from_millis(5))
                };
                // On a Mac it takes this over from the listener, and half a request would be the end.
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut buf = BufReader::new(&socket);
                let mut len = 0;
                let mut counting = false;
                for line in buf.by_ref().lines().map_while(Result::ok) {
                    if line.is_empty() {
                        break;
                    }
                    counting |= line.contains("/messages/count_tokens");
                    if let Some(value) = line.to_lowercase().strip_prefix("content-length: ") {
                        len = value.parse().unwrap()
                    }
                }
                let mut body = vec![0; len];
                // A client that was killed leaves half a request behind.
                let Some::<V>(request) = buf
                    .read_exact(&mut body)
                    .ok()
                    .and_then(|_| serde_json::from_slice(&body).ok())
                else {
                    continue;
                };
                if counting {
                    let n = counts.load(Ordering::Relaxed);
                    let status = if n > 0 { 200 } else { 404 };
                    let text = json!({"input_tokens":n}).to_string();
                    let _ = write!(
                        socket,
                        "HTTP/1.1 {status} test\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                        text.len()
                    );
                    continue;
                }
                let beside = says.lock().unwrap().clone();
                if let Some(text) = beside.filter(|_| request["model"] == "quick") {
                    let (aside, held) = (aside.clone(), held.clone());
                    std::thread::spawn(move || {
                        let _ = aside.send(request);
                        while held.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(5))
                        }
                        let text = text.to_string();
                        let _ = write!(
                            socket,
                            "HTTP/1.1 200 test\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                            text.len()
                        );
                    });
                    continue;
                }
                let Some((status, mime, text)) = next.take().or_else(|| answers.recv().ok()) else {
                    return;
                };
                if post.send(request).is_err() {
                    break;
                }
                let retry = if status == 429 {
                    "Retry-After: 9000\r\n"
                } else {
                    ""
                };
                let _ = write!(
                    socket,
                    "HTTP/1.1 {status} test\r\n{retry}Content-Type: {mime}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{text}",
                    text.len()
                );
            }
        });
        Self {
            root,
            rx,
            tx,
            count,
            quick,
            asides,
            hold,
        }
    }
    pub fn hub(&self) -> Hub {
        let h = Hub::start(self.root.path());
        h.wait("draft");
        h
    }
    pub fn sent(&self) -> V {
        self.rx.recv_timeout(super::LONG).unwrap()
    }
    pub fn json(&self, v: V) {
        self.tx
            .send((200, "application/json".into(), v.to_string()))
            .unwrap()
    }
    pub fn events(&self, events: Vec<V>) {
        self.tx
            .send((
                200,
                "text/event-stream".into(),
                events.iter().map(|e| format!("data: {e}\n\n")).collect(),
            ))
            .unwrap()
    }
    pub fn calls(&self) -> String {
        fs::read_to_string(self.root.path().join("calls")).unwrap_or_default()
    }
}
pub fn send(h: &mut Hub) {
    h.send(json!({"do":"send","chat":"aa","text":"hi"}));
    h.wait("dialog");
}
pub fn ask(h: &Hub) -> V {
    loop {
        let live = h.wait("live");
        if let Some(p) = list(&live["message"]["parts"]).last()
            && p["state"] == "ask"
        {
            return p.clone();
        }
    }
}
pub fn command(id: &str, root: bool) -> V {
    json!({"type":"tool_use","id":id,"name":"run_command","input":{"command":"printf 'a b'","why":"test","root":root}})
}
pub fn answer(text: &str) -> V {
    json!({"content":[{"type":"text","text":text}],"stop_reason":"end_turn"})
}
