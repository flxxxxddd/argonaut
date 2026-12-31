//! Keeps the chats of this computer and the boxes at the server in step.
use super::{Keys, Place, doc};
use crate::{storage::Paths, *};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

/// What the owner of the chats says: this is how a chat is now, None is a deleted one.
pub enum Say {
    Chat(String, Option<V>),
    /// Do not wait any longer before the next try.
    Now,
}
/// What came from the others. The owner decides, only it knows what runs right now.
pub struct Arrival {
    pub chat: String,
    pub doc: Option<V>,
    pub from: String,
    /// The hash of what both sides had last.
    pub base: Option<String>,
    pub back: oneshot::Sender<Verdict>,
}
#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// It is here now, or was the same.
    Took,
    /// What is here goes on top of it.
    Mine,
    /// A run is writing into this chat. It is looked at again when that is over.
    Busy,
    Failed,
}
pub enum News {
    State(V),
    Arrived(Arrival),
    /// Say all of the chats once more.
    Again,
}
#[derive(Debug)]
enum Fault {
    /// Not reachable: it is tried again.
    Away(String),
    /// Trying again does not help.
    Shut(String),
    Here(String),
    /// Only this one box is no good, the others are.
    Box(String),
}
type R<T> = Result<T, Fault>;
struct Box_ {
    rev: u64,
    data: Vec<u8>,
}
enum Put {
    Done { rev: u64, seq: u64 },
    Behind,
}
/// The server, as far as one space goes.
#[derive(Clone)]
pub struct Client {
    http: reqwest::Client,
    base: String,
    keys: Arc<Keys>,
}
impl Client {
    pub fn new(http: &reqwest::Client, place: &Place) -> Self {
        let keys = Keys::of(&place.root);
        Self {
            http: http.clone(),
            base: format!("{}/api/v1/spaces", place.server),
            keys: Arc::new(keys),
        }
    }
    async fn call(
        &self,
        req: reqwest::RequestBuilder,
        secs: u64,
        fine: &[u16],
    ) -> R<reqwest::Response> {
        let r = req
            .bearer_auth(&self.keys.token)
            .timeout(Duration::from_secs(secs))
            .send()
            .await
            .map_err(|e| {
                Fault::Away(
                    if e.is_timeout() {
                        "the server does not answer in time"
                    } else {
                        "the server is not reachable"
                    }
                    .into(),
                )
            })?;
        let status = r.status().as_u16();
        if r.status().is_success() || fine.contains(&status) {
            return Ok(r);
        }
        let told: V = r.json().await.unwrap_or_default();
        Err(match (status, s(&told["error"]["code"])) {
            (404, "no_space") => {
                Fault::Shut("this space is no longer there, it was erased at the server".into())
            }
            (401, _) => Fault::Shut("the server does not know this key".into()),
            (403, "invite_needed") => Fault::Shut("this server wants its invite".into()),
            (507, _) => Fault::Shut("the space at the server is full".into()),
            (400..=499, "") => Fault::Shut(format!(
                "there is no sync server at this address ({status})"
            )),
            (400..=499, _) => Fault::Shut(format!(
                "the server refuses: {}",
                s(&told["error"]["message"])
            )),
            _ => Fault::Away(format!("the server has a problem ({status})")),
        })
    }
    fn space(&self) -> String {
        format!("{}/{}", self.base, self.keys.space)
    }
    async fn json(&self, path: &str, secs: u64) -> R<V> {
        self.call(self.http.get(format!("{}{path}", self.space())), secs, &[])
            .await?
            .json()
            .await
            .map_err(|_| Fault::Shut("there is no sync server at this address".into()))
    }
    async fn get(&self, id: &str) -> R<Option<Box_>> {
        let r = self
            .call(
                self.http.get(format!("{}/boxes/{id}", self.space())),
                120,
                &[404],
            )
            .await?;
        if r.status() == 404 {
            return Ok(None);
        }
        let rev = r
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim_matches('"').parse().ok())
            .ok_or_else(|| Fault::Shut("the server speaks another language".into()))?;
        let data = r
            .bytes()
            .await
            .map_err(|_| Fault::Away("the connection broke off".into()))?;
        let data = self.keys.open(id, &data).map_err(Fault::Box)?;
        Ok(Some(Box_ { rev, data }))
    }
    async fn put(&self, id: &str, seen: u64, data: &[u8]) -> R<Put> {
        let sealed = self.keys.seal(id, data).map_err(Fault::Here)?;
        let r = self
            .call(
                self.http
                    .put(format!("{}/boxes/{id}", self.space()))
                    .header("if-match", format!("\"{seen}\""))
                    .body(sealed),
                180,
                &[409, 413],
            )
            .await?;
        match r.status().as_u16() {
            409 => Ok(Put::Behind),
            413 => Err(Fault::Here("too large for the server".into())),
            _ => {
                let v: V = r.json().await.unwrap_or_default();
                Ok(Put::Done {
                    rev: v["rev"].as_u64().unwrap_or(seen + 1),
                    seq: v["seq"].as_u64().unwrap_or(0),
                })
            }
        }
    }
    async fn drop(&self, id: &str) -> R<()> {
        self.call(
            self.http.delete(format!("{}/boxes/{id}", self.space())),
            30,
            &[],
        )
        .await
        .map(|_| ())
    }
}
fn told(f: Fault) -> String {
    match f {
        Fault::Away(t) | Fault::Shut(t) | Fault::Here(t) | Fault::Box(t) => t,
    }
}
/// A new space for a new secret.
pub async fn make(http: &reqwest::Client, place: &Place, invite: &str) -> Result<(), String> {
    let c = Client::new(http, place);
    let body = json!({"id":c.keys.space,"token_hash":c.keys.token_hash(),"invite":invite.trim()});
    c.call(c.http.post(&c.base).json(&body), 30, &[])
        .await
        .map(|_| ())
        .map_err(told)
}
/// Is there a space that this secret opens?
pub async fn look(http: &reqwest::Client, place: &Place) -> Result<(), String> {
    let c = Client::new(http, place);
    c.json("", 30).await.map(|_| ()).map_err(told)
}
/// Everything at the server goes. What is on the computers stays there.
pub async fn erase(http: &reqwest::Client, place: &Place) -> Result<(), String> {
    let c = Client::new(http, place);
    c.call(c.http.delete(c.space()), 60, &[])
        .await
        .map(|_| ())
        .map_err(told)
}
/// The others need not list this computer any more. Best effort: the user has left already.
pub async fn leave(http: &reqwest::Client, place: &Place) {
    let c = Client::new(http, place);
    let id = c.keys.name('d', &place.device);
    if let Ok(Some(b)) = c.get(&id).await {
        let bye = json!({"device":place.device,"gone":true}).to_string();
        let _ = c.put(&id, b.rev, bye.as_bytes()).await;
    }
}
pub struct Worker {
    client: Client,
    place: Place,
    paths: Paths,
    /// `{epoch, seq, top, at, boxes: {id: {chat, rev, hash} | {file, rev}}, devices: {id: …}}`
    state: V,
    pending: BTreeMap<String, Option<V>>,
    /// Chats the server does not take, with the reason.
    left: BTreeMap<String, String>,
    rx: mpsc::UnboundedReceiver<Say>,
    news: Box<dyn Fn(News) -> bool + Send + Sync>,
    room: V,
    said: V,
}
const WAIT: u64 = 50;
impl Worker {
    pub fn new(
        http: &reqwest::Client,
        place: Place,
        paths: Paths,
        rx: mpsc::UnboundedReceiver<Say>,
        news: impl Fn(News) -> bool + Send + Sync + 'static,
    ) -> Self {
        let client = Client::new(http, &place);
        let mut state = storage::read(super::state(&paths)).unwrap_or_default();
        // Another space than the last time: nothing of it counts.
        if state["space"] != client.keys.space {
            state = json!({"space":client.keys.space,"seq":0,"boxes":{},"devices":{}})
        }
        Self {
            client,
            place,
            paths,
            state,
            pending: BTreeMap::new(),
            left: BTreeMap::new(),
            rx,
            news: Box::new(news),
            room: V::Null,
            said: V::Null,
        }
    }
    pub async fn run(mut self) {
        let mut wait = 0;
        let mut listen = false;
        loop {
            if !listen {
                self.tell("busy", "");
            }
            let fault = match self.round(listen).await {
                Ok(()) => {
                    // Only now is there nothing left to do but to listen.
                    listen = true;
                    wait = 0;
                    if self.pending.is_empty() {
                        self.tell("ok", "");
                    }
                    if self.rx.is_closed() && self.rx.is_empty() {
                        return;
                    }
                    continue;
                }
                Err(f) => f,
            };
            listen = false;
            let pause = match &fault {
                Fault::Away(t) => {
                    self.tell("away", t);
                    wait = (wait * 2).clamp(3, 300);
                    wait
                }
                Fault::Shut(t) => {
                    self.tell("shut", t);
                    900
                }
                Fault::Here(t) | Fault::Box(t) => {
                    self.tell("shut", t);
                    300
                }
            };
            let until = Instant::now() + Duration::from_secs(pause);
            // What is said meanwhile is kept, only "now" ends the pause.
            loop {
                match tokio::time::timeout_at(until.into(), self.rx.recv()).await {
                    Err(_) => break,
                    Ok(None) => return,
                    Ok(Some(Say::Now)) => {
                        wait = 0;
                        break;
                    }
                    Ok(Some(say)) => self.hear(say),
                }
            }
        }
    }
    fn hear(&mut self, say: Say) {
        if let Say::Chat(id, chat) = say {
            self.pending.insert(id, chat);
        }
    }
    fn tell(&mut self, state: &str, text: &str) {
        let boxes = self.state["boxes"].as_object();
        let chats = boxes
            .into_iter()
            .flatten()
            .filter(|(_, b)| b["chat"].is_string() && b["gone"] != true)
            .count();
        let mut devices: Vec<V> = self.state["devices"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(id, d)| {
                let mut d = pick(d, &["name", "os", "at"]);
                d["here"] = json!(*id == self.place.device);
                d
            })
            .collect();
        devices.sort_by_key(|d| (d["here"] != true, s(&d["name"]).to_owned()));
        let out = json!({
            "on":true,"state":state,"text":text,"server":self.place.host(),"name":self.place.name,
            "chats":chats,"at":self.state["at"],"devices":devices,"bytes":self.room["bytes"],
            "limit":self.room["limit"],"left":self.left.values().collect::<Vec<_>>()
        });
        if out != self.said {
            self.said = out.clone();
            (self.news)(News::State(out));
        }
    }
    fn keep(&self) -> R<()> {
        storage::store(&super::state(&self.paths), &self.state)
            .map_err(|_| Fault::Here("could not save how far it got".into()))
    }
    async fn round(&mut self, listen: bool) -> R<()> {
        if !listen {
            // The first look: who else is there, and what have I missed.
            while let Ok(say) = self.rx.try_recv() {
                self.hear(say)
            }
            while self.pull(0).await? {}
            self.greet().await?;
        } else if self.pending.is_empty() {
            let client = self.client.clone();
            let path = format!("/changes?after={}&wait={WAIT}", self.seq());
            let asked = client.json(&path, WAIT + 20);
            tokio::select! {
                got = asked => {
                    let got = got?;
                    if !self.take_in(got).await? { return Ok(()); }
                    self.tell("busy", "");
                    while self.pull(0).await? {}
                    // Something may have to go back on top of it.
                    if self.pending.is_empty() { return self.done().await; }
                }
                say = self.rx.recv() => match say {
                    Some(say) => self.hear(say),
                    None => return Ok(()),
                }
            }
        }
        if self.pending.is_empty() {
            return self.done().await;
        }
        if listen {
            // One change seldom comes alone.
            tokio::time::sleep(Duration::from_millis(if cfg!(debug_assertions) {
                50
            } else {
                1200
            }))
            .await;
            while let Ok(say) = self.rx.try_recv() {
                self.hear(say)
            }
            self.tell("busy", "");
        }
        while let Some((id, chat)) = self.pending.pop_first() {
            if let Err(e) = self.push(&id, chat.as_ref()).await {
                // It is still to be done, unless something newer was said about it.
                self.pending.entry(id).or_insert(chat);
                return Err(e);
            }
        }
        self.done().await
    }
    async fn done(&mut self) -> R<()> {
        self.room = self.client.json("", 30).await?;
        self.state["at"] = json!(millis());
        self.keep()
    }
    /// The last number the server is known to have had, also by what was put there from here.
    fn reached(&mut self, seq: u64) {
        let top = self.state["top"].as_u64().unwrap_or(0).max(seq);
        self.state["top"] = json!(top)
    }
    fn seq(&self) -> u64 {
        self.state["seq"].as_u64().unwrap_or(0)
    }
    async fn pull(&mut self, wait: u64) -> R<bool> {
        let path = format!("/changes?after={}&wait={wait}", self.seq());
        let got = self.client.json(&path, wait + 30).await?;
        self.take_in(got).await
    }
    /// True: there is more to ask for.
    async fn take_in(&mut self, got: V) -> R<bool> {
        let epoch = s(&got["epoch"]);
        let set_back = got["more"] != true && got["seq"].as_u64() < self.state["top"].as_u64();
        if self.state["epoch"] != epoch || set_back {
            // Another store under the same name, or one from a backup. All of it is looked at
            // again, and what is there may be older than what is here: only the messages
            // themselves tell now.
            let fresh = self.state["epoch"].is_null() && self.seq() == 0;
            self.state["epoch"] = json!(epoch);
            self.state["seq"] = json!(0);
            self.state["top"] = json!(0);
            for (_, b) in self.state["boxes"].as_object_mut().into_iter().flatten() {
                b["rev"] = json!(0);
                remove(b, "hash");
            }
            if !fresh {
                (self.news)(News::Again);
                return Ok(true);
            }
        }
        for row in list(&got["boxes"]) {
            let (id, rev) = (s(&row["id"]), row["rev"].as_u64().unwrap_or(0));
            if rev <= self.state["boxes"][id]["rev"].as_u64().unwrap_or(0) {
                continue;
            }
            let done = match id.chars().next() {
                Some('c') => self.fetch(id).await.map(|_| ()),
                Some('d') => self.meet(id).await,
                // Attachments are fetched with the chat they belong to.
                _ => Ok(()),
            };
            match done {
                Err(Fault::Box(why)) => {
                    self.left.insert(id.into(), why);
                }
                done => done?,
            }
        }
        self.state["seq"] = got["seq"].clone();
        self.reached(self.seq());
        self.keep()?;
        Ok(got["more"] == true)
    }
    async fn meet(&mut self, id: &str) -> R<()> {
        let Some(b) = self.client.get(id).await? else {
            return Ok(());
        };
        let d: V = serde_json::from_slice(&b.data).unwrap_or_default();
        if let Some(who) = d["device"].as_str() {
            if d["gone"] == true {
                remove(&mut self.state["devices"], who);
            } else {
                self.state["devices"][who] = pick(&d, &["name", "os", "at"]);
            }
        }
        self.state["boxes"][id] = json!({"rev":b.rev});
        Ok(())
    }
    /// Tells the others that this computer is one of them.
    async fn greet(&mut self) -> R<()> {
        const OFTEN: u64 = 12 * 3_600_000;
        let own = &self.state["devices"][&self.place.device];
        if own["name"] == self.place.name
            && millis().saturating_sub(own["at"].as_u64().unwrap_or(0)) < OFTEN
        {
            return Ok(());
        }
        let id = self.client.keys.name('d', &self.place.device);
        let me = json!({"device":self.place.device,"name":self.place.name,"os":std::env::consts::OS,"at":millis()});
        for _ in 0..3 {
            let seen = self.state["boxes"][&id]["rev"].as_u64().unwrap_or(0);
            match self
                .client
                .put(&id, seen, me.to_string().as_bytes())
                .await?
            {
                Put::Done { rev, seq } => {
                    self.reached(seq);
                    self.state["boxes"][&id] = json!({"rev":rev});
                    break;
                }
                Put::Behind => self.meet(&id).await?,
            }
        }
        self.state["devices"][&self.place.device] = pick(&me, &["name", "os", "at"]);
        self.keep()
    }
    /// A chat from the others: its attachments first, then the owner decides.
    async fn fetch(&mut self, id: &str) -> R<Option<Verdict>> {
        let Some(b) = self.client.get(id).await? else {
            return Ok(None);
        };
        let bad = || Fault::Box("a chat from the server is damaged".into());
        let v: V = serde_json::from_slice(&b.data).map_err(|_| bad())?;
        if v["v"] != 1 {
            return Err(Fault::Box(
                "a newer Argonaut has written a chat, update this one".into(),
            ));
        }
        let gone = v["gone"] == true;
        let chat = s(if gone { &v["id"] } else { &v["chat"]["id"] }).to_owned();
        if !chats::valid(&chat) || self.client.keys.name('c', &chat) != id {
            return Err(bad());
        }
        if !gone {
            for name in doc::attached(&v["chat"]) {
                self.file(&chat, &name).await?
            }
        }
        let (back, verdict) = oneshot::channel();
        let sent = (self.news)(News::Arrived(Arrival {
            chat: chat.clone(),
            doc: (!gone).then(|| v["chat"].clone()),
            from: s(&v["from"]).into(),
            base: self.state["boxes"][id]["hash"].as_str().map(str::to_owned),
            back,
        }));
        let verdict = match sent {
            true => verdict.await.unwrap_or(Verdict::Failed),
            false => Verdict::Failed,
        };
        match verdict {
            // What was said about it before this came is out of date.
            Verdict::Took => {
                self.pending.remove(&chat);
            }
            Verdict::Mine => {}
            // Not remembered: the push after the run is refused, and it is looked at again.
            Verdict::Busy => return Ok(Some(verdict)),
            Verdict::Failed => {
                return Err(Fault::Here("could not save a chat on this computer".into()));
            }
        }
        let hash = if gone {
            "gone".into()
        } else {
            doc::hash(&v["chat"])
        };
        self.state["boxes"][id] = json!({"chat":chat,"rev":b.rev,"hash":hash});
        if gone {
            self.state["boxes"][id]["gone"] = json!(true);
            self.files_of(&chat);
        }
        self.keep()?;
        Ok(Some(verdict))
    }
    /// The boxes of the attachments of a chat. They are forgotten here.
    fn files_of(&mut self, chat: &str) -> Vec<String> {
        let start = format!("{chat}/");
        let mut out = vec![];
        if let Some(boxes) = self.state["boxes"].as_object_mut() {
            boxes.retain(|id, b| {
                let its = s(&b["file"]).starts_with(&start);
                if its {
                    out.push(id.clone())
                }
                !its
            })
        }
        out
    }
    fn folder(&self, chat: &str) -> PathBuf {
        self.paths.state.join("files").join(chat)
    }
    async fn file(&mut self, chat: &str, name: &str) -> R<()> {
        let to = self.folder(chat).join(name);
        let key = format!("{chat}/{name}");
        let id = self.client.keys.name('f', &key);
        if !to.exists() {
            let Some(b) = self.client.get(&id).await? else {
                return Ok(());
            };
            let write = || {
                let dir = self.folder(chat);
                storage::private(&dir)?;
                let mut tmp = tempfile::NamedTempFile::new_in(&dir)?;
                std::io::Write::write_all(&mut tmp, &b.data)?;
                tmp.persist(&to)?;
                Ok::<_, std::io::Error>(())
            };
            write().map_err(|_| Fault::Here("could not save an attachment".into()))?;
            self.state["boxes"][&id] = json!({"file":key,"rev":b.rev});
        }
        Ok(())
    }
    async fn push(&mut self, chat: &str, now: Option<&V>) -> R<()> {
        let id = self.client.keys.name('c', chat);
        let packed = now.map(|c| doc::pack(c, &self.paths));
        let hash = packed.as_ref().map_or_else(|| "gone".into(), doc::hash);
        self.left.remove(chat);
        for _ in 0..5 {
            let known = &self.state["boxes"][&id];
            let rev = known["rev"].as_u64().unwrap_or(0);
            if rev > 0 && known["hash"] == hash || rev == 0 && packed.is_none() {
                return Ok(());
            }
            let body = match &packed {
                Some(c) => {
                    for name in doc::attached(c) {
                        self.lift(chat, &name).await?
                    }
                    json!({"v":1,"chat":c,"from":self.place.name})
                }
                None => json!({"v":1,"gone":true,"id":chat,"from":self.place.name}),
            };
            match self.client.put(&id, rev, body.to_string().as_bytes()).await {
                Ok(Put::Done { rev, seq }) => {
                    self.reached(seq);
                    self.state["boxes"][&id] = json!({"chat":chat,"rev":rev,"hash":hash});
                    if packed.is_none() {
                        self.state["boxes"][&id]["gone"] = json!(true);
                        for f in self.files_of(chat) {
                            self.client.drop(&f).await?
                        }
                    }
                    return self.keep();
                }
                Ok(Put::Behind) => {
                    match self.fetch(&id).await {
                        // Once more, on top of it.
                        Ok(Some(Verdict::Mine)) => {}
                        Ok(None) => self.state["boxes"][&id]["rev"] = json!(0),
                        // The owner has taken theirs, or works on it again: this is out of date.
                        Ok(_) => return Ok(()),
                        Err(Fault::Box(why)) => {
                            self.left.insert(chat.into(), why);
                            return Ok(());
                        }
                        Err(e) => return Err(e),
                    }
                }
                Err(Fault::Here(why)) => {
                    let title = now.map(|c| s(&c["title"])).unwrap_or_default();
                    self.left.insert(chat.into(), format!("{title}: {why}"));
                    return Ok(());
                }
                Err(e) => return Err(e),
            }
        }
        Err(Fault::Away(
            "others change the same chat all the time".into(),
        ))
    }
    async fn lift(&mut self, chat: &str, name: &str) -> R<()> {
        let key = format!("{chat}/{name}");
        let id = self.client.keys.name('f', &key);
        if self.state["boxes"][&id]["rev"].as_u64().unwrap_or(0) > 0 {
            return Ok(());
        }
        // It may be gone here as well. The chat is worth more than its attachment.
        let Ok(data) = std::fs::read(self.folder(chat).join(name)) else {
            return Ok(());
        };
        let rev = match self.client.put(&id, 0, &data).await {
            Ok(Put::Done { rev, seq }) => {
                self.reached(seq);
                rev
            }
            // It never changes: whoever has put it there has put the same.
            Ok(Put::Behind) => 1,
            Err(Fault::Here(why)) => {
                self.left.insert(chat.into(), format!("{name}: {why}"));
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        self.state["boxes"][&id] = json!({"file":key,"rev":rev});
        self.keep()
    }
}
