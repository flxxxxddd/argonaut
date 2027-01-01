//! What a line of the talk is. The engine has messages with parts, one reads lines.
use std::sync::Arc;

use argonaut_client::{Block, Talk, protocol};
use protocol::{Message, Part, Role, State, Text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Is {
    Ask,
    Text,
    Thought,
    Step,
    /// an answered question, a decided plan, a list of steps
    Receipt,
    Helpers,
    /// nothing of its own, only the end of an answer
    Nothing,
}
#[derive(Clone)]
pub struct Row {
    pub message: Arc<Message>,
    pub index: usize,
    pub part: Option<Arc<Part>>,
    pub is: Is,
    /// the end of its message
    pub tail: bool,
    /// of the last message
    pub last: bool,
    /// the next line hangs on the same thread
    pub threaded: bool,
}
/// The same line in the next version of a message.
pub type RowKey = (Text, usize);

impl Row {
    pub fn key(&self) -> RowKey {
        (self.message.id.clone(), self.index)
    }
    pub fn mine(&self) -> bool {
        self.message.role == Role::User
    }
    fn same(&self, other: &Row) -> bool {
        let part = match (&self.part, &other.part) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        part && self.is == other.is
            && self.threaded == other.threaded
            && self.tail == other.tail
            && self.last == other.last
            // only the end of an answer shows what is said of all of it
            && (!self.tail || Arc::ptr_eq(&self.message, &other.message))
    }
}

const ALONE: [&str; 4] = ["todo", "ask_user", "propose_plan", "delegate"];

fn is(b: &Block) -> Is {
    if b.message.role == Role::User {
        // a command by hand
        return if b.part.is_some() { Is::Step } else { Is::Ask };
    }
    let Some(p) = &b.part else { return Is::Nothing };
    match p.kind {
        protocol::Kind::Text => Is::Text,
        protocol::Kind::Thinking => Is::Thought,
        protocol::Kind::Tool => match &*p.name {
            // of several lists of steps only the newest one counts
            "todo" => {
                let later = &b.message.parts[(b.index + 1).min(b.message.parts.len())..];
                if later.iter().any(|p| &*p.name == "todo") {
                    Is::Nothing
                } else {
                    Is::Receipt
                }
            }
            // while it waits it stands above the composer
            "ask_user" | "propose_plan" if p.state == State::Question => Is::Nothing,
            "ask_user" | "propose_plan" => Is::Receipt,
            "delegate" => Is::Helpers,
            _ => Is::Step,
        },
    }
}
pub fn rows(talk: &Talk) -> Vec<Row> {
    let newest = talk.messages.last().map(|m| m.id.clone());
    talk.blocks()
        .into_iter()
        .map(|b| {
            let is = is(&b);
            let next = b.message.parts.get(b.index + 1);
            let works = |p: &Arc<Part>| {
                p.kind == protocol::Kind::Thinking
                    || p.kind == protocol::Kind::Tool && !ALONE.contains(&&*p.name)
            };
            Row {
                threaded: matches!(is, Is::Step | Is::Thought) && next.is_some_and(works),
                last: Some(&b.message.id) == newest.as_ref(),
                tail: b.tail,
                index: b.index,
                part: b.part,
                message: b.message,
                is,
            }
        })
        .collect()
}
/// What has changed between two versions of a talk: the lines in the middle that are others now, and those that are
/// the same but have to be measured again.
pub struct Change {
    pub from: usize,
    pub old: usize,
    pub new: usize,
    pub again: Vec<usize>,
}
pub fn change(old: &[Row], new: &[Row]) -> Change {
    let key = |r: &Row| (r.message.id.clone(), r.index);
    let from = old
        .iter()
        .zip(new)
        .take_while(|(a, b)| key(a) == key(b))
        .count();
    let end = old[from..]
        .iter()
        .rev()
        .zip(new[from..].iter().rev())
        .take_while(|(a, b)| key(a) == key(b))
        .count();
    let shift = new.len() as isize - old.len() as isize;
    let again = (0..new.len())
        .filter(|&i| i < from || i >= new.len() - end)
        .filter(|&i| {
            let was = if i < from {
                i
            } else {
                (i as isize - shift) as usize
            };
            !old[was].same(&new[i])
        })
        .collect();
    Change {
        from,
        old: old.len() - from - end,
        new: new.len() - from - end,
        again,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_client::{Desk, protocol::Line};

    fn talk(messages: &str) -> Desk {
        let mut d = Desk::new("t");
        d.up = true;
        let line = format!(r#"{{"dialog":{{"id":"c","messages":{messages}}}}}"#);
        d.take(Line::read(&line));
        d
    }
    const TWO: &str = r#"[
        {"id":"a","role":"user","at":1,"text":"do it"},
        {"id":"b","role":"assistant","at":2,"parts":[
            {"type":"thinking","text":"hm"},
            {"type":"tool","id":"1","name":"run_command","state":"done","command":"ls"},
            {"type":"tool","id":"2","name":"todo","state":"done","args":{"items":[]}},
            {"type":"tool","id":"3","name":"todo","state":"done","args":{"items":[]}},
            {"type":"text","text":"so"}]}]"#;
    #[test]
    fn a_message_becomes_lines() {
        let d = talk(TWO);
        let r = rows(d.front());
        let kinds: Vec<_> = r.iter().map(|r| r.is).collect();
        assert_eq!(
            kinds,
            [
                Is::Ask,
                Is::Thought,
                Is::Step,
                Is::Nothing,
                Is::Receipt,
                Is::Text
            ]
        );
        // the thought and the step hang together, the step and the list do not
        assert!(r[1].threaded && !r[2].threaded);
        assert!(r[5].tail && r[5].last && !r[0].last);
    }
    #[test]
    fn only_what_is_new_is_new() {
        let d = talk(TWO);
        let old = rows(d.front());
        let same = change(&old, &old);
        assert_eq!((same.old, same.new, same.again.len()), (0, 0, 0));
        // the last text goes on: the same line, measured again
        let mut new = old.clone();
        let p = Arc::make_mut(new[5].part.as_mut().unwrap());
        p.text = "so it is".into();
        let c = change(&old, &new);
        assert_eq!((c.old, c.new, c.again), (0, 0, vec![5]));
        // a line in the middle and one at the end
        let mut new = old.clone();
        let mut one = new[2].clone();
        one.index = 9;
        new.insert(3, one);
        let c = change(&old, &new);
        assert_eq!((c.from, c.old, c.new), (3, 0, 1));
    }
}
