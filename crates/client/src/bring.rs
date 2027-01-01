//! Chats that were held with another agent on this computer: which there are, which of them were chosen, and how far it is
//! with those that come here.
use std::collections::{HashMap, HashSet};

use argonaut_protocol::{Bring, BringAct, Brought, Command, Foreign, Text};

/// So many go to the engine at once.
const AT_ONCE: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct Bringing {
    /// nothing as long as nobody has looked
    pub rows: Option<Vec<Foreign>>,
    pub chosen: HashSet<Text>,
    /// those that are on their way, the first one is worked at
    pub coming: Vec<Text>,
    /// so many were asked for, and so many of them are here
    pub asked: usize,
    pub came: usize,
    /// why one of them is not
    pub failed: HashMap<Text, Text>,
    /// this one is opened as soon as it is here
    opens: Option<Text>,
    /// one that was opened this way; the page takes it
    pub opened: Option<Text>,
    /// goes up with every change of the rows
    pub turn: u64,
}
/// The chats of one folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub project: Text,
    pub rows: Vec<Foreign>,
}
fn has(c: &Foreign, words: &[String]) -> bool {
    let text = format!("{} {} {}", c.title, c.project, c.branch).to_lowercase();
    words.iter().all(|w| text.contains(w.as_str()))
}
impl Bringing {
    pub fn look() -> Command {
        Command::Bring {
            act: BringAct::Look {},
        }
    }
    pub(crate) fn listed(&mut self, b: Bring) {
        let there = |id: &Text| b.rows.iter().any(|r| r.id == *id);
        self.chosen.retain(there);
        self.rows = Some(b.rows);
        self.turn += 1
    }
    /// How many there are of each agent.
    pub fn of(&self, from: &str) -> usize {
        let rows = self.rows.iter().flatten();
        rows.filter(|r| &*r.from == from).count()
    }
    /// Those that fit, by their folders. The folder with the newest chat comes first. An empty `from` is everybody.
    pub fn groups(&self, typed: &str, from: &str) -> Vec<Group> {
        let words: Vec<_> = typed
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let mut out: Vec<Group> = vec![];
        for r in self.rows.iter().flatten() {
            if !from.is_empty() && &*r.from != from || !has(r, &words) {
                continue;
            }
            match out.iter_mut().find(|g| g.project == r.project) {
                Some(g) => g.rows.push(r.clone()),
                None => out.push(Group {
                    project: r.project.clone(),
                    rows: vec![r.clone()],
                }),
            }
        }
        out
    }
    /// It can be chosen: all of it is not here yet.
    pub fn may(&self, c: &Foreign) -> bool {
        (c.here.is_empty() || c.grown) && !self.coming.contains(&c.id)
    }
    /// All of these, or none of them when all of them are chosen already.
    pub fn flip(&mut self, ids: &[Text]) {
        let all = ids.iter().all(|id| self.chosen.contains(id));
        for id in ids {
            match all {
                true => self.chosen.remove(id),
                false => self.chosen.insert(id.clone()),
            };
        }
    }
    /// These come here, the one that is to be opened first.
    pub fn take(&mut self, ids: Vec<Text>, open: bool) -> Option<Command> {
        let mut ids: Vec<_> = ids
            .into_iter()
            .filter(|id| !self.coming.contains(id))
            .collect();
        ids.truncate(AT_ONCE);
        if ids.is_empty() {
            return None;
        }
        if self.coming.is_empty() {
            (self.asked, self.came) = (0, 0)
        }
        for id in &ids {
            self.failed.remove(id);
            self.chosen.remove(id);
        }
        if open {
            self.opens = ids.first().cloned()
        }
        self.asked += ids.len();
        self.coming.extend(ids.iter().cloned());
        let act = BringAct::Take { ids };
        Some(Command::Bring { act })
    }
    /// The chosen ones, in the order they are shown.
    pub fn take_chosen(&mut self) -> Option<Command> {
        let rows = self.rows.iter().flatten().map(|r| r.id.clone());
        let ids = rows.filter(|id| self.chosen.contains(id)).collect();
        self.take(ids, false)
    }
    /// One of them is here, or can not come. Says which chat is opened now.
    pub(crate) fn heard(&mut self, b: Brought) -> Option<Text> {
        self.coming.retain(|id| *id != b.id);
        let opens = self.opens.take_if(|id| *id == b.id).is_some();
        if !b.problem.is_empty() {
            self.failed.insert(b.id, b.problem);
            return None;
        }
        self.came += 1;
        self.turn += 1;
        if let Some(r) = self.rows.iter_mut().flatten().find(|r| r.id == b.id) {
            (r.here, r.grown) = (b.chat.clone(), false)
        }
        opens.then(|| {
            self.opened = Some(b.chat.clone());
            b.chat
        })
    }
    /// An engine that has ended brings nothing.
    pub(crate) fn lost(&mut self) {
        self.coming.clear();
        self.opens = None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(id: &str, from: &str, title: &str, project: &str) -> Foreign {
        Foreign {
            id: id.into(),
            from: from.into(),
            title: title.into(),
            project: project.into(),
            ..Foreign::default()
        }
    }
    fn some() -> Bringing {
        let mut b = Bringing::default();
        b.listed(Bring {
            rows: vec![
                chat("1", "claude", "Mend the parser", "/a/one"),
                chat("2", "codex", "Почини Парсер", "/a/two"),
                chat("3", "claude", "Write the docs", "/a/one"),
            ],
        });
        b
    }
    fn ids(groups: &[Group]) -> Vec<Vec<&str>> {
        groups
            .iter()
            .map(|g| g.rows.iter().map(|r| &*r.id).collect())
            .collect()
    }
    #[test]
    fn they_are_found_by_folder_and_by_words() {
        let b = some();
        assert_eq!((b.of("claude"), b.of("codex")), (2, 1));
        assert_eq!(ids(&b.groups("", "")), [vec!["1", "3"], vec!["2"]]);
        assert_eq!(ids(&b.groups("", "codex")), [["2"]]);
        assert_eq!(ids(&b.groups("парсер", "")), [["2"]]);
        assert_eq!(ids(&b.groups("one docs", "")), [["3"]]);
        assert!(b.groups("one docs", "codex").is_empty());
    }
    #[test]
    fn what_is_chosen_comes_one_after_the_other() {
        let mut b = some();
        let all: Vec<Text> = ["1", "3"].map(Text::from).to_vec();
        b.flip(&all[..1]);
        b.flip(&all);
        assert_eq!(b.chosen.len(), 2);
        b.flip(&all);
        assert!(b.chosen.is_empty());
        b.flip(&all);
        let act = BringAct::Take { ids: all.clone() };
        assert_eq!(b.take_chosen(), Some(Command::Bring { act }));
        assert!(b.chosen.is_empty() && b.take_chosen().is_none());
        // what comes already is not asked for again
        assert!(!b.may(&chat("1", "claude", "", "")) && b.take(all, true).is_none());
        let here = |id: &str, chat: &str, problem: &str| Brought {
            id: id.into(),
            chat: chat.into(),
            problem: problem.into(),
            left: 0,
        };
        assert_eq!(b.heard(here("1", "aa", "")), None);
        assert_eq!(b.heard(here("3", "", "it is gone")), None);
        assert_eq!((b.asked, b.came, b.coming.len()), (2, 1, 0));
        assert_eq!(&*b.failed["3"], "it is gone");
        assert_eq!(&*b.rows.as_ref().unwrap()[0].here, "aa");
        // and one that is pressed is opened
        assert!(b.take(vec!["3".into()], true).is_some() && b.failed.is_empty());
        assert_eq!((b.asked, b.came), (1, 0));
        assert_eq!(b.heard(here("3", "cc", "")), Some("cc".into()));
        assert_eq!(b.opened.as_deref(), Some("cc"));
    }
}
