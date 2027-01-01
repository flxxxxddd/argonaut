//! The same chats on the other computers of the user: what is said to the worker, and what
//! becomes of a chat that comes from there.
use super::*;
use crate::link::{
    Place, doc,
    worker::{self, Arrival, News, Say, Verdict},
};
use std::collections::BTreeSet;
use tokio::task::JoinHandle;

#[derive(Default)]
pub(super) struct Link {
    tx: Option<mpsc::UnboundedSender<Say>>,
    job: Option<JoinHandle<()>>,
    /// Changed, but a run still writes into them.
    waits: BTreeSet<String>,
    shown: V,
}
pub(super) enum Joined {
    News(News),
    /// A server has said yes or no to a new place.
    Tried(Place, Result<(), String>),
    Erased(Result<(), String>),
}
impl Link {
    fn stop(&mut self) {
        self.tx = None;
        self.waits.clear();
        self.shown = V::Null;
        if let Some(job) = self.job.take() {
            job.abort()
        }
    }
}
impl Owner {
    pub(super) fn link_start(&mut self) {
        self.link.stop();
        let Some(place) = Place::load(&self.paths) else {
            return;
        };
        let (tx, rx) = mpsc::unbounded_channel();
        let to = self.tx.clone();
        // The loop reads this channel all the time, so it is never full for long.
        let news = move |n| {
            let send = || to.blocking_send(Event::Link(Joined::News(n))).map_err(drop);
            tokio::task::block_in_place(send).is_ok()
        };
        let own = worker::Worker::new(&self.http, place, self.paths.clone(), rx, news);
        self.link.tx = Some(tx);
        self.link_all();
        self.link.job = Some(tokio::spawn(own.run()));
    }
    fn link_all(&mut self) {
        self.link.waits = self.chats.items.keys().cloned().collect();
        self.link_step()
    }
    /// After every event: what has changed and is at rest goes to the others.
    pub(super) fn link_step(&mut self) {
        let changed = self.chats.touched.take();
        let Some(tx) = &self.link.tx else { return };
        let races = |id: &String| self.chats.items.get(id).is_some_and(race::runs);
        self.link.waits.extend(changed);
        // what is still to be chosen from stays here
        self.link.waits.retain(|id| !races(id));
        self.link.waits.retain(|id| {
            if self.queue.active.contains_key(id) {
                return true;
            }
            let _ = tx.send(Say::Chat(id.clone(), self.chats.items.get(id).cloned()));
            false
        });
    }
    fn link_show(&self) -> io::Result<()> {
        let off = json!({"on":false,"name":crate::link::hostname()});
        emit(json!({"link":if self.link.tx.is_some() { &self.link.shown } else { &off }}))
    }
    fn link_fail(&self, text: &str) -> io::Result<()> {
        emit(json!({"linking":{"error":text}}))
    }
    /// `link {act: start|join|code|name|now|stop|erase}`
    pub(super) fn linked(&mut self, c: &V) -> io::Result<()> {
        let place = Place::load(&self.paths);
        let act = s(&c["act"]);
        match (act, place) {
            ("", _) => self.link_show(),
            ("start" | "join", Some(_)) => self.link_fail("This computer is in step already"),
            ("start" | "join", None) => {
                let name = s(&c["name"]);
                let made = if act == "start" {
                    crate::link::server(s(&c["server"])).and_then(|at| Place::new(at, name))
                } else {
                    Place::join(s(&c["code"]), name)
                };
                let place = match made {
                    Ok(p) => p,
                    Err(e) => return self.link_fail(&e),
                };
                let (http, tx, start) = (self.http.clone(), self.tx.clone(), act == "start");
                let invite = s(&c["invite"]).to_owned();
                emit(json!({"linking":{"busy":true}}))?;
                tokio::spawn(async move {
                    let said = if start {
                        worker::make(&http, &place, &invite).await
                    } else {
                        worker::look(&http, &place).await
                    };
                    let _ = tx.send(Event::Link(Joined::Tried(place, said))).await;
                });
                Ok(())
            }
            (_, None) => self.link_fail("This computer is not in step with others"),
            ("code", Some(p)) => emit(json!({"linking":{"code":p.code()}})),
            ("name", Some(mut p)) => {
                p.name = s(&c["name"]).trim().chars().take(40).collect();
                if p.name.is_empty() {
                    p.name = crate::link::hostname()
                }
                p.save(&self.paths)?;
                self.link_start();
                Ok(())
            }
            ("now", Some(_)) => {
                if let Some(tx) = &self.link.tx {
                    let _ = tx.send(Say::Now);
                }
                Ok(())
            }
            ("stop", Some(p)) => {
                let http = self.http.clone();
                tokio::spawn(async move { worker::leave(&http, &p).await });
                self.link_end()
            }
            ("erase", Some(p)) => {
                let (http, tx) = (self.http.clone(), self.tx.clone());
                emit(json!({"linking":{"busy":true}}))?;
                tokio::spawn(async move {
                    let said = worker::erase(&http, &p).await;
                    let _ = tx.send(Event::Link(Joined::Erased(said))).await;
                });
                Ok(())
            }
            _ => self.link_fail("There is no such thing to do"),
        }
    }
    /// This computer goes its own way. The chats stay on it.
    fn link_end(&mut self) -> io::Result<()> {
        self.link.stop();
        for file in [
            crate::link::file(&self.paths),
            crate::link::state(&self.paths),
        ] {
            chats::unlink(&file)?
        }
        self.link_show()
    }
    pub(super) fn link_news(&mut self, j: Joined) -> io::Result<()> {
        match j {
            Joined::Tried(place, Ok(())) => {
                if place.save(&self.paths).is_err() {
                    return self.link_fail("Could not save settings");
                }
                self.link_start();
                emit(json!({"linking":{}}))
            }
            Joined::Tried(_, Err(e)) => self.link_fail(&e),
            Joined::Erased(Ok(())) => {
                emit(json!({"linking":{}}))?;
                self.link_end()
            }
            Joined::Erased(Err(e)) => self.link_fail(&e),
            // A worker that was stopped has had something to say still.
            Joined::News(_) if self.link.tx.is_none() => Ok(()),
            Joined::News(News::State(v)) => {
                self.link.shown = v;
                self.link_show()
            }
            Joined::News(News::Again) => {
                self.link_all();
                Ok(())
            }
            Joined::News(News::Arrived(a)) => {
                let verdict = self.arrived(&a);
                let _ = a.back.send(match verdict {
                    Ok(v) => v,
                    Err(_) => Verdict::Failed,
                });
                Ok(())
            }
        }
    }
    fn arrived(&mut self, a: &Arrival) -> io::Result<Verdict> {
        let id = &a.chat;
        if self.busy(id) {
            return Ok(Verdict::Busy);
        }
        let here = self.chats.items.get(id).cloned();
        let mine = here.as_ref().map(|c| doc::pack(c, &self.paths));
        match doc::join(mine.as_ref(), a.doc.as_ref(), a.base.as_deref()) {
            doc::Join::Same => return Ok(Verdict::Took),
            doc::Join::Mine => return Ok(Verdict::Mine),
            doc::Join::Theirs => {}
            doc::Join::Both => {
                let here = here.as_ref().expect("both have it");
                let last = list(&here["messages"]).len() - 1;
                let mut copy = export::fork(&self.paths, here, last)?;
                let title: String = s(&here["title"]).chars().take(100).collect();
                copy["title"] = json!(format!("{title}, as it was here"));
                self.chats.save(&copy)?;
                self.chats.items.insert(s(&copy["id"]).into(), copy);
            }
        }
        self.preview.invalidate();
        self.search.invalidate();
        let Some(doc) = &a.doc else {
            self.chats.delete(id)?;
            self.chats.rows()?;
            return Ok(Verdict::Took);
        };
        let Some(chat) = doc::unpack(doc, &a.from, here.as_ref(), &self.paths) else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        self.chats.save(&chat)?;
        let shown: Vec<_> = list(&chat["messages"]).iter().map(chats::preview).collect();
        let mode = chat["mode"].clone();
        self.chats.items.insert(id.clone(), chat);
        // It changes where it is open, and opens nowhere.
        emit(json!({"sync":{"chat":id,"messages":shown,"mode":mode}}))?;
        self.chats.rows()?;
        Ok(Verdict::Took)
    }
}
