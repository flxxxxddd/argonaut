//! One field for everything: what there is to do, to open and to pick, and which of it fits the words best.
use argonaut_protocol::Text;

/// What happens with the one that is picked.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// what a shortcut does, by its name
    Key(&'static str),
    /// a command of the composer
    Slash(&'static str),
    /// a question that was kept
    Recipe(Text),
    Chat(Text),
    Model(Text),
    /// a new chat in this folder
    Folder(Text),
    /// a page of the settings, and a row of it
    Setting(&'static str, Option<&'static str>),
    /// the words themselves are the question
    Ask,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub icon: &'static str,
    pub title: String,
    pub detail: String,
    /// its shortcut, as the list of shortcuts writes it
    pub keys: Option<String>,
    /// why it can not be done now
    pub off: &'static str,
    pub go: Go,
}
impl Hit {
    pub fn new(go: Go, icon: &'static str, title: impl Into<String>) -> Self {
        Hit {
            icon,
            title: title.into(),
            detail: String::new(),
            keys: None,
            off: "",
            go,
        }
    }
    pub fn says(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }
}
/// Something that can be found, before anything was typed.
#[derive(Clone, Debug)]
pub struct Thing {
    pub group: &'static str,
    /// other words that it is looked for with
    pub words: String,
    /// it is there before anything is typed
    pub first: bool,
    pub hit: Hit,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Head(&'static str),
    Hit(Hit),
}

/// So many of one group, when something is looked for.
const EACH: usize = 6;
/// The letters stand in this order somewhere in there, with at most six others between two of them.
fn scattered(word: &str, text: &str) -> bool {
    let all: Vec<char> = text.chars().collect();
    (0..all.len()).any(|from| {
        let mut at = from;
        word.chars().enumerate().all(|(i, c)| {
            let most = if i == 0 { 1 } else { 7 };
            let found = all[at..].iter().take(most).position(|x| *x == c);
            at += found.map_or(0, |n| n + 1);
            found.is_some()
        })
    })
}
/// How well the words fit, nothing when one of them does not. All small letters.
fn fits(words: &[&str], title: &str, more: &str) -> Option<i32> {
    let begins = |text: &str, w: &str| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|p| p.starts_with(w))
    };
    let mut sum = 0;
    for w in words {
        sum += match () {
            _ if title.starts_with(w) => 100,
            _ if begins(title, w) => 80,
            _ if title.contains(w) => 50,
            _ if begins(more, w) => 42,
            _ if more.contains(w) => 26,
            _ if w.chars().count() > 2 && scattered(w, title) => 10,
            _ => return None,
        }
    }
    let whole = words.len() > 1 && title.contains(&words.join(" "));
    // of two that fit as well, the one with less besides is meant
    let typed: usize = words.iter().map(|w| w.chars().count()).sum();
    let share = 15 * typed / title.chars().count().max(1);
    Some(sum / words.len().max(1) as i32 + share.min(15) as i32 + if whole { 30 } else { 0 })
}
/// The best ones under their heads, the group with the best of all first. Without words it is what is always wanted.
pub fn lines(things: &[Thing], typed: &str) -> Vec<Line> {
    let low = typed.trim().to_lowercase();
    let words: Vec<_> = low.split_whitespace().collect();
    // a name, the best score in it, and all of it with the scores
    type Group<'a> = (&'static str, i32, Vec<(i32, &'a Hit)>);
    let mut groups: Vec<Group> = vec![];
    for t in things {
        let score = if words.is_empty() {
            t.first.then_some(0)
        } else {
            fits(&words, &t.hit.title.to_lowercase(), &t.words.to_lowercase())
        };
        let Some(score) = score else { continue };
        // what can not be done now is no first choice, and one wants to do things more often than to set them
        let score = match () {
            _ if !t.hit.off.is_empty() => score / 3,
            _ if matches!(t.hit.go, Go::Setting(..)) => score * 3 / 4,
            _ => score,
        };
        match groups.iter_mut().find(|g| g.0 == t.group) {
            Some(g) => {
                g.1 = g.1.max(score);
                g.2.push((score, &t.hit))
            }
            None => groups.push((t.group, score, vec![(score, &t.hit)])),
        }
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.1));
    let mut out = vec![];
    for (name, _, mut hits) in groups {
        hits.sort_by_key(|h| std::cmp::Reverse(h.0));
        if !words.is_empty() {
            hits.truncate(EACH)
        }
        out.push(Line::Head(name));
        out.extend(hits.into_iter().map(|h| Line::Hit(h.1.clone())))
    }
    if !words.is_empty() {
        let ask = Hit::new(Go::Ask, "send", typed.trim()).says("ask it in a new chat");
        out.push(Line::Head("or"));
        out.push(Line::Hit(ask))
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thing(group: &'static str, title: &str, words: &str, first: bool) -> Thing {
        Thing {
            group,
            words: words.into(),
            first,
            hit: Hit::new(Go::Slash("x"), "x", title),
        }
    }
    fn all() -> Vec<Thing> {
        vec![
            thing("chats", "Why the model is slow", "", true),
            thing("chats", "A plan for the parser", "", false),
            thing("do", "pick a model", "модель", true),
            thing("do", "one more chat beside", "split", false),
            thing("models", "Claude Opus 5.6", "xvii/claude-opus-5-6", false),
            Thing {
                hit: Hit::new(Go::Setting("models", None), "x", "models"),
                ..thing("settings", "", "llm", false)
            },
        ]
    }
    fn titles(typed: &str) -> Vec<String> {
        lines(&all(), typed)
            .into_iter()
            .map(|l| match l {
                Line::Head(h) => format!("# {h}"),
                Line::Hit(h) => h.title,
            })
            .collect()
    }
    #[test]
    fn without_words_it_is_what_is_wanted_most() {
        assert_eq!(
            titles(" "),
            ["# chats", "Why the model is slow", "# do", "pick a model"]
        );
    }
    #[test]
    fn the_start_of_a_name_wins_and_the_words_can_always_be_asked() {
        let t = titles("model");
        // what is to be done comes before what is to be set
        assert_eq!(t[..2], ["# do", "pick a model"]);
        assert!(t.contains(&"models".into()));
        assert_eq!(t[t.len() - 2..], ["# or", "model"]);
        // every word has to be there, in any order
        assert_eq!(titles("slow why")[1], "Why the model is slow");
        assert_eq!(titles("slow zebra"), ["# or", "slow zebra"]);
        // another language, and letters that were left out
        assert_eq!(titles("МОДЕЛЬ")[1], "pick a model");
        assert_eq!(titles("opus 5.6")[1], "Claude Opus 5.6");
        assert_eq!(titles("prsr")[1], "A plan for the parser");
    }
    #[test]
    fn what_can_not_be_done_is_not_the_first() {
        let mut all = all();
        all[2].hit.off = "no";
        let l = lines(&all, "model");
        assert!(!matches!(&l[1], Line::Hit(h) if h.title == "pick a model"));
    }
}
