//! The commands of the composer. Only what is typed there counts: never pasted code, answers or output.

#[derive(Debug, PartialEq)]
pub struct Slash {
    pub name: &'static str,
    pub also: &'static [&'static str],
    pub icon: &'static str,
    pub args: &'static str,
    pub about: &'static str,
    /// it asks the model
    pub paid: bool,
    /// it comes with its first letters only
    pub rare: bool,
}
const fn slash(name: &'static str, icon: &'static str, about: &'static str) -> Slash {
    Slash {
        name,
        also: &[],
        icon,
        args: "",
        about,
        paid: false,
        rare: false,
    }
}
impl Slash {
    const fn or(mut self, also: &'static [&'static str]) -> Self {
        self.also = also;
        self
    }
    const fn takes(mut self, args: &'static str) -> Self {
        self.args = args;
        self
    }
    const fn paid(mut self) -> Self {
        self.paid = true;
        self
    }
    const fn rare(mut self) -> Self {
        self.rare = true;
        self
    }
    fn names(&self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.name).chain(self.also.iter().copied())
    }
}
#[rustfmt::skip]
pub static ALL: &[Slash] = &[
    slash("help", "info-circle", "every command and key"),
    slash("new", "plus", "a new chat, this one stays saved").or(&["clear"]),
    slash("beside", "layout-columns", "one more chat next to this one"),
    slash("below", "layout-rows", "one more chat under this one").rare(),
    slash("terminal", "terminal-2", "a terminal of your own under this chat").or(&["shell"]),
    slash("screen", "devices", "a page, a phone or a program that the agent sees too").or(&["browser", "simulator", "preview"]).takes("[address]"),
    slash("zoom", "maximize", "all of the room for this chat, and back").rare(),
    slash("close", "x", "close this one, the chat stays saved"),
    slash("model", "sparkles", "pick a model"),
    slash("several", "columns", "one question to several models, and take the best answer").or(&["race", "compare"]),
    slash("effort", "bulb", "reasoning effort of this server and model").or(&["reasoning"]).takes("[value]"),
    slash("capabilities", "server", "what the server says of the model").rare(),
    slash("plan", "list-check", "plan mode on or off, nothing is run").takes("[exit]"),
    slash("free", "flame", "free mode on or off, nothing is asked"),
    slash("mode", "adjustments", "chat, ask, plan, agent, autonomous or free").takes("[name]"),
    slash("project", "folder", "the folder the file tools work in").rare(),
    slash("context", "gauge", "what the next request has, and the tokens used").or(&["usage", "inspect"]),
    slash("compact", "archive", "shorten the earlier part").takes("[what to keep]"),
    slash("retry", "refresh", "write the last answer anew").paid(),
    slash("resume", "player-play", "go on from where it stopped").paid().rare(),
    slash("pause", "player-pause", "stop at the next safe point").rare(),
    slash("stop", "player-stop", "cancel now").rare(),
    slash("read", "volume", "read the last answer aloud, or be silent").or(&["aloud", "listen"]),
    slash("talk", "headphones", "a talk without hands: you speak, it answers aloud").or(&["voice", "call"]),
    slash("find", "search", "find words in this chat, also in what was printed").or(&["search"]).takes("[words]"),
    slash("overview", "apps", "all chats at once: who works, who waits for you").or(&["tiles"]),
    slash("spent", "gauge", "what all answers have used: days, models, money").or(&["stats", "cost"]),
    slash("limits", "clock", "steps, minutes and tokens of a run").rare(),
    slash("git", "git-branch", "what has changed here, notes on it, commit and push"),
    slash("import", "download", "go on with a chat of Claude Code or Codex").or(&["bring"]),
    slash("diff", "history", "what was changed here, and take it back").or(&["undo"]),
    slash("film", "movie", "how it was made, step by step, and back to any of them").or(&["replay", "rewind"]),
    slash("fork", "route", "a second chat from the last answer"),
    slash("handoff", "share", "give the task to a new chat").rare(),
    slash("export", "download", "save the chat, keys are hidden").takes("[md|json] [output]").rare(),
    slash("timeline", "list-check", "jump to a moment of this chat").rare(),
    slash("permissions", "shield", "what may run without a question").or(&["tools"]).rare(),
    slash("instructions", "note", "rules of this project that go along").or(&["rules"]).rare(),
    slash("skills", "tools", "know-how the model can read when it needs it"),
    slash("memory", "database", "saved facts, and forget one").or(&["forget"]),
    slash("remember", "plus", "save a fact for later chats").takes("FACT").rare(),
    slash("profile", "user", "a named way to work").or(&["profiles"]).rare(),
    slash("commands", "bookmark", "questions you ask often, each by its name").or(&["prompts"]),
    slash("verify", "check", "run the checks of this project").or(&["checks"]),
    slash("hooks", "link", "own commands around a step").rare(),
    slash("schedule", "clock", "ask something by itself later").or(&["schedules"]).rare(),
    slash("servers", "plug-connected", "tools of local servers").or(&["mcp"]).rare(),
    slash("doctor", "heartbeat", "check servers, models and files").rare(),
];
pub fn named(name: &str) -> Option<&'static Slash> {
    ALL.iter().find(|c| c.names().any(|n| n == name))
}
/// The word after the slash while it is typed.
pub fn typing(text: &str) -> Option<String> {
    let word = text.strip_prefix('/')?;
    word.chars()
        .all(|c| c.is_alphanumeric() || "-_".contains(c))
        .then(|| word.to_lowercase())
}
/// The ones that fit. A bare slash shows those of every day.
pub fn rows(text: &str) -> Vec<&'static Slash> {
    let Some(word) = typing(text) else {
        return vec![];
    };
    let mut out: Vec<_> = ALL
        .iter()
        .filter(|c| {
            if word.is_empty() {
                return !c.rare;
            }
            c.names().any(|n| n.contains(&word)) || word.len() > 2 && c.about.contains(&word)
        })
        .collect();
    out.sort_by_key(|c| !word.is_empty() && !c.names().any(|n| n.starts_with(&word)));
    out
}
/// A finished line: the command and the rest. Nothing for ordinary words.
pub fn parsed(line: &str) -> Option<(&'static Slash, String)> {
    let line = line.trim_end().strip_prefix('/')?;
    if line.contains('\n') {
        return None;
    }
    let (word, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
    let command = named(&word.to_lowercase())?;
    let rest = rest.trim();
    (rest.is_empty() || !command.args.is_empty()).then(|| (command, rest.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bare_slash_shows_every_day() {
        assert!(rows("/").iter().all(|c| !c.rare));
        assert!(rows("/").len() > 10 && rows("").is_empty() && rows("/a b").is_empty());
    }
    #[test]
    fn the_start_of_a_name_wins() {
        assert_eq!(rows("/mo")[0].name, "model");
        assert_eq!(rows("/UNDO")[0].name, "diff");
        // "facts" is only said of it
        assert!(rows("/facts").iter().any(|c| c.name == "memory"));
        assert!(rows("/zzz").is_empty());
    }
    #[test]
    fn a_line_is_a_command_or_words() {
        let one = |t| parsed(t).map(|(c, r)| (c.name, r));
        assert_eq!(one("/clear"), Some(("new", "".into())));
        assert_eq!(one("/remember  a b "), Some(("remember", "a b".into())));
        assert_eq!(one("/new things"), None);
        assert_eq!(one("/etc/hosts"), None);
        assert_eq!(one("/plan\nmore"), None);
        assert_eq!(one("plan"), None);
    }
    #[test]
    fn no_name_is_there_twice() {
        let mut all: Vec<_> = ALL.iter().flat_map(Slash::names).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
