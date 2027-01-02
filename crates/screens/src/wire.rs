//! The line to a browser: a question with a number, its answer with the same one, and news in between. It goes through
//! two pipes to a browser of our own, so that no other program can listen or speak there, and through a WebSocket to
//! one that runs already.
use std::{
    collections::HashMap,
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value as V, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot, watch},
};
use tokio_tungstenite::tungstenite::{self, Message, client::IntoClientRequest};

/// Nothing that is asked takes longer than that.
const PATIENCE: Duration = Duration::from_secs(20);

type Answer = Result<V, String>;
type Ears = HashMap<String, mpsc::UnboundedSender<(String, V)>>;

/// Everyone who speaks with one browser has one of these.
#[derive(Clone)]
pub struct Wire(Arc<Inner>);
struct Inner {
    next: AtomicU64,
    out: mpsc::UnboundedSender<String>,
    waits: Mutex<HashMap<u64, oneshot::Sender<Answer>>>,
    /// who hears the news of which page; those of the browser itself have no name
    ears: Mutex<Ears>,
    up: watch::Sender<bool>,
}
impl Wire {
    fn new() -> (Self, mpsc::UnboundedReceiver<String>) {
        let (out, rx) = mpsc::unbounded_channel();
        let inner = Inner {
            next: AtomicU64::new(1),
            out,
            waits: Default::default(),
            ears: Default::default(),
            up: watch::channel(true).0,
        };
        (Self(Arc::new(inner)), rx)
    }
    /// One line has come.
    fn heard(&self, line: &[u8]) {
        let Ok(mut v) = serde_json::from_slice::<V>(line) else {
            return;
        };
        if let Some(id) = v["id"].as_u64() {
            let who = self.0.waits.lock().unwrap().remove(&id);
            if let Some(who) = who {
                let said = match v["error"]["message"].as_str() {
                    Some(e) => Err(e.to_owned()),
                    None => Ok(v["result"].take()),
                };
                who.send(said).ok();
            }
        } else if let Some(name) = v["method"].as_str().map(str::to_owned) {
            let session = v["sessionId"].as_str().unwrap_or_default();
            let ears = self.0.ears.lock().unwrap();
            if let Some(ear) = ears.get(session) {
                ear.send((name, v["params"].take())).ok();
            }
        }
    }
    /// The browser has gone: whoever waits hears it, and nobody waits for it again.
    fn over(&self) {
        self.0.up.send_replace(false);
        self.0.waits.lock().unwrap().clear();
        self.0.ears.lock().unwrap().clear();
    }
    pub fn up(&self) -> bool {
        *self.0.up.borrow()
    }
    /// Until nothing comes from it any more.
    pub async fn ended(&self) {
        let mut up = self.0.up.subscribe();
        let end = up.wait_for(|up| !up);
        tokio::time::timeout(Duration::from_secs(1), end).await.ok();
    }
    pub fn listen(&self, session: &str) -> mpsc::UnboundedReceiver<(String, V)> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.0.ears.lock().unwrap().insert(session.into(), tx);
        rx
    }
    pub fn deaf(&self, session: &str) {
        self.0.ears.lock().unwrap().remove(session);
    }
    fn say(&self, session: &str, name: &str, with: V) -> u64 {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let mut line = json!({"id":id,"method":name,"params":with});
        if !session.is_empty() {
            line["sessionId"] = json!(session)
        }
        self.0.out.send(line.to_string()).ok();
        id
    }
    /// Said, and nobody waits for the answer.
    pub fn tell(&self, session: &str, name: &str, with: V) {
        self.say(session, name, with);
    }
    pub async fn ask(&self, session: &str, name: &str, with: V) -> Answer {
        self.patiently(session, name, with, PATIENCE).await
    }
    pub async fn patiently(
        &self,
        session: &str,
        name: &str,
        with: V,
        patience: Duration,
    ) -> Answer {
        const GONE: &str = "the browser has gone";
        if !self.up() {
            return Err(GONE.into());
        }
        let (tx, rx) = oneshot::channel();
        let id = {
            // an answer can not come before someone waits for it
            let mut waits = self.0.waits.lock().unwrap();
            let id = self.say(session, name, with);
            waits.insert(id, tx);
            id
        };
        match tokio::time::timeout(patience, rx).await {
            Ok(Ok(said)) => said,
            Ok(Err(_)) => Err(GONE.into()),
            Err(_) => {
                self.0.waits.lock().unwrap().remove(&id);
                Err(format!("the browser does not answer ({name})"))
            }
        }
    }

    /// Starts a browser and speaks with it through its third and fourth file, each line with a zero at its end.
    pub fn start(program: &std::path::Path, args: &[String]) -> Result<(Self, Child), String> {
        // the shell only puts the pipes where the browser looks for them, and becomes the browser
        let mut child = Command::new("/bin/sh")
            .args(["-c", "exec \"$@\" 3<&0 4>&1 0</dev/null 1>/dev/null", "sh"])
            .arg(program)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("{} does not start: {e}", program.display()))?;
        let (wire, mut lines) = Self::new();
        let mut to = child.stdin.take().expect("a pipe");
        let from = child.stdout.take().expect("a pipe");
        tokio::spawn(async move {
            while let Some(line) = lines.recv().await {
                let mut line = line.into_bytes();
                line.push(0);
                if to.write_all(&line).await.is_err() {
                    break;
                }
            }
        });
        let me = wire.clone();
        tokio::spawn(async move {
            let mut from = BufReader::with_capacity(1 << 18, from);
            let mut line = vec![];
            while from.read_until(0, &mut line).await.is_ok_and(|n| n > 0) {
                if line.last() == Some(&0) {
                    line.pop();
                }
                me.heard(&line);
                line.clear();
            }
            me.over()
        });
        Ok((wire, child))
    }
    /// Speaks with a browser that runs already, or with another program that speaks like one.
    /// `word` is the one it asks for, if it asks for one.
    pub async fn reach(address: &str, word: Option<&str>) -> Result<Self, String> {
        let limits = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(128 << 20))
            .max_frame_size(Some(128 << 20));
        let mut ask = address
            .into_client_request()
            .map_err(|_| "this is no address of a browser")?;
        if let Some(w) = word.and_then(|w| format!("Bearer {w}").parse().ok()) {
            ask.headers_mut().insert("Authorization", w);
        }
        let opened = tokio_tungstenite::connect_async_with_config(ask, Some(limits), true);
        let (socket, _) = tokio::time::timeout(Duration::from_secs(6), opened)
            .await
            .map_err(|_| "nobody answers there".to_owned())?
            .map_err(|e| format!("no browser answers there: {e}"))?;
        let (mut to, mut from) = socket.split();
        let (wire, mut lines) = Self::new();
        tokio::spawn(async move {
            while let Some(line) = lines.recv().await {
                if to.send(Message::text(line)).await.is_err() {
                    break;
                }
            }
            to.close().await.ok();
        });
        let me = wire.clone();
        tokio::spawn(async move {
            while let Some(Ok(m)) = from.next().await {
                match m {
                    Message::Text(t) => me.heard(t.as_bytes()),
                    Message::Binary(b) => me.heard(&b),
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            me.over()
        });
        Ok(wire)
    }
}
