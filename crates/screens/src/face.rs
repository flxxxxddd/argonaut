//! What is known of a screen at any moment, for everyone who looks at it: the last picture, what it is, and what it has
//! said. A slow viewer misses pictures, and never holds up the others.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tokio::sync::watch;

use crate::Size;

/// So many lines are kept.
const KEPT: usize = 400;

#[derive(Debug)]
pub struct Frame {
    pub n: u64,
    /// `image/jpeg` or `image/png`
    pub kind: &'static str,
    /// in base64, the way it goes to the windows
    pub data: String,
    /// every dot of it: it was taken while nothing moved
    pub sharp: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct State {
    pub title: String,
    /// the address of a page, the app in front of a phone
    pub place: String,
    pub size: Size,
    pub dark: bool,
    pub loading: bool,
    /// why there is nothing to see
    pub error: String,
    pub back: bool,
    pub forward: bool,
    /// it is still on its way, and what it does
    pub wait: String,
    pub gone: bool,
}
/// Something that it has said, or asked from a server.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Row {
    pub n: u64,
    pub at: u64,
    /// `log`, `warn`, `error`, `net` or `server`
    pub kind: &'static str,
    pub text: String,
    /// the file and the line it comes from, or the address that was asked
    pub from: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// the same came so many times in a row
    #[serde(skip_serializing_if = "one")]
    pub times: u32,
}
fn one(n: &u32) -> bool {
    *n < 2
}
impl Row {
    pub fn bad(&self) -> bool {
        self.kind == "error" || self.status.is_some_and(|s| s >= 400)
    }
}

pub struct Face {
    frame: watch::Sender<Option<Arc<Frame>>>,
    state: watch::Sender<State>,
    said: watch::Sender<u64>,
    /// the number of the last one, and the ones that are kept
    rows: Mutex<(u64, VecDeque<Row>)>,
    n: std::sync::atomic::AtomicU64,
}
impl Default for Face {
    fn default() -> Self {
        Self {
            frame: watch::channel(None).0,
            state: watch::channel(State::default()).0,
            said: watch::channel(0).0,
            rows: Default::default(),
            n: Default::default(),
        }
    }
}
impl Face {
    pub fn show(&self, kind: &'static str, data: String, sharp: bool) {
        let n = 1 + self.n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let frame = Frame {
            n,
            kind,
            data,
            sharp,
        };
        self.frame.send_replace(Some(Arc::new(frame)));
    }
    pub fn frames(&self) -> watch::Receiver<Option<Arc<Frame>>> {
        self.frame.subscribe()
    }
    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.frame.borrow().clone()
    }
    /// Someone looks at it.
    pub fn watched(&self) -> bool {
        self.frame.receiver_count() > 0
    }
    pub fn state(&self) -> State {
        self.state.borrow().clone()
    }
    pub fn states(&self) -> watch::Receiver<State> {
        self.state.subscribe()
    }
    pub fn set(&self, f: impl FnOnce(&mut State)) {
        self.state.send_if_modified(|s| {
            let was = s.clone();
            f(s);
            *s != was
        });
    }
    pub fn said(&self) -> watch::Receiver<u64> {
        self.said.subscribe()
    }
    pub fn say(&self, mut row: Row) {
        if row.text.len() > 2000 {
            let end = (0..=2000)
                .rev()
                .find(|i| row.text.is_char_boundary(*i))
                .unwrap_or(0);
            row.text.truncate(end);
            row.text.push('…')
        }
        row.at = now();
        row.times = 1;
        let mut kept = self.rows.lock().unwrap();
        let (last, rows) = &mut *kept;
        *last += 1;
        let n = *last;
        row.n = n;
        match rows.back_mut() {
            Some(r) if r.kind == row.kind && r.text == row.text && r.from == row.from => {
                // it stays one line, and is new all the same
                (r.times, r.at, r.n) = (r.times + 1, row.at, n)
            }
            _ => rows.push_back(row),
        }
        if rows.len() > KEPT {
            rows.pop_front();
        }
        drop(kept);
        self.said.send_replace(n);
    }
    /// What was said after this one.
    pub fn rows(&self, after: u64) -> Vec<Row> {
        let kept = self.rows.lock().unwrap();
        kept.1.iter().filter(|r| r.n > after).cloned().collect()
    }
    /// The number of the last line.
    pub fn last(&self) -> u64 {
        self.rows.lock().unwrap().0
    }
    /// All of them go, and the numbers go on.
    pub fn hush(&self) {
        self.rows.lock().unwrap().1.clear()
    }
}
pub(crate) fn now() -> u64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH);
    t.map_or(0, |t| t.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn log(text: &str) -> Row {
        Row {
            kind: "log",
            text: text.into(),
            ..Default::default()
        }
    }
    #[test]
    fn lines_are_counted_and_old_ones_go() {
        let f = Face::default();
        f.say(log("a"));
        f.say(log("a"));
        f.say(log("b"));
        let rows = f.rows(0);
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].times, rows[0].n), (2, 2));
        assert_eq!(f.rows(2).len(), 1);
        for i in 0..KEPT * 2 {
            f.say(log(&i.to_string()))
        }
        assert_eq!(f.rows(0).len(), KEPT);
        let last = f.rows(0).last().unwrap().n;
        f.hush();
        f.say(log("new"));
        assert_eq!(f.rows(last).len(), 1);
        f.say(log(&"я".repeat(3000)));
        assert!(f.rows(0).last().unwrap().text.ends_with('…'));
    }
}
