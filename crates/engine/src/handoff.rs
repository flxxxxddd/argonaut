//! A continuation for a new chat, written from stored messages without a model.
use crate::*;

fn short(text: &str, n: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= n {
        text.into()
    } else {
        format!("{} [...]", text.chars().take(n).collect::<String>())
    }
}
pub fn draft(chat: &V) -> String {
    let messages = list(&chat["messages"]);
    let users: Vec<_> = messages
        .iter()
        .filter(|m| m["role"] == "user" && chats::by_hand(m).is_none())
        .collect();
    let steps: Vec<_> = messages
        .iter()
        .flat_map(|m| list(&m["parts"]).iter().map(move |p| (s(&m["id"]), p)))
        .filter(|(_, p)| p["type"] == "tool")
        .collect();
    let mut out = String::new();
    let mut section = |title: &str, rows: Vec<String>| {
        if !rows.is_empty() {
            out += &format!("## {title}\n{}\n\n", rows.join("\n"))
        }
    };
    section(
        "Goal",
        users
            .first()
            .map(|m| format!("{} (message {})", short(s(&m["text"]), 3000), s(&m["id"])))
            .into_iter()
            .collect(),
    );
    section(
        "Later instructions, the newest last",
        users
            .iter()
            .skip(1)
            .rev()
            .take(8)
            .rev()
            .map(|m| format!("- {} (message {})", short(s(&m["text"]), 1200), s(&m["id"])))
            .collect(),
    );
    let by = |state: &str| -> Vec<String> {
        steps
            .iter()
            .filter(|(_, p)| p["state"] == state)
            .map(|(_, p)| format!("- `{}`", short(s(&p["command"]), 300)))
            .collect()
    };
    section(
        "Refused by the user: do not do this another way",
        by("refused"),
    );
    section("Stopped, the effect is unknown: look first", by("stopped"));
    let done = |ok: bool| -> Vec<String> {
        steps
            .iter()
            .filter(|(_, p)| p["state"] == "done" && (p["code"] == 0) == ok)
            .rev()
            .take(30)
            .map(|(id, p)| {
                format!(
                    "- `{}`: exit code {} (message {id})",
                    short(s(&p["command"]), 200),
                    p["code"]
                )
            })
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    };
    section(
        "Commands that ran to exit code 0. That alone proves no result",
        done(true),
    );
    section("Commands that failed", done(false));
    section(
        "Files that were attached, not included here",
        users
            .iter()
            .flat_map(|m| list(&m["files"]))
            .map(|f| format!("- {}", s(&f["name"])))
            .collect(),
    );
    section(
        "Last answer",
        messages
            .iter()
            .rev()
            .filter(|m| m["role"] == "assistant")
            .flat_map(|m| list(&m["parts"]).iter().rev())
            .find(|p| p["type"] == "text" && !s(&p["text"]).trim().is_empty())
            .map(|p| short(s(&p["text"]), 4000))
            .into_iter()
            .collect(),
    );
    section(
        "Next step",
        vec!["(write here what the new chat has to do)".into()],
    );
    out.trim_end().into()
}
