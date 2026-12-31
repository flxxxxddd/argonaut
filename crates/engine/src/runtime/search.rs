use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokio::sync::watch;
struct Query {
    seq: u64,
    q: String,
    texts: Vec<(String, String)>,
}
pub(super) struct Search {
    seq: Arc<AtomicU64>,
    pending: watch::Sender<Option<Arc<Query>>>,
}
impl Search {
    pub(super) fn start(tx: mpsc::Sender<Event>) -> Self {
        let (pending, mut rx) = watch::channel::<Option<Arc<Query>>>(None);
        let seq = Arc::new(AtomicU64::new(0));
        let current = seq.clone();
        tokio::spawn(async move {
            while rx.changed().await.is_ok() {
                let Some(query) = rx.borrow_and_update().clone() else {
                    continue;
                };
                let version = query.seq;
                let active = current.clone();
                let result = tokio::task::spawn_blocking(move || {
                    let low = query.q.to_lowercase();
                    let words = low.split_whitespace().collect::<Vec<_>>();
                    let mut hits = vec![];
                    for (id, whole) in &query.texts {
                        if version != active.load(Ordering::Acquire) {
                            return None;
                        }
                        if let Some(bit) = snippet(whole, &words) {
                            hits.push(json!({"id":id,"bit":bit}))
                        }
                    }
                    Some(json!({"q":query.q,"hits":hits}))
                })
                .await;
                if let Ok(Some(data)) = result
                    && tx.send(Event::Found(version, data)).await.is_err()
                {
                    break;
                }
            }
        });
        Self { seq, pending }
    }
    pub(super) fn submit(&self, q: &str, db: &chats::Chats) {
        let seq = self.seq.fetch_add(1, Ordering::AcqRel) + 1;
        let texts = if q.trim().is_empty() {
            Vec::new()
        } else {
            db.items
                .iter()
                .map(|(id, c)| (id.clone(), chats::searchable(c)))
                .collect()
        };
        self.pending.send_replace(Some(Arc::new(Query {
            seq,
            q: q.into(),
            texts,
        })));
    }
    pub(super) fn invalidate(&self) {
        self.seq.fetch_add(1, Ordering::AcqRel);
        self.pending.send_replace(None);
    }
    pub(super) fn current(&self, n: u64) -> bool {
        self.seq.load(Ordering::Acquire) == n
    }
}
fn snippet(whole: &str, words: &[&str]) -> Option<String> {
    let low = whole.to_lowercase();
    if words.is_empty() || !words.iter().all(|w| low.contains(w)) {
        return None;
    }
    let bit = low
        .split_once('\n')
        .and_then(|(a, b)| {
            b.find(words[0])
                .map(|pos| a.chars().count() + 1 + b[..pos].chars().count())
        })
        .map(|at| {
            let start = at.saturating_sub(24);
            whole
                .chars()
                .skip(start)
                .take(at + 90 - start)
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    Some(bit)
}
