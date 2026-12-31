//! Commands of the owner around events of a run. They can stop a step, never allow one.
use crate::{storage::Paths, *};

pub const EVENTS: [&str; 6] = [
    "before_tool",
    "after_tool",
    "run_completed",
    "run_failed",
    "before_compact",
    "after_compact",
];
pub fn checked(h: &V) -> Result<V, String> {
    let argv = jobs::argv(&h["argv"])?;
    let event = s(&h["event"]);
    if !EVENTS.contains(&event) {
        return Err("There is no such event".into());
    }
    let id = s(&h["id"]);
    let mut out = json!({"id":if id.is_empty(){token()}else{id.to_owned()},"event":event,"argv":argv,"timeout":h["timeout"].as_u64().unwrap_or(10).clamp(1, 120),"blocking":h["blocking"]==true && event.starts_with("before")});
    let tools: Vec<_> = list(&h["tools"])
        .iter()
        .filter(|t| policy::effect(s(t)).is_some())
        .collect();
    if !tools.is_empty() {
        out["tools"] = json!(tools)
    }
    Ok(out)
}
/// What the owner has said yes to: this exact definition.
pub fn seal(h: &V) -> String {
    compact::hash(&pick(
        h,
        &["id", "event", "argv", "timeout", "blocking", "tools"],
    ))
}
pub fn active(h: &V) -> bool {
    h["on"] == true && h["approved"] == seal(h)
}
pub fn all(cfg: &V) -> Vec<V> {
    list(&cfg["agent"]["hooks"])
        .iter()
        .map(|h| {
            let mut h = h.clone();
            h["state"] = json!(if h["approved"] != seal(&h) {
                "review"
            } else if h["on"] == true {
                "on"
            } else {
                "off"
            });
            h
        })
        .collect()
}
pub struct Fired {
    pub log: Vec<V>,
    /// The first blocking hook that said no.
    pub veto: Option<String>,
}
/// Names and codes only: no text of the chat, no arguments, no output, no keys.
pub async fn fire(paths: &Paths, hooks: &[V], event: &str, facts: V) -> Fired {
    let mut fired = Fired {
        log: vec![],
        veto: None,
    };
    for h in hooks.iter().filter(|h| {
        h["event"] == event
            && active(h)
            && (h["tools"].is_null() || list(&h["tools"]).contains(&facts["tool"]))
    }) {
        let mut data = json!({"event":event,"id":token()});
        for (k, v) in facts.as_object().into_iter().flatten() {
            data[k] = v.clone()
        }
        let row = one(paths, h, &data).await;
        let bad = row["code"] != 0;
        fired.log.push(row);
        if bad && h["blocking"] == true {
            fired.veto = Some(format!(
                "Refused: a rule of the user ({}) stopped this step. Do not try another way.",
                s(&h["argv"][0])
            ));
            break;
        }
    }
    fired
}
pub async fn one(paths: &Paths, h: &V, data: &V) -> V {
    let Ok(argv) = jobs::argv(&h["argv"]) else {
        return json!({"hook":h["id"],"event":data["event"],"id":data["id"],"at":millis(),"code":null,"output":"not a command"});
    };
    let done = jobs::run(
        paths,
        &argv,
        &paths.home,
        h["timeout"].as_u64().unwrap_or(10),
        &data.to_string(),
    )
    .await;
    json!({"hook":h["id"],"event":data["event"],"id":data["id"],"at":millis(),"code":done.code,"seconds":(done.seconds*10.).round()/10.,"output":done.output.chars().take(600).collect::<String>()})
}
