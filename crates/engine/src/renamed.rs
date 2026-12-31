//! Up to v0.1 the agent had another name, and its keys carried it as a prefix.
//! Old files are read as they are; the new names reach the disk with the next save.
use crate::{V, remove};

const OLD: &str = "nautilus";

/// `nautilusView` → `view`. A key that is already there wins: it is newer.
fn keys(v: &mut V) {
    let Some(map) = v.as_object_mut() else { return };
    let old: Vec<String> = map
        .keys()
        .filter(|k| k.starts_with(OLD) && k.len() > OLD.len())
        .cloned()
        .collect();
    for k in old {
        let value = map.remove(&k).unwrap();
        let name = match &k[OLD.len()..] {
            "Input" => "ownInput".into(),
            tail => tail[..1].to_ascii_lowercase() + &tail[1..],
        };
        map.entry(name).or_insert(value);
    }
}
pub fn config(cfg: &mut V) {
    if let Some(agent) = remove(cfg, OLD)
        && cfg.get("agent").is_none()
    {
        cfg["agent"] = agent
    }
    for p in cfg["providers"].as_array_mut().into_iter().flatten() {
        for m in p["models"].as_array_mut().into_iter().flatten() {
            keys(m)
        }
    }
}
pub fn chat(c: &mut V) {
    keys(c);
    for m in c["messages"].as_array_mut().into_iter().flatten() {
        keys(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn old_names_are_read_and_new_ones_win() {
        let mut c = json!({"id":"aa","nautilusView":{"v":1},"nautilusMode":"plan","mode":"agent",
            "messages":[{"nautilusUsage":{"attempts":1},"parts":[{"args":{"nautilusX":1}}]}]});
        chat(&mut c);
        assert_eq!(
            c,
            json!({"id":"aa","view":{"v":1},"mode":"agent",
            "messages":[{"usage":{"attempts":1},"parts":[{"args":{"nautilusX":1}}]}]})
        );
        let mut cfg = json!({"nautilus":{"cache":{"p":true}},"providers":[{"id":"p","models":[
            {"id":"m","nautilusInput":9,"nautilusStaleMost":true}]}]});
        config(&mut cfg);
        assert_eq!(
            cfg,
            json!({"agent":{"cache":{"p":true}},"providers":[{"id":"p","models":[
                {"id":"m","ownInput":9,"staleMost":true}]}]})
        );
    }
}
