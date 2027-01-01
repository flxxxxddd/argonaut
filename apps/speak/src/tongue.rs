//! Which language a text is in. The voice has to know it, and one sentence is often too short to tell, so what was read
//! before it counts as well.
use whatlang::{Detector, Lang};

/// Those that are written in latin letters, as the voice and as the one who finds out call them.
#[rustfmt::skip]
const LATIN: [(&str, Lang); 21] = [
    ("en", Lang::Eng), ("cs", Lang::Ces), ("da", Lang::Dan), ("de", Lang::Deu), ("es", Lang::Spa), ("et", Lang::Est),
    ("fi", Lang::Fin), ("fr", Lang::Fra), ("hr", Lang::Hrv), ("hu", Lang::Hun), ("id", Lang::Ind), ("it", Lang::Ita),
    ("lt", Lang::Lit), ("lv", Lang::Lav), ("nl", Lang::Nld), ("pl", Lang::Pol), ("pt", Lang::Por), ("ro", Lang::Ron),
    ("sk", Lang::Slk), ("sl", Lang::Slv), ("sv", Lang::Swe),
];
const MORE: [(&str, Lang); 2] = [("tr", Lang::Tur), ("vi", Lang::Vie)];
const CYRILLIC: [(&str, Lang); 3] = [("ru", Lang::Rus), ("uk", Lang::Ukr), ("bg", Lang::Bul)];
/// So much of what was before is looked at, in letters.
const MEMORY: usize = 600;

#[derive(Default)]
pub struct Tongues {
    /// what the user speaks
    pub own: String,
    latin: String,
    cyrillic: String,
    /// the last one was written in cyrillic letters
    among: bool,
}
fn keep(memory: &mut String, text: &str) {
    memory.push(' ');
    memory.push_str(text);
    let more = memory.chars().count().saturating_sub(MEMORY);
    if more > 0 {
        *memory = memory.chars().skip(more).collect()
    }
}
impl Tongues {
    /// The language of this text, or nothing when the voice does not speak it.
    pub fn of(&mut self, text: &str) -> Option<&'static str> {
        let count = |is: fn(char) -> bool| text.chars().filter(|c| is(*c)).count();
        let has = |from: char, to: char| text.chars().filter(|c| (from..=to).contains(c)).count();
        let latin = count(|c| {
            c.is_ascii_alphabetic()
                || ('\u{c0}'..='\u{24f}').contains(&c)
                || ('\u{1e00}'..='\u{1eff}').contains(&c)
        });
        let cyrillic = has('\u{400}', '\u{52f}');
        let kana = has('\u{3040}', '\u{30ff}');
        let chinese = has('\u{4e00}', '\u{9fff}');
        // letters that only one of them has. A few words of english are in nearly all of them
        for (n, lang) in [
            (kana, "ja"),
            (has('\u{ac00}', '\u{d7af}'), "ko"),
            (has('\u{370}', '\u{3ff}'), "el"),
            (has('\u{600}', '\u{6ff}'), "ar"),
            (has('\u{900}', '\u{97f}'), "hi"),
        ] {
            if n > 2 && n * 4 > latin {
                return Some(lang);
            }
        }
        if chinese > 0 && chinese * 2 > latin {
            return (self.own == "ja").then_some("ja");
        }
        // names of code are in latin letters in every russian sentence
        if cyrillic > 0 && cyrillic * 5 >= latin {
            keep(&mut self.cyrillic, text);
            self.among = true;
            return Some(self.slavic());
        }
        // a name that stands for itself, in a list or a table of a russian text
        let bare = !text.trim_end().ends_with(['.', '!', '?']);
        if self.among && bare && text.split_whitespace().count() <= 4 {
            return Some(self.slavic());
        }
        self.among = false;
        keep(&mut self.latin, text);
        Some(self.roman())
    }
    fn slavic(&self) -> &'static str {
        let t = self.cyrillic.to_lowercase();
        let any = |of: &str| t.contains(|c| of.contains(c));
        match () {
            _ if any("іїєґ") && !any("ыэё") => "uk",
            _ if any("ыэё") => "ru",
            _ => guess(&t, &CYRILLIC, &[])
                .or_else(|| CYRILLIC.iter().map(|l| l.0).find(|l| *l == self.own))
                .unwrap_or("ru"),
        }
    }
    fn roman(&self) -> &'static str {
        let own = LATIN.iter().chain(&MORE).map(|l| l.0);
        guess(&self.latin, &LATIN, &MORE)
            .or_else(|| own.into_iter().find(|l| *l == self.own))
            .unwrap_or("en")
    }
}
/// One of these languages, when that is sure.
fn guess(
    text: &str,
    of: &[(&'static str, Lang)],
    more: &[(&'static str, Lang)],
) -> Option<&'static str> {
    if text.chars().filter(|c| c.is_alphabetic()).count() < 24 {
        return None;
    }
    let all = of.iter().chain(more);
    let found = Detector::with_allowlist(all.clone().map(|l| l.1).collect()).detect(text)?;
    let sure = found.is_reliable();
    all.into_iter()
        .find(|l| sure && l.1 == found.lang())
        .map(|l| l.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn one(text: &str) -> Option<&'static str> {
        Tongues::default().of(text)
    }
    #[test]
    fn a_sentence_has_a_language() {
        assert_eq!(one("Я поправил загрузку настроек."), Some("ru"));
        assert_eq!(
            one("Запусти cargo test --workspace --all-features"),
            Some("ru")
        );
        assert_eq!(
            one("Я виправив налаштування, тепер усе працює."),
            Some("uk")
        );
        assert_eq!(one("I fixed how the settings are loaded."), Some("en"));
        assert_eq!(one("Done."), Some("en"));
        assert_eq!(
            one("Ich habe die Einstellungen repariert, jetzt werden sie nur einmal gelesen."),
            Some("de")
        );
        assert_eq!(one("設定ファイルを修正しました。"), Some("ja"));
        assert_eq!(one("설정을 수정했습니다."), Some("ko"));
        assert_eq!(one("我修复了设置。"), None);
    }
    #[test]
    fn what_was_before_it_counts() {
        let mut t = Tongues::default();
        t.of("Ich habe die Einstellungen repariert, jetzt werden sie nur einmal gelesen.");
        assert_eq!(t.of("Gut."), Some("de"));
        // and the language of the user, when nothing else is known
        let mut t = Tongues {
            own: "fr".into(),
            ..Default::default()
        };
        assert_eq!(t.of("Oui."), Some("fr"));
        assert_eq!(t.of("Готово."), Some("ru"));
        assert_eq!(t.of("1. SQLite"), Some("ru"));
        assert_eq!(t.of("Oui."), Some("fr"));
        assert_eq!(t.of("2. SQLite"), Some("fr"));
    }
}
