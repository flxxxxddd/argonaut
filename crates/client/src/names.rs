//! Models by the names people know. For the eyes only: what is sent keeps its own names.
use argonaut_protocol::{Config, Text};

fn number(t: &str, most: usize) -> bool {
    !t.is_empty() && t.len() <= most && t.bytes().all(|b| b.is_ascii_digit())
}
/// `claude-opus-4-5-20251101` is Claude Opus 4.5 · 2025.11.01
pub fn pretty(raw: &str) -> String {
    let name = raw.rsplit('/').next().unwrap_or_default().trim();
    let mut bits: Vec<String> = name.split('-').map(Into::into).collect();
    // a day at the end
    let mut day = None;
    let year = |t: &str| t.len() == 4 && t.starts_with("20") && number(t, 4);
    let n = bits.len();
    if n > 1 && bits[n - 1].len() == 8 && number(&bits[n - 1], 8) && year(&bits[n - 1][..4]) {
        let d = bits.pop().unwrap();
        day = Some(format!("{}.{}.{}", &d[..4], &d[4..6], &d[6..]))
    } else if n > 3
        && year(&bits[n - 3])
        && bits[n - 2..].iter().all(|b| b.len() == 2 && number(b, 2))
    {
        day = Some(bits.split_off(n - 3).join("."))
    }
    // two small numbers are a version
    let mut i = 0;
    while i + 1 < bits.len() {
        let tail = bits[i].rsplit([' ', '_']).next().unwrap_or_default();
        if number(tail, 2) && number(&bits[i + 1], 2) {
            let next = bits.remove(i + 1);
            bits[i] = format!("{}.{next}", bits[i])
        }
        i += 1
    }
    let mut out: Vec<String> = bits
        .iter()
        .flat_map(|b| b.split(|c: char| c == '_' || c.is_whitespace()))
        .filter(|w| !w.is_empty())
        .map(word)
        .collect();
    if let Some(day) = day {
        out.push(format!("· {day}"))
    }
    out.join(" ")
}
fn word(t: &str) -> String {
    let k = t.to_lowercase();
    let known = [
        "GPT", "ChatGPT", "OpenAI", "DeepSeek", "MiniMax", "GLM", "AI", "OSS", "VL", "XL", "TTS",
        "API", "xAI", "SDXL", "FLUX",
    ];
    if let Some(w) = known.iter().find(|w| w.to_lowercase() == k) {
        return (*w).into();
    }
    if k.strip_prefix('o')
        .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    {
        return k;
    }
    // 70b, 1.5k: how large it is
    if let Some(n) = k.strip_suffix(['b', 'k'])
        && !n.is_empty()
        && n.split('.').count() <= 2
        && n.split('.').all(|p| number(p, 9))
    {
        return k.to_uppercase();
    }
    let mut c = t.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
/// Whether a word starts with one of these.
fn starts(id: &str, with: &[&str]) -> bool {
    with.iter().any(|w| {
        id.match_indices(w).any(|(i, _)| {
            !id[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
    })
}
/// The icon of who has made it.
pub fn brand(raw: &str) -> &'static str {
    let id = raw.to_lowercase();
    // o3, o4-mini
    let o = id
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(|w| w.len() == 2 && w.starts_with('o') && w.ends_with(|c: char| c.is_ascii_digit()));
    for (icon, names) in [
        ("model-claude", &["claude", "anthropic"][..]),
        ("model-kimi", &["kimi", "moonshot"]),
        (
            "model-openai",
            &[
                "gpt", "chatgpt", "openai", "codex", "dall-e", "sora", "whisper",
            ],
        ),
        ("model-gemini", &["gemini", "gemma", "imagen", "veo"]),
        ("model-grok", &["grok", "xai"]),
        (
            "model-mistral",
            &["mistral", "mixtral", "codestral", "pixtral", "devstral"],
        ),
        ("model-qwen", &["qwen"]),
        ("model-glm", &["glm"]),
        ("model-minimax", &["minimax"]),
    ] {
        if starts(&id, names) || icon == "model-openai" && o {
            return icon;
        }
    }
    "sparkles"
}
/// Servers do not say which models draw. The names do.
fn draws(id: &str) -> bool {
    let id = id.to_lowercase();
    [
        "image",
        "dalle",
        "dall-e",
        "flux",
        "stable-diffusion",
        "stablediffusion",
        "sdxl",
        "sd3",
        "sd-3",
        "kandinsky",
        "recraft",
        "seedream",
        "ideogram",
        "midjourney",
        "banana",
        "hidream",
    ]
    .iter()
    .any(|w| id.contains(w))
}

pub fn model(cfg: &Config, model: &str) -> String {
    let Some((server, id)) = model.split_once('/') else {
        return String::new();
    };
    let named = cfg
        .server(server)
        .and_then(|p| p.models.iter().find(|m| &*m.id == id))
        .map(|m| &*m.name)
        .filter(|n| !n.is_empty());
    pretty(named.unwrap_or(id))
}
/// An alias goes by its own name.
pub fn label(cfg: &Config, model_: &str) -> String {
    let name = if model_.starts_with("alias:") {
        cfg.alias(model_)
            .map(|a| a.name.to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or("alias".into())
    } else {
        model(cfg, model_)
    };
    if name.is_empty() {
        "no model".into()
    } else {
        name
    }
}

/// A line of the list of models.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Head(Text),
    Model(Box<Shown>),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// `alias:ID` or `SERVER/MODEL`
    pub model: Text,
    pub id: Text,
    pub name: String,
    pub icon: &'static str,
    pub detail: String,
    pub alias: bool,
    pub own: bool,
    pub star: bool,
}
/// What a list of models should have in it.
#[derive(Clone, Debug, Default)]
pub struct Want<'a> {
    pub words: &'a str,
    pub aliases: bool,
    /// one server only
    pub only: Option<&'a str>,
    /// those that draw
    pub images: bool,
}
/// Names of your own first, then the ones with a star, then the rest by server.
pub fn rows(cfg: &Config, want: &Want) -> Vec<Row> {
    let words: Vec<_> = want
        .words
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let hit = |t: &[&str]| {
        let all = t.join(" ").to_lowercase();
        words.iter().all(|w| all.contains(w))
    };
    let many = cfg.providers.len() > 1 && want.only.is_none();
    let mut out = vec![];
    let mut group = |head: &str, list: Vec<Shown>| {
        if !list.is_empty() {
            out.push(Row::Head(head.into()));
            out.extend(list.into_iter().map(|m| Row::Model(Box::new(m))))
        }
    };
    if want.aliases {
        group(
            "aliases",
            cfg.aliases
                .iter()
                .filter(|a| !a.model.is_empty() && !a.name.is_empty())
                .map(|a| (a, model(cfg, &a.model)))
                .filter(|(a, name)| hit(&[&a.name, &a.model, name]))
                .map(|(a, name)| Shown {
                    model: format!("alias:{}", a.id).into(),
                    name: a.name.to_string(),
                    icon: brand(&a.model),
                    detail: name,
                    alias: true,
                    ..Default::default()
                })
                .collect(),
        )
    }
    let mut all = vec![];
    for p in &cfg.providers {
        if want.only.is_some_and(|o| o != &*p.id) {
            continue;
        }
        let mine: Vec<_> = p
            .models
            .iter()
            .map(|m| {
                let said = if m.name.is_empty() { &m.id } else { &m.name };
                let name = pretty(said);
                let own = pretty(&m.id);
                let mut detail = vec![];
                if !m.name.is_empty() && name != own {
                    detail.push(own)
                }
                if many {
                    detail.push(p.name.to_string())
                }
                let route: Text = format!("{}/{}", p.id, m.id).into();
                Shown {
                    star: cfg.stars.contains(&route),
                    model: route,
                    id: m.id.clone(),
                    name,
                    icon: brand(&format!("{} {}", m.id, m.name)),
                    detail: detail.join(", "),
                    own: m.own,
                    alias: false,
                }
            })
            .filter(|m| hit(&[&m.name, &m.id]))
            .filter(|m| !want.images || !words.is_empty() || draws(&m.id))
            .collect();
        all.push((p, mine))
    }
    group(
        "starred",
        all.iter()
            .flat_map(|(_, m)| m)
            .filter(|m| m.star)
            .cloned()
            .collect(),
    );
    for (p, mine) in all {
        group(
            if many { &p.name } else { "all models" },
            mine.into_iter().filter(|m| !m.star).collect(),
        )
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        for (raw, name) in [
            ("claude-opus-5-6", "Claude Opus 5.6"),
            (
                "claude-3-5-sonnet-20241022",
                "Claude 3.5 Sonnet · 2024.10.22",
            ),
            ("openai/gpt-4o-2024-08-06", "GPT 4o · 2024.08.06"),
            ("gpt-6.1-sol", "GPT 6.1 Sol"),
            ("o3-mini", "o3 Mini"),
            ("team/deepseek-r1-70b", "DeepSeek R1 70B"),
            ("glm_5", "GLM 5"),
            ("Model A 5-6", "Model A 5.6"),
            ("", ""),
        ] {
            assert_eq!(pretty(raw), name)
        }
    }
    #[test]
    fn brands() {
        for (raw, icon) in [
            ("xvii/claude-opus-5-6", "model-claude"),
            ("o3-mini", "model-openai"),
            ("gpt-6.1", "model-openai"),
            ("moonshotai/kimi-k3", "model-kimi"),
            ("llama-4", "sparkles"),
            ("proto3", "sparkles"),
            ("", "sparkles"),
        ] {
            assert_eq!(brand(raw), icon, "{raw}")
        }
    }
    fn config() -> Config {
        serde_json::from_value(serde_json::json!({
            "model":"alias:fast","stars":["a/two"],
            "aliases":[{"id":"fast","name":"fast","model":"a/one"},{"id":"no","name":"no","model":""}],
            "providers":[
                {"id":"a","name":"First","models":[{"id":"one","name":"One"},{"id":"two"},{"id":"flux-9","own":true}]},
                {"id":"b","name":"Second","models":[{"id":"org/three","name":"Three"}]}
            ]
        }))
        .unwrap()
    }
    fn shown(rows: Vec<Row>) -> Vec<String> {
        rows.into_iter()
            .map(|r| match r {
                Row::Head(h) => format!("# {h}"),
                Row::Model(m) => m.model.to_string(),
            })
            .collect()
    }
    #[test]
    fn a_list_has_its_order() {
        let cfg = config();
        let want = Want {
            aliases: true,
            ..Default::default()
        };
        assert_eq!(
            shown(rows(&cfg, &want)),
            [
                "# aliases",
                "alias:fast",
                "# starred",
                "a/two",
                "# First",
                "a/one",
                "a/flux-9",
                "# Second",
                "b/org/three"
            ]
        );
        let want = Want {
            words: "THREE",
            ..Default::default()
        };
        assert_eq!(shown(rows(&cfg, &want)), ["# Second", "b/org/three"]);
        let want = Want {
            images: true,
            only: Some("a"),
            ..Default::default()
        };
        assert_eq!(shown(rows(&cfg, &want)), ["# all models", "a/flux-9"]);
    }
    #[test]
    fn labels() {
        let cfg = config();
        assert_eq!(label(&cfg, "alias:fast"), "fast");
        assert_eq!(label(&cfg, "alias:gone"), "alias");
        assert_eq!(label(&cfg, "b/org/three"), "Three");
        assert_eq!(label(&cfg, "gone/some-model"), "Some Model");
        assert_eq!(label(&cfg, ""), "no model");
        assert_eq!(cfg.route("alias:fast"), Some(("a", "one")));
        assert_eq!(cfg.route("b/org/three"), Some(("b", "org/three")));
    }
}
