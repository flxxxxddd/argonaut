use serde_json::{Value as V, json};
pub mod spending;
pub mod storage;
pub fn s(x: &V) -> &str {
    x.as_str().unwrap_or_default()
}
pub fn list(x: &V) -> &[V] {
    x.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn token() -> String {
    format!("{:012x}", rand::random::<u64>() >> 16)
}
pub fn now() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_secs()
}
pub mod ask;
pub mod capabilities;
pub mod compact;
pub mod config;
pub mod daemon;
pub mod doctor;
pub mod edits;
pub mod export;
pub mod fence;
pub mod handoff;
pub mod hooks;
pub mod ideas;
pub mod import;
pub mod jobs;
pub mod knowledge;
pub mod known;
pub mod layers;
pub mod link;
pub mod mcp;
pub mod memory;
pub mod mentions;
pub mod policy;
pub mod profiles;
pub mod recipes;
mod renamed;
pub mod repo;
pub mod retell;
pub mod schedule;
pub mod screens;
pub mod shellmarks;
pub mod terminal;
pub mod tiles;
pub mod typed;
pub mod verify;
pub fn remove(x: &mut V, k: &str) -> Option<V> {
    x.as_object_mut()?.remove(k)
}
pub fn pick(x: &V, keys: &[&str]) -> V {
    V::Object(
        keys.iter()
            .filter_map(|&k| x.get(k).map(|v| (k.to_owned(), v.clone())))
            .collect(),
    )
}
pub mod attachments;
pub mod chats;
pub mod context;
pub mod protocol;
pub mod providers;
pub mod runtime;
pub mod xvii;
pub fn millis() -> u64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .unwrap_or_default()
        .as_millis() as u64
}
pub mod accounting;
pub mod generation;
pub mod snapshot;
pub mod stream;
pub mod tools;
pub mod wall;
pub mod web;
pub mod whereabouts;
