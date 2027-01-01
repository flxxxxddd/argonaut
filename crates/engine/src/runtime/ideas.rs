//! Suggestions for an empty chat: what is known is looked up beside the work, and what was clicked is counted.
use super::*;
use crate::ideas::{self as find, Facts};

/// A clipboard that holds the same for so long was not filled for a question.
const STALE: u64 = 10 * 60_000;

#[derive(Default)]
pub(super) struct Ideas {
    /// what the clipboard held, and since when that is known
    clip: Option<(u64, u64)>,
}
impl Owner {
    pub(super) fn ideas(&mut self, c: &V) -> io::Result<()> {
        if let Some(id) = c["used"].as_str() {
            let at = self.paths.state.join("ideas.json");
            let mut used = storage::read(&at).unwrap_or_else(|_| json!({}));
            if !used.is_object() {
                used = json!({})
            }
            find::count(&mut used, id, millis());
            // it is only a habit: nothing is lost with it
            let _ = storage::store(&at, &used);
            return Ok(());
        }
        let facts = find::told(self.chats.items.values(), millis());
        let (home, state) = (self.paths.home.clone(), self.paths.state.clone());
        let (tx, asker) = (self.tx.clone(), protocol::asker());
        tokio::spawn(async move {
            let facts = find::look(facts, home, state).await;
            let _ = tx.send(Event::Ideas(asker, Box::new(facts))).await;
        });
        Ok(())
    }
    pub(super) fn thought(&mut self, mut f: Facts) -> io::Result<()> {
        let since = match self.ideas.clip {
            Some((what, since)) if what == f.held => since,
            _ => f.now,
        };
        self.ideas.clip = Some((f.held, since));
        f.old_clip = f.now.saturating_sub(since) > STALE;
        let used = storage::read(self.paths.state.join("ideas.json")).unwrap_or_default();
        emit(json!({"ideas":find::rank(&f, &used)}))
    }
}
