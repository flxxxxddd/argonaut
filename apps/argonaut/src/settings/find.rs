//! Every row of the settings by its name and by other words for it.
use argonaut_client::keys;

use super::PAGES;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub title: &'static str,
    pub page: usize,
    /// the page itself, and no row of it
    pub whole: bool,
}
/// The name of a row or a card, its page, and other words.
#[rustfmt::skip]
const ROWS: &[(&str, &str, &str)] = &[
    ("servers", "models", "provider openai anthropic api key token серверы провайдер ключ"),
    ("add a server", "models", "provider api key добавить сервер"),
    ("short names", "models", "aliases fast smart псевдонимы короткие имена"),
    ("models", "models", "fetch refresh list обновить список моделей"),
    ("tab turns plan mode on", "agent", "plan план"),
    ("a long chat", "agent", "compact context shorten сжатие контекст"),
    ("say when an answer is ready", "agent", "notify notifications уведомления"),
    ("stay behind a fence", "agent", "sandbox bubblewrap песочница безопасность"),
    ("may use the network", "agent", "sandbox internet сеть интернет"),
    ("one more folder", "agent", "sandbox folder папка"),
    ("steps", "agent", "limit лимит шаги"),
    ("minutes", "agent", "limit time лимит время"),
    ("tokens", "agent", "limit лимит токены"),
    ("every chat", "agent", "effort reasoning thinking усилие размышления"),
    ("look things up", "agent", "web search internet поиск интернет"),
    ("own searxng", "agent", "web search поиск"),
    ("look into parts side by side", "agent", "helpers workers subagents помощники"),
    ("at once", "agent", "parallel helpers помощники"),
    ("may edit a copy of the project", "agent", "worktree isolate helpers копия"),
    ("their models and tokens", "agent", "helpers workers share помощники модели"),
    ("sees and uses screens", "screens", "browser simulator preview браузер симулятор экран"),
    ("looks at its work", "screens", "verify check eyes проверяет сам глазами"),
    ("pages open in", "screens", "browser chrome helium brave edge chromium obscura cdp браузер"),
    ("android", "screens", "phone emulator adb андроид телефон эмулятор"),
    ("a hidden screen for them", "screens", "xvfb desktop programs программы рабочий стол"),
    ("history", "chats", "delete wipe история удалить"),
    ("chats of other agents", "chats", "import claude code codex импорт перенести чаты клод кодекс"),
    ("copies for undo", "chats", "checkpoints копии откат"),
    ("space for them, MB", "chats", "checkpoints size disk место"),
    ("the same chats on my computers", "chats", "sync link mac laptop синхронизация мак ноутбук"),
    ("one more computer", "chats", "sync code link код устройство"),
    ("facts for every chat", "memory", "remember memory память запомнить факты"),
    ("ways to work", "memory", "profiles профили"),
    ("skills, the model reads one when it needs it", "memory", "know-how навыки"),
    ("your commands", "commands", "prompts templates slash шаблоны команды промпты"),
    ("asked by itself", "automation", "schedule cron расписание по времени"),
    ("tool servers", "automation", "mcp инструменты"),
    ("own commands around a step", "automation", "hooks хуки свои команды"),
    ("panels", "appearance", "glass transparent стекло прозрачность"),
    ("mode", "appearance", "dark light theme темная светлая тема"),
    ("accent", "appearance", "color цвет"),
    ("size of everything", "appearance", "zoom scale font масштаб шрифт размер"),
    ("animations", "appearance", "motion reduce анимации"),
    ("speed", "appearance", "motion animations скорость анимаций"),
    ("the list stands beside", "window", "sidebar chats список чатов"),
    ("no notices", "window", "quiet silent notifications тихо уведомления"),
    ("language you speak", "window", "dictation voice whisper диктовка голос язык"),
    ("version", "window", "update new release обновление версия"),
    ("goes on without the window", "window", "service daemon background systemd служба фон"),
    ("speech model", "window", "dictation voice whisper диктовка голос микрофон"),
    ("the voice", "window", "read aloud speak tts supertonic озвучка читать вслух голос"),
    ("who reads", "window", "voice man woman голос женский мужской"),
    ("how fast", "window", "voice speed pace скорость голоса речи"),
    ("every answer", "window", "read aloud by itself speak озвучивать ответы вслух"),
];
const MOST: usize = 11;

/// Everything there is for the palette: the name, its page, the row when it is one, and other words.
pub fn all() -> Vec<(&'static str, &'static str, Option<&'static str>, String)> {
    let pages = PAGES
        .iter()
        .map(|p| (p.name, p.name, None, format!("{} {}", p.about, p.words)));
    let rows = ROWS
        .iter()
        .filter(|r| r.0 != r.1)
        .map(|r| (r.0, r.1, Some(r.0), r.2.to_owned()));
    pages.chain(rows).collect()
}

pub fn hits(words: &str) -> Vec<Hit> {
    let words = words.trim().to_lowercase();
    if words.is_empty() {
        return vec![];
    }
    let pages = PAGES
        .iter()
        .enumerate()
        .filter(|(_, p)| format!("{} {} {}", p.name, p.about, p.words).contains(&words))
        .map(|(page, p)| Hit {
            title: p.name,
            page,
            whole: true,
        });
    let rows = ROWS
        .iter()
        .filter(|r| format!("{} {}", r.0.to_lowercase(), r.2).contains(&words))
        .map(|r| Hit {
            title: r.0,
            page: super::place(r.1),
            whole: false,
        });
    let keys = keys::ALL
        .iter()
        .filter(|a| format!("{} {}", a.title, a.words).contains(&words))
        .map(|a| Hit {
            title: a.title,
            page: super::place("shortcuts"),
            whole: false,
        });
    pages.chain(rows).chain(keys).take(MOST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_found_by_other_words() {
        let one = |w: &str| hits(w).first().map(|h| h.title);
        assert_eq!(one("sandbox"), Some("stay behind a fence"));
        assert_eq!(one("ШРИФТ"), Some("size of everything"));
        assert_eq!(one("models"), Some("models"));
        assert_eq!(
            one("вернуть закрытый"),
            Some("bring the last closed one back")
        );
        assert!(hits("  ").is_empty() && hits("nothing like it").is_empty());
        assert!(hits("a").len() == MOST);
    }
    /// A row that has got another name would not light up any more.
    #[test]
    fn every_row_is_on_its_page() {
        let pages = [
            (
                "models",
                [include_str!("models.rs"), include_str!("server.rs")].concat(),
            ),
            ("agent", include_str!("agent.rs").into()),
            (
                "chats",
                [include_str!("chats.rs"), include_str!("link.rs")].concat(),
            ),
            (
                "memory",
                [
                    include_str!("../side/lore.rs"),
                    include_str!("../side/profiles.rs"),
                ]
                .concat(),
            ),
            (
                "automation",
                [
                    include_str!("schedules.rs"),
                    include_str!("servers.rs"),
                    include_str!("hooks.rs"),
                ]
                .concat(),
            ),
            ("commands", include_str!("recipes.rs").into()),
            ("screens", include_str!("screens.rs").into()),
            ("appearance", include_str!("appearance.rs").into()),
            ("window", include_str!("window.rs").into()),
        ];
        for (title, page, _) in ROWS {
            let text = &pages.iter().find(|p| p.0 == *page).expect("a page").1;
            assert!(
                text.contains(&format!("\"{title}\"")),
                "{title} is not on {page}"
            );
        }
    }
}
