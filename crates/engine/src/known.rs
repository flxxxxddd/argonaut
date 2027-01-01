//! What is known of a model when its server lists it and says no more: a table that goes along with the program, made
//! by `scripts/known.py`. What a server says itself always counts more.
use std::{collections::HashMap, sync::LazyLock};

use crate::*;

static ALL: LazyLock<HashMap<String, V>> =
    LazyLock::new(|| serde_json::from_str(include_str!("known.json")).expect("a table"));

/// The row of a model. The same one is called `claude-x`, `anthropic/claude-x`, `us.anthropic.claude-x`, `claude-x:free`
/// or `claude-x-20251101` by different servers. One that is only similar is not it.
pub fn model(id: &str) -> Option<&'static V> {
    let name = id.rsplit('/').next()?.split(':').next()?.to_lowercase();
    let own = name.find("claude-").map_or(&*name, |i| &name[i..]);
    [own, undated(own), &*name].iter().find_map(|n| ALL.get(*n))
}
/// Without `-20251101`, `@20251101` or `-2025-11-01` at its end.
fn undated(name: &str) -> &str {
    let date = |t: &str| {
        let digits = t.bytes().filter(u8::is_ascii_digit).count();
        digits == 8 && t.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    };
    [9, 11]
        .iter()
        .filter_map(|n| name.split_at_checked(name.len().checked_sub(*n)?))
        .find(|(_, t)| t.starts_with(['-', '@']) && date(&t[1..]))
        .map_or(name, |(n, _)| n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_model_has_many_names() {
        for id in [
            "claude-opus-5-6",
            "proxy-1/claude-opus-5-6",
            "global.anthropic.claude-opus-5-6",
            "claude-opus-5-6@20260901",
            "anthropic/Claude-Opus-5-6:free",
        ] {
            assert_eq!(model(id).unwrap()["default"], "medium", "{id}")
        }
        assert_eq!(undated("gpt-4o-2024-08-06"), "gpt-4o");
        for id in ["", "claude-opus-5-60", "my-claude", "llama", "20251101"] {
            assert!(model(id).is_none(), "{id}")
        }
    }
    #[test]
    fn the_table_is_whole() {
        assert!(ALL.len() > 1000);
        for (name, m) in ALL.iter() {
            assert_eq!(*name, name.to_lowercase());
            let levels = list(&m["efforts"]);
            assert!(levels.iter().all(|l| capabilities::LEVELS.contains(&s(l))));
            let first = &m["default"];
            assert!(first.is_null() || levels.contains(first), "{name}")
        }
    }
}
