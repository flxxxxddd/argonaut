//! A screen as text: what is on it, line by line, and a name for everything that can be touched.
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::Area;

/// So many lines are told at once.
const LINES: usize = 220;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    /// `e12`, and it stays the same for as long as the thing is there
    pub id: String,
    pub role: String,
    pub name: String,
    pub area: Area,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub title: String,
    pub place: String,
    pub lines: Vec<String>,
    /// what there is above and below of what is seen
    pub more: String,
    pub marks: Vec<Mark>,
}
impl Look {
    /// All of it.
    pub fn text(&self) -> String {
        let mut out = self.head();
        if self.lines.is_empty() {
            out += "(nothing that can be read: an empty page, or only a drawing. Look at the picture)\n"
        }
        for l in self.lines.iter().take(LINES) {
            out += l;
            out.push('\n')
        }
        let rest = self.lines.len().saturating_sub(LINES);
        if rest > 0 {
            out += &format!("({rest} more lines: scroll, or look with `ref` at a part)\n")
        }
        if !self.more.is_empty() {
            out += &format!("({})\n", self.more)
        }
        out
    }
    fn head(&self) -> String {
        match (self.title.is_empty(), self.place.is_empty()) {
            (true, true) => String::new(),
            (true, _) => format!("{}\n", self.place),
            (_, true) => format!("{}\n", self.title),
            _ => format!("{} · {}\n", self.title, self.place),
        }
    }
    /// What is other than before. All of it when little is left of what was there.
    pub fn since(&self, was: &Look) -> String {
        if was.lines.is_empty() || was.place != self.place {
            return self.text();
        }
        let (old, new): (HashSet<&String>, HashSet<&String>) =
            (was.lines.iter().collect(), self.lines.iter().collect());
        let gone: Vec<&String> = was.lines.iter().filter(|l| !new.contains(l)).collect();
        let come: Vec<&String> = self.lines.iter().filter(|l| !old.contains(l)).collect();
        if gone.is_empty() && come.is_empty() {
            return "nothing that can be read has changed on the screen\n".into();
        }
        if (gone.len() + come.len()) * 2 > self.lines.len().max(8) + was.lines.len() {
            return self.text();
        }
        let mut out = String::from("what has changed on the screen:\n");
        for (sign, all) in [('-', gone), ('+', come)] {
            for l in all.iter().take(60) {
                out += &format!("{sign} {}\n", l.trim_start())
            }
            if all.len() > 60 {
                out += &format!("{sign} … {} more\n", all.len() - 60)
            }
        }
        out
    }
    /// What it is, in words: `button Save`.
    pub fn called(&self, id: &str) -> String {
        let m = self.mark(id);
        m.map_or(String::new(), |m| {
            format!("{} {}", m.role, m.name).trim().into()
        })
    }
    pub fn mark(&self, id: &str) -> Option<&Mark> {
        let id = id.trim().trim_start_matches('@');
        self.marks.iter().find(|m| m.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn look(lines: &[&str]) -> Look {
        Look {
            title: "t".into(),
            place: "http://localhost/".into(),
            lines: lines.iter().map(|l| l.to_string()).collect(),
            ..Default::default()
        }
    }
    #[test]
    fn only_what_has_changed() {
        let all: Vec<String> = (0..30).map(|i| format!("@e{i} button \"{i}\"")).collect();
        let all: Vec<&str> = all.iter().map(|s| s.as_str()).collect();
        let was = look(&all);
        let mut next = all.clone();
        next[3] = "@e3 button \"three\"";
        let now = look(&next);
        assert_eq!(
            now.since(&was),
            "what has changed on the screen:\n- @e3 button \"3\"\n+ @e3 button \"three\"\n"
        );
        assert!(was.since(&was).starts_with("nothing"));
        assert!(look(&["other"]).since(&was).starts_with("t · http"));
        assert!(was.since(&Look::default()).starts_with("t · http"));
    }
}
