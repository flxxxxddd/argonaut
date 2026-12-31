//! Questions, plans and task lists: plain data, checked before anyone sees it.
use crate::*;
use std::collections::HashSet;

fn text(v: &V, max: usize, what: &str) -> Result<String, String> {
    let t = s(v).trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(format!(
            "Refused: {what} has to have 1 to {max} characters."
        ));
    }
    Ok(t.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect())
}
fn texts(v: &V, what: &str) -> Result<Vec<String>, String> {
    if list(v).len() > 30 {
        return Err(format!("Refused: too many {what}."));
    }
    list(v).iter().map(|t| text(t, 1000, what)).collect()
}
fn id<'a>(v: &'a V, seen: &mut HashSet<&'a str>) -> Result<&'a str, String> {
    let id = s(v);
    if id.is_empty()
        || id.len() > 40
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        || !seen.insert(id)
    {
        return Err("Refused: ids have to be short, plain and different.".into());
    }
    Ok(id)
}
pub fn todo(args: &V) -> Result<(), String> {
    let items = list(&args["items"]);
    if items.is_empty() || items.len() > 60 {
        return Err("Refused: 1 to 60 steps.".into());
    }
    let mut seen = HashSet::new();
    for i in items {
        id(&i["id"], &mut seen)?;
        text(&i["text"], 300, "a step")?;
        if !matches!(s(&i["state"]), "open" | "active" | "done" | "failed") {
            return Err("Refused: no such state.".into());
        }
    }
    Ok(())
}
pub fn questions(args: &V) -> Result<V, String> {
    let rows = list(&args["questions"]);
    if !(1..=4).contains(&rows.len()) {
        return Err("Refused: 1 to 4 questions.".into());
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    for q in rows {
        let kind = s(&q["type"]);
        let options = list(&q["options"]);
        let title = text(&q["title"], 300, "a question")?;
        let low = title.to_lowercase();
        if [
            "password",
            "api key",
            "пароль",
            "secret key",
            "private key",
            "секретный ключ",
        ]
        .iter()
        .any(|w| low.contains(w))
        {
            return Err("Refused: never ask for a password or a key.".into());
        }
        let mut row = json!({"id":id(&q["id"], &mut seen)?,"title":title,"type":kind,"required":q["required"]!=false});
        match kind {
            "text" => {}
            "single" | "multiple" if (2..=8).contains(&options.len()) => {
                let mut ids = HashSet::new();
                let mut kept = vec![];
                let mut recommended = 0;
                for o in options {
                    let mut k = json!({"id":id(&o["id"], &mut ids)?,"label":text(&o["label"], 120, "a label")?});
                    if !s(&o["description"]).trim().is_empty() {
                        k["description"] = json!(text(&o["description"], 400, "a description")?)
                    }
                    if o["recommended"] == true {
                        recommended += 1;
                        k["recommended"] = json!(true)
                    }
                    kept.push(k)
                }
                if kind == "single" && recommended > 1 {
                    return Err("Refused: one recommendation at most.".into());
                }
                let count = kept.len() as u64;
                let max = if kind == "single" {
                    1
                } else {
                    q["max"].as_u64().unwrap_or(count).clamp(1, count)
                };
                let least = u64::from(row["required"] == true);
                row["min"] = json!(if kind == "single" {
                    least
                } else {
                    q["min"].as_u64().unwrap_or(least).min(max)
                });
                row["max"] = json!(max);
                row["allow_other"] = json!(q["allow_other"] == true);
                row["options"] = json!(kept)
            }
            _ => {
                return Err(
                    "Refused: a question is single, multiple (2 to 8 options) or text.".into(),
                );
            }
        }
        out.push(row)
    }
    let why: String = s(&args["why"]).trim().chars().take(400).collect();
    Ok(json!({"why":why,"revision":1,"questions":out}))
}
/// The answer as the model gets it, or why it is not a valid one.
pub fn answer(asked: &V, given: &V) -> Result<V, String> {
    if given["cancel"] == true {
        return Ok(
            json!({"cancelled":true,"note":"The user closed the question without an answer. This is not consent."}),
        );
    }
    if given["revision"] != asked["revision"] {
        return Err("The question has changed.".into());
    }
    let mut out = vec![];
    for q in list(&asked["questions"]) {
        let a = list(&given["answers"])
            .iter()
            .find(|a| a["id"] == q["id"])
            .unwrap_or(&V::Null);
        let other = s(&a["other"]).trim();
        if other.chars().count() > 4000 {
            return Err("The text is too long.".into());
        }
        if !other.is_empty() && q["type"] != "text" && q["allow_other"] != true {
            return Err("This question takes only its options.".into());
        }
        let mut seen = HashSet::new();
        let mut labels = vec![];
        for v in list(&a["selected"]) {
            let Some(o) = list(&q["options"]).iter().find(|o| o["id"] == *v) else {
                return Err("There is no such option.".into());
            };
            if !seen.insert(s(v)) {
                return Err("An option is chosen twice.".into());
            }
            labels.push(&o["label"])
        }
        let n = labels.len() as u64 + u64::from(!other.is_empty());
        let (min, max) = if q["type"] == "text" {
            (u64::from(q["required"] == true), 1)
        } else {
            (
                q["min"].as_u64().unwrap_or(0),
                q["max"].as_u64().unwrap_or(1),
            )
        };
        if n < min && (q["required"] == true || n > 0) || n > max {
            return Err(format!("\"{}\" needs an answer.", s(&q["title"])));
        }
        out.push(json!({"id":q["id"],"selected":a["selected"].as_array().cloned().unwrap_or_default(),"labels":labels,"other":if other.is_empty(){V::Null}else{json!(other)},"skipped":n==0}))
    }
    Ok(json!({"answers":out,"note":"An answer is not a permission to run or change anything."}))
}
pub fn plan(args: &V) -> Result<V, String> {
    let steps = list(&args["steps"]);
    if steps.is_empty() || steps.len() > 40 {
        return Err("Refused: a plan has 1 to 40 steps.".into());
    }
    let mut seen = HashSet::new();
    let mut kept = vec![];
    for p in steps {
        let mut step =
            json!({"id":id(&p["id"], &mut seen)?,"text":text(&p["text"], 1000, "a step")?});
        for k in ["files", "after"] {
            if !list(&p[k]).is_empty() {
                step[k] = json!(texts(&p[k], k)?)
            }
        }
        kept.push(step)
    }
    let mut earlier = HashSet::new();
    for p in &kept {
        if list(&p["after"]).iter().any(|a| !earlier.contains(s(a))) {
            return Err("Refused: dependencies must come before the step that needs them.".into());
        }
        earlier.insert(s(&p["id"]));
    }
    let mut out = json!({"goal":text(&args["goal"], 2000, "the goal")?,"steps":kept});
    for k in [
        "assumptions",
        "alternatives",
        "risks",
        "verification",
        "unresolved",
    ] {
        out[k] = json!(texts(&args[k], k)?)
    }
    for k in ["rationale", "next"] {
        if !s(&args[k]).trim().is_empty() {
            out[k] = json!(text(&args[k], 500, k)?);
        }
    }
    out["rollback"] = json!(
        s(&args["rollback"])
            .trim()
            .chars()
            .take(2000)
            .collect::<String>()
    );
    Ok(sealed(out, 1))
}
/// Runtime identity of one revision. An approval names both.
pub fn sealed(mut plan: V, revision: u64) -> V {
    remove(&mut plan, "digest");
    plan["revision"] = json!(revision);
    let digest = compact::hash(&plan);
    plan["digest"] = json!(digest);
    plan
}
pub fn written(plan: &V) -> String {
    let mut out = format!("Goal: {}\nSteps:", s(&plan["goal"]));
    for (n, p) in list(&plan["steps"]).iter().enumerate() {
        out += &format!("\n{}. {}", n + 1, s(&p["text"]));
        let files: Vec<_> = list(&p["files"]).iter().map(s).collect();
        if !files.is_empty() {
            out += &format!(" ({})", files.join(", "))
        }
    }
    for k in [
        "assumptions",
        "alternatives",
        "risks",
        "verification",
        "unresolved",
    ] {
        if !list(&plan[k]).is_empty() {
            out += &format!(
                "\n{k}: {}",
                list(&plan[k]).iter().map(s).collect::<Vec<_>>().join("; ")
            )
        }
    }
    if !s(&plan["rollback"]).is_empty() {
        out += &format!("\nrollback: {}", s(&plan["rollback"]))
    }
    out
}
