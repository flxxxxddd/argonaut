//! The other end of "chats on my other computers". It keeps boxes that were sealed on a
//! computer of the user, tells who has fallen behind, and knows nothing else: not whose they
//! are, not what is in them. The rules of the API are those of the xvii services.
mod store;
use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use ring::{digest, rand::SecureRandom};
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
pub use store::{Limits, Store};
use store::{Put, Space};
use tokio::sync::watch;

pub struct Config {
    /// Who may make a new space. None: everybody.
    pub invite: Option<String>,
    /// The longest a question for changes waits for one.
    pub wait: Duration,
}
pub struct Server {
    store: Store,
    config: Config,
    /// The last number of each space that somebody waits at.
    news: Mutex<HashMap<String, watch::Sender<i64>>>,
}
struct Fail(StatusCode, &'static str, &'static str, i64);
impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let Self(status, code, message, rev) = self;
        let mut error = json!({"code":code,"message":message});
        if code == "conflict" {
            error["details"] = json!({"rev":rev});
        }
        (status, NO_STORE, Json(json!({"error":error}))).into_response()
    }
}
const NO_STORE: [(HeaderName, &str); 1] = [(header::CACHE_CONTROL, "no-store")];
fn fail(status: StatusCode, code: &'static str, message: &'static str) -> Fail {
    Fail(status, code, message, 0)
}
fn broken(e: impl std::fmt::Display) -> Fail {
    eprintln!("store: {e}");
    fail(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "the store does not answer",
    )
}
fn no_space() -> Fail {
    fail(StatusCode::NOT_FOUND, "no_space", "there is no such space")
}
/// Secrets are compared by it: how long that takes says nothing about them.
fn hash(v: &[u8]) -> digest::Digest {
    digest::digest(&digest::SHA256, v)
}
fn hex(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect()
}
fn named(id: &str, len: std::ops::RangeInclusive<usize>) -> bool {
    len.contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}
type Shared = Arc<Server>;
impl Server {
    pub fn new(store: Store, config: Config) -> Shared {
        Arc::new(Self {
            store,
            config,
            news: Mutex::default(),
        })
    }
    fn enter(&self, id: &str, h: &HeaderMap) -> Result<Space, Fail> {
        let space = self.store.space(id).map_err(broken)?.ok_or_else(no_space)?;
        let token = h
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        if hash(token.as_bytes()).as_ref() != space.token {
            return Err(fail(
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "this key does not open the space",
            ));
        }
        Ok(space)
    }
    fn tell(&self, space: &str, seq: i64) {
        let mut news = self.news.lock().unwrap_or_else(|e| e.into_inner());
        // Nobody waits there any more.
        news.retain(|_, t| t.receiver_count() > 0);
        if let Some(t) = news.get(space) {
            t.send_replace(seq);
        }
    }
    fn listen(&self, space: &str, seq: i64) -> watch::Receiver<i64> {
        let mut news = self.news.lock().unwrap_or_else(|e| e.into_inner());
        news.entry(space.into())
            .or_insert_with(|| watch::channel(seq).0)
            .subscribe()
    }
}
pub fn app(server: Shared) -> Router {
    Router::new()
        .route("/healthz", get(health))
        .route("/api/v1/meta", get(meta))
        .route("/api/v1/spaces", post(make))
        .route("/api/v1/spaces/{space}", get(look).delete(erase))
        .route("/api/v1/spaces/{space}/changes", get(changes))
        .route(
            "/api/v1/spaces/{space}/boxes/{id}",
            put(store_box).get(fetch).delete(remove),
        )
        .fallback(async || fail(StatusCode::NOT_FOUND, "not_found", "there is nothing here"))
        // Boxes are larger. They are read by hand, once it is known who sends them.
        .layer(DefaultBodyLimit::max(4096))
        .with_state(server)
}
async fn health(State(s): State<Shared>) -> Response {
    let ok = s.store.alive();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, NO_STORE, Json(json!({"ok":ok}))).into_response()
}
async fn meta(State(s): State<Shared>) -> Response {
    let l = &s.store.limits;
    let out = json!({
        "service":"argonaut-sync","version":env!("CARGO_PKG_VERSION"),"contract":1,
        "invite":s.config.invite.is_some(),
        "limits":{"box":l.one,"space":l.space,"boxes":l.boxes}
    });
    (NO_STORE, Json(out)).into_response()
}
#[derive(Deserialize)]
struct Make {
    id: String,
    /// SHA-256 of the token, in hex. The token itself is only shown when it is used.
    token_hash: String,
    #[serde(default)]
    invite: String,
}
async fn make(State(s): State<Shared>, Json(m): Json<Make>) -> Result<Response, Fail> {
    if let Some(invite) = &s.config.invite
        && hash(m.invite.as_bytes()).as_ref() != hash(invite.as_bytes()).as_ref()
    {
        return Err(fail(
            StatusCode::FORBIDDEN,
            "invite_needed",
            "this server lets in who has its invite",
        ));
    }
    let token: Option<Vec<u8>> = m
        .token_hash
        .as_bytes()
        .chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect();
    let Some(token) = token.filter(|t| t.len() == 32 && named(&m.id, 32..=64)) else {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a space needs a name and the hash of its token",
        ));
    };
    let mut epoch = [0; 8];
    ring::rand::SystemRandom::new()
        .fill(&mut epoch)
        .map_err(|_| broken("no randomness"))?;
    if !s.store.make(&m.id, &token, &hex(&epoch)).map_err(broken)? {
        return Err(fail(
            StatusCode::CONFLICT,
            "exists",
            "there is such a space already",
        ));
    }
    Ok((StatusCode::CREATED, NO_STORE, Json(json!({"id":m.id}))).into_response())
}
async fn look(
    State(s): State<Shared>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<Response, Fail> {
    let v = s.enter(&id, &h)?;
    let out = json!({"epoch":v.epoch,"seq":v.seq,"bytes":v.bytes,"boxes":v.boxes,"limit":s.store.limits.space});
    Ok((NO_STORE, Json(out)).into_response())
}
async fn erase(
    State(s): State<Shared>,
    Path(id): Path<String>,
    h: HeaderMap,
) -> Result<StatusCode, Fail> {
    s.enter(&id, &h)?;
    s.store.drop_space(&id).map_err(broken)?;
    s.tell(&id, -1);
    Ok(StatusCode::NO_CONTENT)
}
#[derive(Deserialize)]
struct Since {
    #[serde(default)]
    after: i64,
    /// Seconds to wait for something new when there is nothing.
    #[serde(default)]
    wait: u64,
}
async fn changes(
    State(s): State<Shared>,
    Path(id): Path<String>,
    Query(q): Query<Since>,
    h: HeaderMap,
) -> Result<Response, Fail> {
    const MOST: i64 = 500;
    let mut space = s.enter(&id, &h)?;
    if space.seq == q.after && q.wait > 0 {
        let mut news = s.listen(&id, space.seq);
        // It may have come between the look and the wait.
        space = s.enter(&id, &h)?;
        if space.seq == q.after {
            let wait = Duration::from_secs(q.wait).min(s.config.wait);
            let _ = tokio::time::timeout(wait, news.changed()).await;
            space = s.enter(&id, &h)?;
        }
    }
    let rows = s.store.changes(&id, q.after, MOST).map_err(broken)?;
    let more = rows.len() as i64 == MOST;
    // The number to ask with next time.
    let seq = match rows.last() {
        Some(r) if more => r.seq,
        _ => space.seq,
    };
    let boxes: Vec<_> = rows
        .iter()
        .map(|r| json!({"id":r.id,"rev":r.rev,"seq":r.seq,"size":r.size}))
        .collect();
    let out = json!({"epoch":space.epoch,"seq":seq,"more":more,"boxes":boxes});
    Ok((NO_STORE, Json(out)).into_response())
}
async fn fetch(
    State(s): State<Shared>,
    Path((space, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Result<Response, Fail> {
    s.enter(&space, &h)?;
    let (rev, data) = s
        .store
        .get(&space, &id)
        .map_err(broken)?
        .ok_or_else(|| fail(StatusCode::NOT_FOUND, "not_found", "there is no such box"))?;
    Ok((
        [
            (header::ETAG, format!("\"{rev}\"")),
            (header::CONTENT_TYPE, "application/octet-stream".into()),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        data,
    )
        .into_response())
}
async fn store_box(
    State(s): State<Shared>,
    Path((space, id)): Path<(String, String)>,
    h: HeaderMap,
    data: Body,
) -> Result<Response, Fail> {
    s.enter(&space, &h)?;
    let data = to_bytes(data, s.store.limits.one).await.map_err(|_| {
        fail(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "this box is larger than the server takes",
        )
    })?;
    if !named(&id, 8..=64) || data.is_empty() {
        return Err(fail(
            StatusCode::BAD_REQUEST,
            "bad_request",
            "a box needs a name and something in it",
        ));
    }
    let seen = h
        .get(header::IF_MATCH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim_matches('"').parse().ok())
        .ok_or_else(|| {
            fail(
                StatusCode::PRECONDITION_REQUIRED,
                "revision_needed",
                "say which revision this comes after",
            )
        })?;
    match s.store.put(&space, &id, seen, &data).map_err(broken)? {
        Put::Done { rev, seq } => {
            s.tell(&space, seq);
            Ok((NO_STORE, Json(json!({"rev":rev,"seq":seq}))).into_response())
        }
        Put::Behind { rev } => Err(Fail(
            StatusCode::CONFLICT,
            "conflict",
            "there is a newer one",
            rev,
        )),
        Put::Full => Err(fail(
            StatusCode::INSUFFICIENT_STORAGE,
            "full",
            "the space is full",
        )),
        Put::NoSpace => Err(no_space()),
    }
}
async fn remove(
    State(s): State<Shared>,
    Path((space, id)): Path<(String, String)>,
    h: HeaderMap,
) -> Result<StatusCode, Fail> {
    s.enter(&space, &h)?;
    s.store.remove(&space, &id).map_err(broken)?;
    Ok(StatusCode::NO_CONTENT)
}
