//! One question to several models: their chats stand beside each other, and one of them goes on.
use std::{collections::HashSet, time::Instant};

use argonaut_protocol::{Command, Race, RaceAct, Role, Row, State, Text};

use crate::{Desk, Shared, Talk, TalkId, grid::Seat, grid::Side, words::price};

/// So many can be asked at once.
pub const SEVERAL: usize = 4;

/// How one of them has done.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rank {
    /// everybody is done, and this one was the first
    pub quickest: bool,
    /// the server has told a price for everybody, and this one has the smallest
    pub cheapest: bool,
}

/// What one of them has done so far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tally {
    /// seconds
    pub took: Option<f64>,
    /// that it has written
    pub tokens: Option<u64>,
    pub cost: String,
    pub files: usize,
    pub added: u64,
    pub removed: u64,
}

impl Talk {
    /// A question is on its way to several models: their chats are being made.
    pub fn sets_off(&self) -> bool {
        !self.asked.is_empty() && self.sent()
    }
    /// What the last answer has come to.
    pub fn tally(&self) -> Tally {
        let Some(m) = self.messages.last().filter(|m| m.role == Role::Assistant) else {
            return Tally::default();
        };
        let bill = m.receipt.as_ref();
        let edits = m
            .parts
            .iter()
            .filter(|p| p.state == State::Done && p.code.is_none_or(|c| c == 0));
        let mut files = HashSet::new();
        let (mut added, mut removed) = (0, 0);
        for c in edits.filter_map(|p| p.change.as_ref()) {
            files.insert(&c.path);
            added += c.added;
            removed += c.removed
        }
        Tally {
            took: m.took,
            tokens: bill.and_then(|b| b.reported.as_ref()?.output),
            cost: price(bill.and_then(|b| b.cost.as_ref())),
            files: files.len(),
            added,
            removed,
        }
    }
    /// Why the next question can not go to several models, nothing when it can.
    pub fn alone(&self, desk: &Shared) -> &'static str {
        match () {
            _ if !desk.races => "not in this version",
            _ if self.race.is_some() => "take one of the answers first",
            _ if self.busy(desk) => "wait for the current answer",
            _ => "",
        }
    }
    /// One more model is asked too, or one less.
    pub fn also(&mut self, model: &Text) {
        match self.several.iter().position(|m| m == model) {
            Some(i) => {
                self.several.remove(i);
            }
            None if self.several.len() < SEVERAL => self.several.push(model.clone()),
            None => {}
        }
    }
    /// The models of the next question, when there are several.
    pub fn many(&self) -> &[Text] {
        match self.several.len() {
            0 | 1 => &[],
            _ => &self.several,
        }
    }
    /// This answer is the one. Without `files` the project stays as it is.
    pub fn take_it(&mut self, files: bool, desk: &mut Shared) {
        if self.race.is_some() && !self.taking {
            self.taking = true;
            self.clash.clear();
            desk.tell(Command::Race {
                act: RaceAct::Take {
                    chat: self.current.clone(),
                    files,
                },
            })
        }
    }
    pub fn drop_it(&mut self, desk: &mut Shared) {
        if self.race.is_some() {
            desk.tell(Command::Race {
                act: RaceAct::Drop {
                    chat: self.current.clone(),
                },
            })
        }
    }
    /// None of them was good: the question comes back.
    pub fn drop_all(&mut self, desk: &mut Shared) {
        if self.race.is_some() {
            desk.tell(Command::Race {
                act: RaceAct::End {
                    chat: self.current.clone(),
                },
            })
        }
    }
    /// It can be taken: the answer is there, or a plan that waits for a word.
    pub fn may_be_taken(&self, desk: &Shared) -> bool {
        let Some(race) = &self.race else {
            return false;
        };
        let said = self
            .messages
            .last()
            .is_some_and(|m| m.role == Role::Assistant && !m.parts.is_empty());
        let plan = self
            .question()
            .is_some_and(|q| &*q.name == "propose_plan" && !race.copy);
        said && (plan || !self.busy(desk) && self.question().is_none())
    }
}

impl Desk {
    /// All open chats that answer the same as this one, with it.
    pub fn rivals(&self, race: &str) -> impl Iterator<Item = &Talk> {
        let mut all: Vec<_> = self
            .talks
            .iter()
            .filter(|t| t.race.as_ref().is_some_and(|r| *r.id == *race))
            .collect();
        all.sort_by_key(|t| t.race.as_ref().map(|r| r.at));
        all.into_iter()
    }
    pub fn rank(&self, id: TalkId) -> Rank {
        let Some(race) = self.talk(id).and_then(|t| t.race.as_ref()) else {
            return Rank::default();
        };
        let all: Vec<_> = self.rivals(&race.id).collect();
        if all.len() < 2 || all.iter().any(|t| !t.may_be_taken(self)) {
            return Rank::default();
        }
        let took = |t: &Talk| t.messages.last().and_then(|m| m.took);
        let cost = |t: &Talk| {
            let bill = t.messages.last()?.receipt.as_ref()?;
            let cost = bill.cost.as_ref()?;
            Some((
                cost.amount.as_ref()?.parse::<f64>().ok()?,
                cost.currency.clone(),
            ))
        };
        let least = |all: Vec<Option<f64>>| -> Option<f64> {
            let all: Option<Vec<f64>> = all.into_iter().collect();
            let all = all?;
            let least = all.iter().copied().fold(f64::INFINITY, f64::min);
            // two that are the same have both not won
            (all.iter().filter(|n| **n == least).count() == 1).then_some(least)
        };
        let me = self.talk(id).expect("it was there");
        let quick = least(all.iter().map(|t| took(t)).collect());
        let one = cost(me).map(|c| c.1);
        let cheap = least(
            all.iter()
                .map(|t| cost(t).filter(|c| Some(&c.1) == one.as_ref()).map(|c| c.0))
                .collect(),
        );
        Rank {
            quickest: quick.is_some() && took(me) == quick,
            cheapest: cheap.is_some() && cost(me).map(|c| c.0) == cheap,
        }
    }
    /// The engine says what goes on with such a question.
    pub(crate) fn raced(&mut self, r: Race, now: Instant) {
        if !r.chats.is_empty() {
            return self.line_up(&r);
        }
        if !r.chat.is_empty() {
            // it could not be taken
            if let Some(t) = self.talks.iter_mut().find(|t| t.current == r.chat) {
                t.taking = false;
                t.clash = r.conflicts;
                if !r.problem.is_empty() {
                    t.hint(r.problem, now)
                }
            }
            return;
        }
        let here = |t: &Talk, chats: &[Text]| chats.contains(&t.current);
        let of = |chats: &[Text], me: &Self| -> Vec<TalkId> {
            let all = me.order().into_iter();
            all.filter(|id| me.talk(*id).is_some_and(|t| here(t, chats)))
                .collect()
        };
        let mut free = of(&r.gone, self);
        if !r.was.is_empty() {
            free.extend(of(std::slice::from_ref(&r.was), self))
        }
        if let Some(took) = &r.took {
            let home = self.at(took).or(free.first().copied());
            if let Some(home) = home {
                free.retain(|id| *id != home);
                self.with(home, |t, d, now| t.goes_on(took, &r, d, now));
                self.face(home)
            }
        }
        for id in free {
            if self.talks.len() > 1 {
                self.shut(id)
            } else {
                // another one that answers the same is not open yet
                let other = |c: &&Row| *c.race == *r.id && !r.gone.contains(&c.id);
                let other = self.chats.iter().find(other).map(|c| c.id.clone());
                self.with(id, |t, d, now| match other {
                    Some(chat) => t.open(&chat, d),
                    None => t.fresh(d, now),
                });
            }
        }
        self.forget_closed(|chat| r.gone.iter().any(|g| **g == *chat) || *r.was == *chat)
    }
    /// They begin: the first one where the question was asked, the others on its right.
    fn line_up(&mut self, r: &Race) {
        let asked = self
            .talks
            .iter()
            .find(|t| !t.asked.is_empty() && t.current == r.of);
        let Some(first) = asked.map(|t| t.id) else {
            return;
        };
        let mut by = first;
        for (i, chat) in r.chats.iter().enumerate() {
            if i == 0 {
                self.with(first, |t, d, _| {
                    t.asked.clear();
                    t.sending.stop();
                    t.open(chat, d)
                });
            } else if !self.full() {
                by = self.add(chat, Seat::Talk(by), Side::Right)
            }
        }
        self.face(first)
    }
}
impl Talk {
    /// This one was taken, or none of them and it is as it was before.
    fn goes_on(&mut self, chat: &Text, r: &Race, desk: &mut Shared, now: Instant) {
        self.taking = false;
        if chat.is_empty() {
            let (project, mode) = (self.project.clone(), self.race.as_ref().map(|r| r.mode));
            self.fresh(desk, now);
            self.project = project;
            self.mode = mode.unwrap_or_default()
        } else if *chat == self.current {
            desk.tell(Command::Open { chat: chat.clone() })
        } else {
            self.open(chat, desk)
        }
        if !r.text.is_empty() && self.draft.is_empty() {
            self.write(r.text.to_string(), now)
        }
        let note = match (r.files.len(), r.left.len()) {
            (_, n) if n > 0 => format!("not taken: {}", r.left.join(", ")),
            (0, _) => return,
            (1, _) => format!("{} is in the project now", r.files[0]),
            (n, _) => format!("{n} files are in the project now"),
        };
        self.hint(note, now)
    }
}
