//! Files that are named with an `@`: what could be meant is looked up, and what is meant goes along.
use super::*;
use crate::{
    mentions::{self, Gives, Listing},
    policy::Scope,
};
use std::{path::PathBuf, time::Duration};

/// A list this old is good for an answer, and is read again after it.
const OLD: Duration = Duration::from_secs(12);

impl Owner {
    /// The project of a chat, or of one that begins now.
    pub(super) fn root(&self, c: &V) -> Option<PathBuf> {
        let chat = self.chats.items.get(s(&c["chat"]));
        match chat.map(|c| s(&c["project"])) {
            Some("") => None,
            Some(p) => Some(p.into()),
            None => Scope::project(&self.paths.home, s(&c["project"]).as_ref())
                .ok()
                .filter(|_| !s(&c["project"]).is_empty()),
        }
    }
    pub(super) fn nameable(&mut self, c: &V) -> io::Result<()> {
        let (root, home) = (self.root(c), self.paths.home.clone());
        let (tx, asker) = (self.tx.clone(), protocol::asker());
        let (q, answer) = (s(&c["q"]).to_owned(), pick(c, &["chat", "q"]));
        let Some(root) = root.clone().filter(|_| !mentions::outside(&q)) else {
            tokio::task::spawn_blocking(move || {
                let mut answer = answer;
                answer["found"] = json!(mentions::beside(root.as_deref(), &home, &q));
                let _ = tx.blocking_send(Event::Named(asker, answer, None));
            });
            return Ok(());
        };
        let known = self.listing.as_ref().filter(|l| l.root == root);
        let old = known.is_none_or(|l| l.read.elapsed() > OLD);
        let waits = known.is_none().then(|| c.clone());
        if let Some(l) = known {
            self.offer(l, answer)?
        }
        // the last one that was asked for is the one that is answered
        if let Some(asked) = &mut self.lists {
            *asked = waits.or(asked.take())
        } else if old {
            self.lists = Some(waits);
            tokio::task::spawn_blocking(move || {
                let _ = tx.blocking_send(Event::Named(asker, V::Null, Some(Listing::read(&root))));
            });
        }
        Ok(())
    }
    fn offer(&self, l: &Listing, mut answer: V) -> io::Result<()> {
        let chat = self.chats.items.get(s(&answer["chat"]));
        let near = chat.map(mentions::near).unwrap_or_default();
        answer["found"] = json!(l.find(&near, s(&answer["q"])));
        emit(json!({"paths":answer}))
    }
    pub(super) fn listed(&mut self, answer: V, l: Option<Listing>) -> io::Result<()> {
        let Some(l) = l else {
            return emit(json!({"paths":answer}));
        };
        self.listing = Some(l);
        match self.lists.take().flatten() {
            Some(c) => self.nameable(&c),
            None => Ok(()),
        }
    }
    /// A question was changed: what it names now goes along, and what was there by hand stays.
    pub(super) fn name_again(&self, chat: &V, m: &mut V) {
        let kept = list(&m["context"]).iter();
        let (before, mut rest): (Vec<V>, Vec<V>) = kept.cloned().partition(|c| c["at"].is_string());
        // it was allowed once
        let named: Vec<V> = before.iter().map(|c| c["name"].clone()).collect();
        let root = chat["project"].as_str().map(PathBuf::from);
        let all = mentions::expand(root.as_deref(), &self.paths.home, s(&m["text"]), &named);
        rest.extend(all.into_iter().filter_map(|g| match g {
            Gives::Text(v) => Some(v),
            Gives::File(_) => None,
        }));
        if !rest.is_empty() || m.get("context").is_some() {
            m["context"] = V::Array(rest)
        }
    }
}
