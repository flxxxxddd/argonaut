//! What one looks at on the page with the changes, and the notes that are written there. All of them go to the agent at
//! once.
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use argonaut_protocol::{Changed, Git, GitDiff, GitSaid, Text, mention};

use crate::diff::{Diff, Kind, Line};

/// Something that is said about lines of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub id: u64,
    pub path: Text,
    pub against: Text,
    /// the lines are gone, and their numbers are the ones from before
    pub old: bool,
    pub from: u32,
    pub to: u32,
    /// how they were when it was written
    pub quote: Vec<Text>,
    pub text: String,
}
impl Note {
    fn number(&self, l: &Line) -> u32 {
        if self.old { l.old } else { l.new }
    }
    /// The row that it stands under.
    pub fn row(&self, d: &Diff) -> Option<usize> {
        let at = |i: &usize| {
            d.line(*i)
                .is_some_and(|l| self.number(l) == self.to && self.to > 0)
        };
        (0..d.rows.len()).find(at)
    }
    pub fn has(&self, l: &Line) -> bool {
        let n = self.number(l);
        // a line that is gone is no part of what stands there now
        n > 0 && (self.from..=self.to).contains(&n) && !(self.old && l.kind == Kind::New)
    }
    /// The file is another one by now: it goes to where its lines are.
    fn follow(&mut self, d: &Diff) {
        let all: Vec<(u32, &Text)> = (0..d.rows.len())
            .filter_map(|i| d.line(i))
            .filter(|l| self.number(l) > 0)
            .map(|l| (self.number(l), &l.text))
            .collect();
        let n = self.quote.len();
        let fits = |w: &&[(u32, &Text)]| w.iter().map(|l| l.1).eq(self.quote.iter());
        let near = |w: &&[(u32, &Text)]| w[0].0.abs_diff(self.from);
        if n > 0
            && let Some(w) = all.windows(n).filter(fits).min_by_key(near)
        {
            (self.from, self.to) = (w[0].0, w[n - 1].0)
        }
    }
    pub fn place(&self) -> String {
        match self.from == self.to {
            true => format!("line {}", self.from),
            false => format!("lines {}–{}", self.from, self.to),
        }
    }
}
/// What lines say in a question: not all of it when there are many.
const QUOTED: usize = 12;

/// All notes as one question. `prefix` is where in the repository the project is; what is outside of it is named from
/// there, and told apart so the engine may read it.
pub fn question(notes: &[Note], prefix: &str) -> (String, Vec<Text>) {
    let mut all: Vec<&Note> = notes.iter().collect();
    all.sort_by(|a, b| (&a.path, a.from, a.id).cmp(&(&b.path, b.from, b.id)));
    let mut out = String::from(match all.len() {
        1 => "I have looked at the changes, and have a note:\n",
        _ => "I have looked at the changes, and have some notes. Go through all of them:\n",
    });
    let mut outside = vec![];
    for (i, n) in all.iter().enumerate() {
        // those of a chat are named from the project already
        let path = match n.path.strip_prefix(prefix) {
            _ if &*n.against == "chat" => n.path.to_string(),
            Some(p) => p.to_owned(),
            None => {
                let p = "../".repeat(prefix.matches('/').count()) + &n.path;
                outside.push(Text::from(&*p));
                p
            }
        };
        let text = n.text.trim().replace('\n', "\n   ");
        let lines = match n.from == n.to {
            true => n.from.to_string(),
            false => format!("{}-{}", n.from, n.to),
        };
        if all.len() > 1 {
            out += &format!("\n{}. ", i + 1)
        } else {
            out.push('\n')
        }
        if n.old {
            let more = n.quote.len().saturating_sub(QUOTED);
            let quote = n.quote.iter().take(QUOTED);
            let mut quote: Vec<&str> = quote.map(|l| &**l).collect();
            if more > 0 {
                quote.push("…")
            }
            let word = if n.from == n.to { "line" } else { "lines" };
            out += &format!(
                "`{path}`, the removed {word} {lines}:\n   ```\n   {}\n   ```\n   {text}\n",
                quote.join("\n   ")
            )
        } else {
            out += &format!("{}:{lines}\n   {text}\n", mention::written(&path))
        }
    }
    outside.dedup();
    (out.trim_end().into(), outside)
}

/// What is known of the repository of one folder, and what one has done with it so far.
#[derive(Clone, Default)]
pub struct Review {
    pub git: Option<Arc<Git>>,
    /// what was chosen to be compared, before the engine has answered
    pub against: Text,
    /// it was asked how things are, and has not said it yet
    pub asks: bool,
    /// files whose tick is not as it is at first
    flipped: HashSet<Text>,
    diffs: HashMap<(Text, Text, bool), Seen>,
    pub notes: Vec<Note>,
    last: u64,
    /// the step that is on its way, and what was said after the last one
    pub runs: Text,
    pub said: Option<Arc<GitSaid>>,
    /// the message that is written, and the words for a request to merge
    pub message: String,
    pub request: String,
}
#[derive(Clone)]
struct Seen {
    /// how the file was when it was asked for, and when the answer came
    asked: String,
    diff: Option<(Arc<Diff>, Arc<GitDiff>)>,
}
impl Review {
    pub(crate) fn new() -> Self {
        Self {
            against: "work".into(),
            ..Default::default()
        }
    }
    /// The files that are shown, once they are those that were chosen.
    pub fn now(&self) -> Option<&Arc<Git>> {
        self.git.as_ref().filter(|g| g.against == self.against)
    }
    pub fn files(&self) -> &[Changed] {
        self.now().map_or(&[], |g| &g.files)
    }
    /// What looks like a file with keys is only committed when one says so.
    pub fn ticked(&self, f: &Changed) -> bool {
        !f.secret != self.flipped.contains(&f.path)
    }
    pub fn flip(&mut self, path: &Text) {
        if !self.flipped.remove(path) {
            self.flipped.insert(path.clone());
        }
    }
    /// All of them, or none.
    pub fn tick(&mut self, on: bool) {
        let all = self.files().iter();
        self.flipped = all
            .filter(|f| !f.secret != on)
            .map(|f| f.path.clone())
            .collect()
    }
    pub fn chosen(&self) -> Vec<Changed> {
        let all = self.files().iter();
        all.filter(|f| self.ticked(f)).cloned().collect()
    }
    pub(crate) fn take(&mut self, g: Git) {
        self.asks = false;
        if g.against != self.against {
            return;
        }
        // another tick is for as long as the file is there
        if &*g.against == "work" {
            self.flipped
                .retain(|p| g.files.iter().any(|f| f.path == *p));
        }
        self.git = Some(Arc::new(g))
    }
    /// How a file is now. A diff that was made for something else is old.
    fn state(&self, path: &str) -> Option<String> {
        let g = self.now()?;
        let f = g.files.iter().find(|f| &*f.path == path)?;
        let head = g.log.first().map_or("", |c| &*c.id);
        Some(format!("{}@{head}@{}", f.seal, g.base))
    }
    /// It is not there, or not as the file is by now.
    pub fn lacks(&self, path: &Text, whole: bool) -> bool {
        let key = (self.against.clone(), path.clone(), whole);
        let state = self.state(path);
        state.is_some() && self.diffs.get(&key).map(|s| &s.asked) != state.as_ref()
    }
    /// Then it is asked for.
    pub(crate) fn wants(&mut self, path: &Text, whole: bool) -> bool {
        let Some(state) = self.state(path) else {
            return false;
        };
        let key = (self.against.clone(), path.clone(), whole);
        match self.diffs.get_mut(&key) {
            Some(s) if s.asked == state => false,
            Some(s) => {
                s.asked = state;
                true
            }
            None => {
                // what was looked at long ago is asked for again
                if self.diffs.len() > 60 {
                    self.diffs.clear()
                }
                self.diffs.insert(
                    key,
                    Seen {
                        asked: state,
                        diff: None,
                    },
                );
                true
            }
        }
    }
    pub(crate) fn show(&mut self, d: GitDiff) {
        let key = (d.against.clone(), d.path.clone(), d.whole);
        let Some(seen) = self.diffs.get_mut(&key) else {
            return;
        };
        let diff = Diff::read(&d.diff);
        for n in &mut self.notes {
            if n.path == d.path && n.against == d.against {
                n.follow(&diff)
            }
        }
        seen.diff = Some((Arc::new(diff), Arc::new(d)))
    }
    pub fn diff(&self, path: &Text, whole: bool) -> Option<&(Arc<Diff>, Arc<GitDiff>)> {
        let of = |whole| {
            let key = (self.against.clone(), path.clone(), whole);
            self.diffs.get(&key)?.diff.as_ref()
        };
        // until all of it has come the part is better than nothing
        of(whole).or_else(|| of(!whole))
    }

    // ── notes ──
    /// About the lines from one row to another, also upwards. Those of the side that the first one is on.
    pub fn about(&self, path: &Text, d: &Diff, from: usize, to: usize) -> Option<Note> {
        let old = d.line(from)?.kind == Kind::Old;
        let (a, b) = (from.min(to), from.max(to));
        let mut n = Note {
            path: path.clone(),
            against: self.against.clone(),
            old,
            ..Default::default()
        };
        for l in (a..=b).filter_map(|i| d.line(i)) {
            let at = n.number(l);
            if at == 0 {
                continue;
            }
            if n.from == 0 {
                n.from = at
            }
            n.to = at;
            n.quote.push(l.text.clone())
        }
        (n.from > 0).then_some(n)
    }
    /// It is there from now on, or is another one. Without a word it goes.
    pub fn note(&mut self, mut n: Note) {
        let gone = n.text.trim().is_empty();
        match self.notes.iter().position(|o| o.id == n.id && n.id > 0) {
            Some(i) if gone => drop(self.notes.remove(i)),
            Some(i) => self.notes[i] = n,
            None if gone => {}
            None => {
                self.last += 1;
                n.id = self.last;
                self.notes.push(n)
            }
        }
    }
    pub fn notes_on<'a>(&'a self, path: &'a str) -> impl Iterator<Item = &'a Note> {
        let here = move |n: &&Note| *n.path == *path && n.against == self.against;
        self.notes.iter().filter(here)
    }

    // ── steps ──
    pub(crate) fn heard(&mut self, said: GitSaid) {
        self.runs = "".into();
        if said.ok {
            match &*said.act {
                "word" if said.request => self.request = said.text.to_string(),
                "word" => self.message = said.text.to_string(),
                "commit" => self.message.clear(),
                "push" | "switch" => self.request.clear(),
                _ => {}
            }
        }
        self.said = Some(Arc::new(said))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str =
        "@@ -3,4 +3,5 @@ fn main() {\n same\n-one\n-two\n+three\n+four\n+five\n last\n";

    fn changed(path: &str, seal: &str) -> Changed {
        Changed {
            path: path.into(),
            seal: seal.into(),
            secret: path == ".env",
            ..Default::default()
        }
    }
    fn git(files: Vec<Changed>) -> Git {
        Git {
            against: "work".into(),
            files,
            ..Default::default()
        }
    }
    fn review(files: Vec<Changed>) -> Review {
        let mut r = Review::new();
        r.take(git(files));
        r
    }
    fn diff(path: &str, text: &str) -> GitDiff {
        GitDiff {
            against: "work".into(),
            path: path.into(),
            diff: text.into(),
            ..Default::default()
        }
    }
    #[test]
    fn a_file_with_keys_is_not_chosen_at_first() {
        let mut r = review(vec![changed("a", "1"), changed(".env", "1")]);
        let names = |r: &Review| {
            let all = r.chosen().into_iter().map(|f| f.path.to_string());
            all.collect::<Vec<_>>()
        };
        assert_eq!(names(&r), ["a"]);
        r.flip(&"a".into());
        r.flip(&".env".into());
        assert_eq!(names(&r), [".env"]);
        // it stays so for as long as they are there
        r.take(git(vec![changed("a", "2"), changed("b", "1")]));
        assert_eq!(names(&r), ["b"]);
        r.take(git(vec![changed("a", "2"), changed(".env", "1")]));
        assert!(names(&r).is_empty());
        r.tick(true);
        assert_eq!(names(&r).len(), 2);
        r.tick(false);
        assert!(names(&r).is_empty());
    }
    #[test]
    fn a_diff_is_asked_for_when_the_file_is_another_one() {
        let mut r = review(vec![changed("a", "1")]);
        let a = Text::from("a");
        assert!(r.wants(&a, false) && !r.wants(&a, false) && !r.wants(&"b".into(), false));
        assert!(r.diff(&a, false).is_none());
        r.show(diff("a", TEXT));
        assert_eq!(r.diff(&a, true).unwrap().0.rows.len(), 8);
        r.take(git(vec![changed("a", "2")]));
        // the old one is seen until the new one is there
        assert!(r.wants(&a, false) && r.diff(&a, false).is_some());
    }
    #[test]
    fn a_note_goes_with_its_lines() {
        let mut r = review(vec![changed("a", "1")]);
        let a = Text::from("a");
        r.wants(&a, false);
        r.show(diff("a", TEXT));
        let d = r.diff(&a, false).unwrap().0.clone();
        // upwards, and only what is on the side where it has begun
        let mut n = r.about(&a, &d, 6, 3).unwrap();
        assert_eq!((n.old, n.from, n.to), (false, 4, 6));
        assert_eq!(n.quote, ["three".into(), "four".into(), "five".into()]);
        n.text = "why?".into();
        r.note(n);
        let n = r.about(&a, &d, 2, 3).unwrap();
        assert_eq!((n.old, n.place()), (true, "lines 4–5".into()));
        assert!(r.about(&a, &d, 0, 3).is_none());
        // three lines more above it
        r.show(diff("a", &TEXT.replace("+3,5", "+6,5")));
        assert_eq!((r.notes[0].from, r.notes[0].to), (7, 9));
        let d = r.diff(&a, false).unwrap().0.clone();
        assert_eq!(r.notes[0].row(&d), Some(6));
        // one whose lines are gone stays where it was
        r.show(diff("a", "@@ -1 +1 @@\n-a\n+b\n"));
        assert_eq!(r.notes[0].from, 7);
        let mut n = r.notes[0].clone();
        n.text = " ".into();
        r.note(n);
        assert!(r.notes.is_empty());
    }
    #[test]
    fn the_notes_are_one_question() {
        let note = |path: &str, from, to, old, text: &str| Note {
            path: path.into(),
            against: "work".into(),
            from,
            to,
            old,
            quote: vec!["gone();".into()],
            text: text.into(),
            ..Default::default()
        };
        let one = [note("app/src/a b.rs", 4, 4, false, "why?")];
        let (text, named) = question(&one, "app/");
        assert_eq!(
            text,
            "I have looked at the changes, and have a note:\n\n@\"src/a b.rs\":4\n   why?"
        );
        assert!(named.is_empty());
        let all = [
            note("app/b.rs", 9, 12, false, "this is\ntoo long"),
            note("app/b.rs", 2, 2, true, "it was needed"),
            note("lib/c.rs", 1, 1, false, "no"),
        ];
        let (text, named) = question(&all, "app/");
        assert_eq!(
            text,
            "I have looked at the changes, and have some notes. Go through all of them:\n\n1. `b.rs`, the removed line 2:\n   ```\n   gone();\n   ```\n   it was needed\n\n2. @b.rs:9-12\n   this is\n   too long\n\n3. @../lib/c.rs:1\n   no"
        );
        assert_eq!(named, ["../lib/c.rs".into()]);
    }
}
