//! What stands beside a chat to be looked at: pages, phones and programs, the same ones that the agent uses. Here is which
//! of them are there, which one is in front, and what they have said. Their pictures go another way, they are many.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use argonaut_protocol::{
    Called, Can, Command, Phones, Scene, SceneAct, SceneCells, SceneFilm, SceneGet, SceneLog,
    SceneNote, SceneOpen, SceneRow, SceneShot, Scenes, ScreensSet, Text,
};

use crate::{Shared, Talk};

/// So many lines of one are kept.
const KEPT: usize = 400;

/// One that is open.
#[derive(Clone, Default)]
pub struct Shown {
    pub scene: Arc<Scene>,
    pub rows: Arc<Vec<SceneRow>>,
    /// errors that nobody has looked at yet
    pub bad: usize,
    pub apps: Option<Arc<Vec<Called>>>,
    pub cells: Option<Arc<SceneCells>>,
    pub film: Option<Arc<SceneFilm>>,
    /// the last picture that was taken of it
    pub shot: Option<Arc<SceneShot>>,
}
pub fn bad(r: &SceneRow) -> bool {
    &*r.kind == "error" || r.status.is_some_and(|s| s >= 400)
}
#[derive(Default)]
pub struct Stage {
    /// what can be opened here, once it was asked for
    pub can: Option<Arc<Can>>,
    all: Vec<Shown>,
    pub phones: Option<Arc<Phones>>,
    /// they are being looked for
    pub seeks: bool,
    /// what is being loaded, by its name
    pub gets: HashMap<Text, SceneGet>,
    /// the last thing that did not work
    pub note: Option<Arc<SceneNote>>,
    /// one is on its way
    pub opens: bool,
    /// chats that have theirs beside them
    up: Vec<Text>,
    /// and those where it was put away
    down: HashSet<Text>,
    tab: HashMap<Text, Text>,
    /// it has a window of its own
    pub free: bool,
    /// the chat it belongs to now
    pub whose: Text,
    /// it is to be seen
    pub shown: bool,
    /// pages that are as large as the place they have, whatever that is
    pub fills: HashSet<Text>,
}
impl Stage {
    pub fn get(&self, id: &str) -> Option<&Shown> {
        self.all.iter().find(|s| &*s.scene.id == id)
    }
    fn mut_(&mut self, id: &str) -> Option<&mut Shown> {
        self.all.iter_mut().find(|s| &*s.scene.id == id)
    }
    pub fn of<'a>(&'a self, chat: &'a str) -> impl Iterator<Item = &'a Shown> + 'a {
        self.all.iter().filter(move |s| &*s.scene.chat == chat)
    }
    /// The one in front, unless something new is looked for.
    pub fn front(&self) -> Option<&Shown> {
        let tab = self.tab.get(&self.whose)?;
        self.get(tab).filter(|s| s.scene.chat == self.whose)
    }
    pub fn turn(&mut self, id: &str) {
        self.tab.insert(self.whose.clone(), id.into());
        if let Some(s) = self.mut_(id) {
            s.bad = 0
        }
        self.note = None
    }
    pub fn is_up(&self, chat: &str) -> bool {
        self.up.iter().any(|c| &**c == chat)
    }
    pub(crate) fn raise(&mut self, chat: &Text) {
        self.down.remove(chat);
        if !self.is_up(chat) {
            self.up.push(chat.clone())
        }
    }
    /// It goes out of sight. What is open stays open, for the agent and for later.
    pub fn lower(&mut self, chat: &Text) {
        self.up.retain(|c| c != chat);
        self.down.insert(chat.clone());
        self.free = false
    }
    /// The next one that is wanted.
    fn anew(&mut self, chat: &Text) {
        let last = self.of(chat).last().map(|s| s.scene.id.clone());
        match last {
            Some(id) => self.tab.insert(chat.clone(), id),
            None => self.tab.remove(chat),
        };
    }

    // ── what the engine says ──
    pub(crate) fn listed(&mut self, s: Scenes) {
        self.can = Some(Arc::from(s.can));
        let old: Vec<Shown> = self
            .all
            .extract_if(.., |a| a.scene.chat == s.chat)
            .collect();
        for scene in s.open {
            let was = old.iter().find(|o| o.scene.id == scene.id).cloned();
            let scene = Arc::new(scene);
            self.all.push(Shown {
                scene,
                ..was.unwrap_or_default()
            })
        }
        let some = self.of(&s.chat).next().is_some();
        if some && !self.down.contains(&s.chat) {
            self.raise(&s.chat)
        }
        if some && !self.tab.contains_key(&s.chat) {
            self.anew(&s.chat)
        }
    }
    pub(crate) fn heard(&mut self, scene: Scene) {
        let chat = scene.chat.clone();
        if scene.gone {
            let Some(i) = self.all.iter().position(|a| a.scene.id == scene.id) else {
                return;
            };
            self.all.remove(i);
            self.fills.remove(&scene.id);
            let front = self.tab.get(&chat).is_some_and(|t| *t == scene.id);
            if front {
                self.anew(&chat)
            }
            if self.of(&chat).next().is_none() {
                // nothing is left to be seen, but for why it did not open
                match scene.error.is_empty() {
                    true => self.up.retain(|c| *c != chat),
                    false => {
                        self.note = Some(Arc::new(SceneNote {
                            chat,
                            text: scene.error.clone(),
                            ..Default::default()
                        }))
                    }
                }
            }
            return;
        }
        if let Some(s) = self.mut_(&scene.id) {
            let was = std::mem::replace(&mut s.scene, Arc::new(scene));
            if was.chat != chat {
                self.rename(&was.chat.clone(), &chat)
            }
            return;
        }
        // a new one comes to the front, whoever has opened it
        self.opens = false;
        self.note = None;
        self.tab.insert(chat.clone(), scene.id.clone());
        self.raise(&chat);
        self.all.push(Shown {
            scene: Arc::new(scene),
            ..Default::default()
        })
    }
    /// A chat that was only begun has its name now.
    pub(crate) fn rename(&mut self, was: &Text, chat: &Text) {
        for s in self.all.iter_mut().filter(|s| s.scene.chat == *was) {
            Arc::make_mut(&mut s.scene).chat = chat.clone()
        }
        for c in self.up.iter_mut().filter(|c| *c == was) {
            *c = chat.clone()
        }
        if let Some(t) = self.tab.remove(was) {
            self.tab.insert(chat.clone(), t);
        }
        if self.whose == *was {
            self.whose = chat.clone()
        }
    }
    pub(crate) fn logged(&mut self, l: SceneLog) {
        let front = self.front().is_some_and(|f| f.scene.id == l.id);
        let Some(s) = self.mut_(&l.id) else { return };
        let rows = Arc::make_mut(&mut s.rows);
        if l.clear {
            rows.clear();
            s.bad = 0
        }
        for r in l.rows {
            s.bad += (bad(&r) && !front) as usize;
            let known = rows.iter().rev().take(40).any(|o| o.n == r.n);
            match rows.last_mut() {
                // the same once more is one line
                Some(last) if last.kind == r.kind && last.text == r.text && last.from == r.from => {
                    *last = r
                }
                _ if known => {}
                _ => rows.push(r),
            }
        }
        let n = rows.len().saturating_sub(KEPT);
        rows.drain(..n);
    }
    pub(crate) fn said(&mut self, n: SceneNote) {
        self.opens = false;
        self.note = Some(Arc::new(n))
    }
    pub(crate) fn got(&mut self, g: SceneGet) {
        if let Some(can) = &g.can {
            self.can = Some(Arc::new((**can).clone()))
        }
        match g.ok {
            true => self.gets.remove(&g.part),
            false => self.gets.insert(g.part.clone(), g),
        };
    }
    pub(crate) fn add(&mut self, id: &str, f: impl FnOnce(&mut Shown)) {
        if let Some(s) = self.mut_(id) {
            f(s)
        }
    }
    /// An engine that has ended has none of them any more.
    pub(crate) fn lost(&mut self) {
        self.all.clear();
        self.tab.clear();
        self.gets.clear();
        self.fills.clear();
        (self.opens, self.seeks) = (false, false)
    }
    /// It belongs to one of these chats, the first of them before the others. Nobody: it is not to be seen.
    pub(crate) fn belongs(&mut self, chats: &[Text]) -> bool {
        self.shown = self.finds(chats);
        self.shown
    }
    fn finds(&mut self, chats: &[Text]) -> bool {
        let up = |c: &&Text| self.is_up(c);
        let front = chats.first().filter(up);
        let stays = || chats.iter().find(|c| **c == self.whose).filter(up);
        let Some(chat) = front
            .or_else(stays)
            .or_else(|| chats.iter().find(up))
            .cloned()
        else {
            // in a window of its own it stays, whatever chats are open beside it
            let whose = self.whose.clone();
            return self.free && self.is_up(&whose) && self.of(&whose).next().is_some();
        };
        self.whose = chat;
        true
    }
}

impl Shared {
    pub fn scene(&mut self, act: SceneAct) {
        if self.screens {
            self.tell(Command::Screen { act })
        }
    }
    /// What is open beside a chat, and what could be.
    pub fn look_for_screens(&mut self, t: &Talk) {
        self.screens_with(t, None, None)
    }
    pub fn screens_with(&mut self, t: &Talk, set: Option<ScreensSet>, get: Option<Text>) {
        if self.screens {
            self.tell(Command::Screens {
                chat: t.current.clone(),
                draft: t.nick.clone(),
                project: (t.current.is_empty() && !t.project.is_empty()).then(|| t.project.clone()),
                set,
                get,
            })
        }
    }
    /// The place for them comes beside this chat.
    pub fn raise_stage(&mut self, t: &Talk) {
        self.stage.raise(&t.key());
        self.look_for_screens(t)
    }
    /// Opens one beside this chat.
    pub fn show(&mut self, t: &Talk, what: SceneOpen) {
        self.stage.opens = true;
        self.stage.note = None;
        self.stage.raise(&t.key());
        self.scene(SceneAct::Open(Box::new(SceneOpen {
            chat: t.current.clone(),
            draft: t.nick.clone(),
            project: (t.current.is_empty() && !t.project.is_empty()).then(|| t.project.clone()),
            ..what
        })))
    }
    pub fn seek_phones(&mut self) {
        if !std::mem::replace(&mut self.stage.seeks, true) {
            self.scene(SceneAct::Devices)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene(id: &str, chat: &str) -> Scene {
        Scene {
            id: id.into(),
            chat: chat.into(),
            ..Default::default()
        }
    }
    #[test]
    fn a_new_one_comes_to_the_front_and_the_last_takes_the_stage_along() {
        let mut s = Stage::default();
        assert!(!s.belongs(&["a".into()]));
        s.heard(scene("s1", "a"));
        assert!(s.belongs(&["b".into(), "a".into()]));
        assert_eq!(&*s.whose, "a");
        s.heard(scene("s2", "a"));
        assert_eq!(&*s.front().unwrap().scene.id, "s2");
        s.turn("s1");
        s.heard(Scene {
            gone: true,
            ..scene("s1", "a")
        });
        assert_eq!(&*s.front().unwrap().scene.id, "s2");
        s.heard(Scene {
            gone: true,
            ..scene("s2", "a")
        });
        assert!(!s.belongs(&["b".into(), "a".into()]));
        // one that has not opened leaves its reason
        s.heard(scene("s3", "a"));
        s.heard(Scene {
            gone: true,
            error: "no".into(),
            ..scene("s3", "a")
        });
        assert!(s.belongs(&["a".into()]));
        assert_eq!(&*s.note.as_ref().unwrap().text, "no");
    }
    #[test]
    fn it_goes_over_to_the_chat_that_gets_its_name() {
        let mut s = Stage::default();
        s.heard(scene("s1", "draft"));
        s.belongs(&["draft".into()]);
        s.heard(scene("s1", "aa"));
        assert!(s.belongs(&["aa".into()]));
        assert_eq!(&*s.front().unwrap().scene.id, "s1");
    }
    #[test]
    fn what_was_put_away_stays_away_until_something_new_comes() {
        let mut s = Stage::default();
        s.heard(scene("s1", "a"));
        s.lower(&"a".into());
        let again = Scenes {
            chat: "a".into(),
            open: vec![scene("s1", "a")],
            ..Default::default()
        };
        s.listed(again);
        assert!(!s.belongs(&["a".into()]));
        s.heard(scene("s2", "a"));
        assert!(s.belongs(&["a".into()]));
    }
    #[test]
    fn errors_are_counted_while_nobody_looks() {
        let row = |n, text: &str| SceneRow {
            n,
            kind: "error".into(),
            text: text.into(),
            ..Default::default()
        };
        let log = |rows| SceneLog {
            id: "s1".into(),
            rows,
            clear: false,
        };
        let mut s = Stage::default();
        s.heard(scene("s1", "a"));
        s.heard(scene("s2", "a"));
        s.belongs(&["a".into()]);
        s.logged(log(vec![row(1, "x"), row(2, "x"), row(3, "y")]));
        let one = s.get("s1").unwrap();
        assert_eq!((one.bad, one.rows.len()), (3, 2));
        s.logged(log(vec![row(3, "y")]));
        assert_eq!(s.get("s1").unwrap().rows.len(), 2);
        s.turn("s1");
        assert_eq!(s.get("s1").unwrap().bad, 0);
    }
}
