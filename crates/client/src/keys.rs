//! Every shortcut of the window by its name, and which keys it has now.
//!
//! Keys are written like `main-shift-t`: `main` is the key of the shortcuts, cmd on a Mac and ctrl elsewhere. The order
//! of the words is always the same, so two that are equal are equal letter for letter.
use std::collections::{BTreeMap, HashMap};

/// Something that can be done with a key.
#[derive(Debug, PartialEq)]
pub struct Action {
    pub id: &'static str,
    pub title: &'static str,
    pub group: &'static str,
    pub icon: &'static str,
    keys: &'static str,
    mac: Option<&'static str>,
    /// other words that it is looked for with
    pub words: &'static str,
}
const fn on(
    group: &'static str,
    id: &'static str,
    icon: &'static str,
    keys: &'static str,
    title: &'static str,
    words: &'static str,
) -> Action {
    Action {
        id,
        title,
        group,
        icon,
        keys,
        mac: None,
        words,
    }
}
impl Action {
    const fn mac(mut self, keys: &'static str) -> Self {
        self.mac = Some(keys);
        self
    }
    /// What it has when nobody has changed anything.
    pub fn first(&self, mac: bool) -> &'static str {
        if mac {
            self.mac.unwrap_or(self.keys)
        } else {
            self.keys
        }
    }
    /// It is for nine digits or for four arrows, and only the keys before them can be others.
    pub fn many(&self) -> Option<&'static str> {
        [DIGIT, ARROW].into_iter().find(|f| self.keys.ends_with(f))
    }
    /// It goes on for as long as the key is held.
    pub fn walks(&self) -> bool {
        matches!(self.id, "go" | "carry" | "next" | "before")
    }
}
/// `main-digit` is any of `main-1` to `main-9`, `alt-arrow` any of `alt-left` and its like.
pub const DIGIT: &str = "digit";
pub const ARROW: &str = "arrow";

#[rustfmt::skip]
pub static ALL: &[Action] = &[
    on("chats", "new", "plus", "main-n", "a new chat", "fresh clear новый чат"),
    on("chats", "beside", "layout-columns", "main-t main-shift-n", "one more chat beside", "split column tab второй чат рядом"),
    on("chats", "below", "layout-rows", "main-shift-d", "one more chat under it", "split row снизу под"),
    on("chats", "close", "x", "main-w", "close this one", "закрыть"),
    on("chats", "back", "arrow-back-up", "main-shift-t", "bring the last closed one back", "reopen restore вернуть закрытый"),
    on("chats", "number", "apps", "main-digit", "go to one by its number", "jump перейти номер"),
    on("chats", "next", "chevron-right", "ctrl-tab", "the next one", "следующий"),
    on("chats", "before", "chevron-left", "ctrl-shift-tab", "the one before", "предыдущий"),
    on("chats", "go", "maximize", "alt-arrow", "the one on that side", "focus сторона").mac("main-alt-arrow"),
    on("chats", "carry", "layout-columns", "alt-shift-arrow", "carry it to that side", "move swap перенести").mac("main-alt-shift-arrow"),
    on("chats", "zoom", "maximize", "main-shift-enter", "all of the room for it, and back", "fullscreen развернуть"),

    on("writing", "write", "pencil", "main-l", "into the field to write in", "focus composer input писать поле ввода"),
    on("writing", "model", "sparkles", "main-shift-m", "pick a model", "модель"),
    on("writing", "several", "columns", "main-shift-a", "ask several models at once", "race compare versus best answer несколько моделей сравнить"),
    on("writing", "effort", "bulb", "main-shift-e", "how hard it thinks", "reasoning effort усилие думает"),
    on("writing", "free", "flame", "main-shift-f", "free mode, and back", "yolo skip permissions свободный режим"),
    on("writing", "speak", "microphone", "alt-v", "speak, and again to write it down", "dictate voice голос диктовка"),
    on("writing", "talk", "headphones", "alt-shift-v", "talk without hands, it answers aloud", "voice conversation hands free call разговор без рук голосом звонок"),

    on("answers", "allow", "check", "main-enter", "allow what it asks for", "approve yes разрешить"),
    on("answers", "deny", "x", "main-backspace", "deny it", "refuse no отклонить запретить"),
    on("answers", "stop", "player-stop", "main-.", "stop the answer", "cancel стоп остановить"),
    on("answers", "retry", "refresh", "main-shift-r", "write the last answer anew", "regenerate заново"),
    on("answers", "read", "volume", "alt-r", "read the last answer aloud, and be silent", "speak listen voice tts озвучить вслух читать голосом"),

    on("window", "tiles", "apps", "main-o main-shift-o", "all chats at once", "overview mission control tiles обзор плитки все чаты"),
    on("window", "usage", "gauge", "main-u main-shift-u", "what was used: tokens, money, days", "usage cost spending statistics расходы статистика токены деньги лимит"),
    on("window", "git", "git-branch", "main-g", "what has changed: lines, notes, commit, push", "git diff changes review branch merge request изменения дифф коммит ветка пуш ревью"),
    on("window", "film", "movie", "main-shift-h", "how it was made, step by step", "film replay history timeline rewind плёнка фильм история перемотать откатить ползунок"),
    on("window", "small", "message", "", "the small window over everything", "quick question spotlight launcher anywhere global hotkey маленькое окно быстрый вопрос поверх всего спотлайт").mac("alt-space"),
    on("window", "list", "layout-sidebar", "main-b", "the list of chats", "sidebar список"),
    on("window", "palette", "wand", "main-p main-shift-p", "find anything and do it", "command palette commands палитра команды всё"),
    on("window", "find", "search", "main-k", "find a chat", "search поиск чат"),
    on("window", "seek", "search", "main-f", "find words in this chat", "search in page поиск в чате слова"),
    on("window", "side", "note", "main-shift-b", "the panel on the side", "right panel панель справа"),
    on("window", "terminal", "terminal-2", "main-j ctrl-`", "into a terminal, and back to the chat", "shell терминал"),
    on("window", "screen", "devices", "main-i", "a page, a phone or a program beside the chat", "browser simulator preview screen iphone android localhost dev server браузер симулятор экран превью айфон"),
    on("window", "diff", "history", "main-shift-g", "what was changed", "changes правки изменения"),
    on("window", "settings", "settings", "main-,", "settings", "preferences настройки"),
    on("window", "help", "info-circle", "main-/", "every command and key", "shortcuts справка клавиши"),
];
pub fn named(id: &str) -> Option<&'static Action> {
    ALL.iter().find(|a| a.id == id)
}

/// A key with what is held beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    /// cmd, or the key with the logo
    pub logo: bool,
}
/// The one way to write it down.
pub fn chord(key: &str, h: Held, mac: bool) -> String {
    let (main, other, name) = if mac {
        (h.logo, h.control, "ctrl-")
    } else {
        (h.control, h.logo, "super-")
    };
    // the three keys with ctrl that are the same on both: cmd and tab belong to the system there
    let plain = !mac && h.control && matches!(key, "tab" | "`");
    let mut out = String::new();
    for (on, name) in [
        (main && !plain, "main-"),
        (other, name),
        (plain, "ctrl-"),
        (h.alt, "alt-"),
        (h.shift, "shift-"),
    ] {
        if on {
            out += name
        }
    }
    out + key
}
fn family(key: &str) -> Option<&'static str> {
    match key {
        "left" | "right" | "up" | "down" => Some(ARROW),
        k if k.len() == 1 && (b'1'..=b'9').contains(&k.as_bytes()[0]) => Some(DIGIT),
        _ => None,
    }
}
/// What is held, and the key. The key itself can be a minus.
fn split(chord: &str) -> (&str, &str) {
    let last = chord.char_indices().next_back().map_or(0, |c| c.0);
    chord.split_at(chord[..last].rfind('-').map_or(0, |i| i + 1))
}
/// The same for all nine digits or all four arrows.
pub fn wide(chord: &str) -> Option<String> {
    let (held, key) = split(chord);
    family(key).map(|f| format!("{held}{f}"))
}
/// Its keys one by one, for caps: `main`, `shift`, `t`.
pub fn caps(chord: &str) -> Vec<&str> {
    let (held, key) = split(chord);
    held.split_terminator('-').chain([key]).collect()
}
/// What a cap has written on it.
pub fn cap(name: &str, mac: bool) -> &str {
    match name {
        "main" if mac => "⌘",
        "ctrl" if mac => "⌃",
        "alt" if mac => "⌥",
        "shift" if mac => "⇧",
        "main" => "ctrl",
        "enter" => "↵",
        "backspace" => "⌫",
        "escape" => "esc",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        DIGIT => "1 … 9",
        ARROW => "← → ↑ ↓",
        n => n,
    }
}
/// In one line, for a hint: `ctrl shift t`, and `⇧⌘T` on a Mac.
pub fn said(chord: &str, mac: bool) -> String {
    let all = caps(chord);
    if !mac {
        return all
            .iter()
            .map(|c| cap(c, mac))
            .collect::<Vec<_>>()
            .join(" ");
    }
    // the order that is usual there
    let mut out: String = ["ctrl", "alt", "shift", "main"]
        .iter()
        .filter(|m| all[..all.len() - 1].contains(m))
        .map(|m| cap(m, mac))
        .collect();
    out += &cap(all[all.len() - 1], mac).to_uppercase();
    out
}
/// Why nothing can have these keys.
pub fn refused(chord: &str) -> Option<&'static str> {
    let (held, key) = split(chord);
    match (held, key) {
        ("main-", "a" | "c" | "x" | "v" | "z" | "y") | ("main-shift-", "z" | "c" | "v") => {
            Some("the text needs these keys")
        }
        ("main-", "q" | "h" | "m") | ("main-alt-", "h") if cfg!(target_os = "macos") => {
            Some("these belong to the system")
        }
        ("main-" | "main-shift-", "left" | "right" | "up" | "down" | "home" | "end" | ARROW) => {
            Some("the text needs these keys")
        }
        ("" | "shift-", k) if k.len() > 1 && k.starts_with('f') && k[1..].parse::<u8>().is_ok() => {
            None
        }
        ("" | "shift-", _) => Some("hold ctrl or alt with it"),
        _ => None,
    }
}

/// Which keys do what now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys {
    mac: bool,
    /// what the user has changed: several are divided by a space, and nothing is no key
    own: BTreeMap<String, String>,
    by: HashMap<String, String>,
}
impl Keys {
    pub fn new(own: &BTreeMap<String, String>, mac: bool) -> Self {
        let mut all = Self {
            mac,
            own: own.clone(),
            by: HashMap::new(),
        };
        // what was chosen counts more than what was there
        for (id, keys) in own {
            for k in keys.split_whitespace() {
                all.by.insert(k.into(), id.clone());
            }
        }
        for a in ALL.iter().filter(|a| !own.contains_key(a.id)) {
            for k in a.first(mac).split_whitespace() {
                all.by.entry(k.into()).or_insert(a.id.into());
            }
        }
        all
    }
    pub fn mac(&self) -> bool {
        self.mac
    }
    /// What these keys do.
    pub fn find(&self, chord: &str) -> Option<&str> {
        let found = self.by.get(chord);
        let found = found.or_else(|| self.by.get(&wide(chord)?));
        found.map(String::as_str)
    }
    /// The keys it has, the first is the one to show.
    pub fn of(&self, id: &str) -> Vec<&str> {
        let all = match self.own.get(id) {
            Some(own) => own.as_str(),
            None => named(id).map_or("", |a| a.first(self.mac)),
        };
        all.split_whitespace()
            .filter(|k| self.by.get(*k).is_some_and(|i| i == id))
            .collect()
    }
    /// The same in one line, empty when it has none.
    pub fn hint(&self, id: &str) -> String {
        self.of(id)
            .first()
            .map(|k| said(k, self.mac))
            .unwrap_or_default()
    }
    /// It is not as it was in the beginning.
    pub fn changed(&self, id: &str) -> bool {
        self.own.contains_key(id)
    }
    /// What has to be kept when these keys get a new meaning. Whoever had them loses them.
    pub fn give(&self, id: &str, chord: &str) -> BTreeMap<String, String> {
        let mut own = self.own.clone();
        if let Some(had) = self.find(chord).filter(|had| *had != id).map(str::to_owned) {
            let left: Vec<_> = self.of(&had).into_iter().filter(|k| *k != chord).collect();
            own.insert(had, left.join(" "));
        }
        let same = named(id).is_some_and(|a| a.first(self.mac) == chord);
        if same {
            own.remove(id);
        } else {
            own.insert(id.into(), chord.into());
        }
        own
    }
    /// The first ones again, where nobody else has taken them.
    pub fn reset(&self, id: &str) -> BTreeMap<String, String> {
        let mut own = self.own.clone();
        own.remove(id);
        let mac = self.mac;
        let first = named(id).map_or("", |a| a.first(mac));
        let first: Vec<_> = first.split_whitespace().collect();
        let taken = |k: &&str| {
            own.iter()
                .any(|(_, keys)| keys.split_whitespace().any(|o| o == *k))
        };
        if first.iter().any(taken) {
            let free: Vec<_> = first.iter().filter(|k| !taken(k)).copied().collect();
            own.insert(id.into(), free.join(" "));
        }
        own
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Held = Held {
        control: true,
        alt: false,
        shift: false,
        logo: false,
    };
    fn plain(mac: bool) -> Keys {
        Keys::new(&BTreeMap::new(), mac)
    }
    #[test]
    fn the_first_keys_are_all_different_and_allowed() {
        for mac in [false, true] {
            let mut seen = HashMap::new();
            for a in ALL {
                for k in a.first(mac).split_whitespace() {
                    assert_eq!(seen.insert(k, a.id), None, "{k} is taken twice");
                    assert_eq!(refused(k), None, "{k}");
                }
                assert_eq!(plain(mac).of(a.id).join(" "), a.first(mac));
            }
        }
    }
    #[test]
    fn a_key_is_written_in_one_way() {
        let all = Held {
            control: true,
            alt: true,
            shift: true,
            logo: true,
        };
        assert_eq!(chord("t", CTRL, false), "main-t");
        assert_eq!(chord("t", CTRL, true), "ctrl-t");
        assert_eq!(chord("tab", CTRL, false), "ctrl-tab");
        assert_eq!(chord("t", all, false), "main-super-alt-shift-t");
        assert_eq!(chord("t", all, true), "main-ctrl-alt-shift-t");
        assert_eq!(caps("main--"), ["main", "-"]);
        // a key of a german or a russian keyboard, and nothing at all
        assert_eq!(caps("main-ü"), ["main", "ü"]);
        assert_eq!(
            (plain(false).find("ё"), plain(false).find("")),
            (None, None)
        );
        assert_eq!(caps("main-shift-enter"), ["main", "shift", "enter"]);
        assert_eq!(said("main-shift-t", true), "⇧⌘T");
        assert_eq!(said("main-shift-t", false), "ctrl shift t");
    }
    #[test]
    fn digits_and_arrows_stand_for_all_of_them() {
        let k = plain(false);
        assert_eq!(k.find("main-7"), Some("number"));
        assert_eq!(k.find("main-0"), None);
        assert_eq!(k.find("alt-left"), Some("go"));
        assert_eq!(plain(true).find("main-alt-shift-up"), Some("carry"));
        assert_eq!(k.find("main-t"), Some("beside"));
        assert_eq!(named("number").unwrap().many(), Some(DIGIT));
    }
    #[test]
    fn keys_go_from_one_to_another_and_back() {
        let k = plain(false);
        // the second key of the other stays
        let k = Keys::new(&k.give("model", "main-t"), false);
        assert_eq!(k.find("main-t"), Some("model"));
        assert_eq!(k.of("beside"), ["main-shift-n"]);
        assert!(k.changed("model") && k.changed("beside") && !k.changed("new"));
        assert_eq!(k.find("main-shift-m"), None);
        // it gets back only what is free
        let k = Keys::new(&k.reset("beside"), false);
        assert_eq!(k.of("beside"), ["main-shift-n"]);
        let k = Keys::new(&k.reset("model"), false);
        let k = Keys::new(&k.reset("beside"), false);
        assert_eq!(k, plain(false));
        // the first ones by hand are no change
        assert!(plain(false).give("new", "main-n").is_empty());
    }
    #[test]
    fn what_writes_is_no_shortcut() {
        for k in ["a", "shift-a", "enter", "main-v", "main-left"] {
            assert!(refused(k).is_some(), "{k}")
        }
        for k in ["f5", "shift-f12", "alt-a", "main-e", "main-shift-x"] {
            assert!(refused(k).is_none(), "{k}")
        }
    }
}
