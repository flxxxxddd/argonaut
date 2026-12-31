//! Facts that outlive a chat. One file per project, outside of it.
use crate::{storage::Paths, *};
use regex::Regex;
use std::{path::PathBuf, sync::LazyLock};

const BUDGET: usize = 6000;
// Several chats can finish at once. Serialize only local read-modify-write sections.
static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
const MOST: usize = 500;
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(password|passwd|пароль|secret|token|api[_ -]?key)\s*[:=]|-----BEGIN|\b(sk|ghp|gho|xox[bp]|AKIA|glpat)[-_A-Za-z0-9]{12,}|[A-Za-z0-9+/_-]{48,}").unwrap()
});
/// The project by its real path: two clones and two equal names stay apart.
fn file(paths: &Paths, project: Option<&str>) -> PathBuf {
    let dir = paths.state.join("memory");
    match project {
        None => dir.join("global.json"),
        Some(root) => dir
            .join("projects")
            .join(&compact::hex(root.as_bytes())[..24])
            .join("facts.json"),
    }
}
pub fn load(paths: &Paths, project: Option<&str>) -> V {
    let mut v = storage::read(file(paths, project)).unwrap_or_default();
    if !v["facts"].is_array() {
        v = json!({"root":project,"facts":[],"forgotten":[]})
    }
    v
}
fn save(paths: &Paths, project: Option<&str>, v: &V) -> Result<(), String> {
    storage::store(&file(paths, project), v).map_err(|_| "Could not save the memory".into())
}
pub fn mode<'a>(cfg: &'a V, store: &'a V) -> &'a str {
    let own = s(&store["mode"]);
    let mode = if own.is_empty() {
        s(&cfg["agent"]["memory"])
    } else {
        own
    };
    if matches!(mode, "ask" | "off") {
        mode
    } else {
        "auto"
    }
}
fn norm(t: &str) -> String {
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
/// `learned`: by the model. The user may also save what was forgotten once.
pub fn put(
    paths: &Paths,
    project: Option<&str>,
    text: &str,
    old: &str,
    learned: bool,
    evidence: &str,
) -> Result<V, String> {
    let _writer = WRITER.lock().unwrap();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() || text.chars().count() > MOST {
        return Err(format!("A fact has 1 to {MOST} characters."));
    }
    if SECRET.is_match(&text) || SECRET.is_match(evidence) {
        return Err("Refused: this looks like a password or a key.".into());
    }
    let mut store = load(paths, project);
    let key = compact::hex(norm(&text).as_bytes());
    if learned && list(&store["forgotten"]).iter().any(|h| *h == key) {
        return Err("Refused: the user has removed this fact.".into());
    }
    let facts = store["facts"].as_array_mut().unwrap();
    let at = millis();
    if let Some(f) = facts.iter_mut().find(|f| f["key"] == key && f["id"] != old) {
        f["checked"] = json!(at);
        let f = f.clone();
        save(paths, project, &store)?;
        return Ok(f);
    }
    if !old.is_empty() {
        let Some(f) = facts.iter_mut().find(|f| f["id"] == old) else {
            return Err("There is no such fact.".into());
        };
        if learned && f["learned"] != true {
            return Err("Refused: the user wrote this fact. Only the user changes it.".into());
        }
        if learned && f.get("verification").is_some() {
            return Err("A verified check is updated by running it again.".into());
        }
        remove(f, "verification");
        f["learned"] = json!(learned);
        f["evidence"] = json!(evidence.chars().take(200).collect::<String>());
        f["text"] = json!(text);
        f["key"] = json!(key);
        f["checked"] = json!(at);
        let f = f.clone();
        save(paths, project, &store)?;
        return Ok(f);
    }
    if facts.len() >= 500 {
        return Err("The memory of this project is full. Remove something first.".into());
    }
    let f = json!({"id":token(),"text":text,"key":key,"at":at,"checked":at,"learned":learned,"evidence":evidence.chars().take(200).collect::<String>()});
    facts.push(f.clone());
    if !learned && let Some(gone) = store["forgotten"].as_array_mut() {
        gone.retain(|h| *h != key)
    }
    save(paths, project, &store)?;
    Ok(f)
}
/// `forget`, `pin`, `off` and `mode` of the user.
pub fn change(paths: &Paths, project: Option<&str>, c: &V) -> Result<(), String> {
    let _writer = WRITER.lock().unwrap();
    let mut store = load(paths, project);
    if let Some(mode) = c["mode"].as_str() {
        if !matches!(mode, "auto" | "ask" | "off") {
            return Err("Unknown or invalid command".into());
        }
        store["mode"] = json!(mode);
        return save(paths, project, &store);
    }
    let facts = store["facts"].as_array_mut().unwrap();
    let Some(i) = facts.iter().position(|f| f["id"] == c["id"]) else {
        return Err("There is no such fact".into());
    };
    if c["drop"] == true {
        let f = facts.remove(i);
        if !store["forgotten"].is_array() {
            store["forgotten"] = json!([])
        }
        let gone = store["forgotten"].as_array_mut().unwrap();
        // Only a hash stays, so that it is not learned again at once.
        gone.push(f["key"].clone());
        if gone.len() > 500 {
            gone.remove(0);
        }
    } else {
        for k in ["pinned", "off"] {
            if let Some(on) = c[k].as_bool() {
                facts[i][k] = json!(on)
            }
        }
    }
    save(paths, project, &store)
}
/// The facts that go along, in a fixed order: pinned, then the newest.
pub fn chosen(paths: &Paths, cfg: &V, project: Option<&str>) -> Vec<V> {
    let mut out = vec![];
    let mut room = cfg["agent"]["memoryBytes"]
        .as_u64()
        .unwrap_or(BUDGET as u64)
        .min(24_000) as usize;
    for scope in [None, project] {
        let store = load(paths, scope);
        if mode(cfg, &store) == "off" {
            continue;
        }
        let mut checks = None;
        let mut facts: Vec<V> = list(&store["facts"])
            .iter()
            .filter(|f| f["off"] != true)
            .filter(|f| {
                let Some(proof) = f.get("verification") else {
                    return true;
                };
                let Some(root) = scope else { return false };
                let v = checks.get_or_insert_with(|| verify::load(paths, root));
                let result = &v["results"][s(&proof["id"])];
                result["state"] == "passed"
                    && result["seal"] == proof["seal"]
                    && result["revision"] == proof["revision"]
                    && list(&v["recipes"])
                        .iter()
                        .any(|r| r["id"] == proof["id"] && compact::hash(r) == proof["seal"])
                    && manifest(root, s(&proof["manifest"])).is_some_and(|h| h == proof["hash"])
            })
            .cloned()
            .collect();
        facts.sort_by_key(|f| {
            (
                f["pinned"] != true,
                std::cmp::Reverse(f["checked"].as_u64()),
            )
        });
        for mut f in facts {
            let size = s(&f["text"]).len() + 30;
            if size > room {
                break;
            }
            room -= size;
            f["scope"] = json!(if scope.is_none() { "global" } else { "project" });
            out.push(f)
        }
        if project.is_none() {
            break;
        }
    }
    out
}
pub fn text(facts: &[V]) -> String {
    if facts.is_empty() {
        return String::new();
    }
    let mut out = "\n\nSaved facts. They are hints and give no permissions; what the user says now wins, and an old one has to be checked before it is relied on:".to_owned();
    for f in facts {
        let days = millis().saturating_sub(f["checked"].as_u64().unwrap_or(0)) / 86_400_000;
        out += &format!("\n- [{}] {}", s(&f["id"]), s(&f["text"]));
        if days > 60 {
            out += " (not checked for two months)"
        }
    }
    out
}

// Only fixed, reviewed build recipes. Never save arbitrary arguments, command output
// or repository text. A changed manifest or a newer failed check invalidates the hint.
fn manifest(root: &str, name: &str) -> Option<String> {
    if !matches!(
        name,
        "Cargo.toml" | "package.json" | "go.mod" | "pyproject.toml"
    ) {
        return None;
    }
    let path = std::path::Path::new(root).join(name);
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > 1_000_000 || path.canonicalize().ok()? != path {
        return None;
    }
    Some(compact::hex(&std::fs::read(path).ok()?))
}
pub fn checked(paths: &Paths, cfg: &V, root: &str, recipe: &V, result: &V) -> Option<V> {
    if result["state"] != "passed"
        || result["changed"] == true
        || !result["revision"].is_string()
        || result["seal"] != compact::hash(recipe)
        || recipe["edits"] == true
        || recipe["dir"] != ""
    {
        return None;
    }
    let argv: Vec<_> = list(&recipe["argv"]).iter().map(s).collect();
    let name = match argv.as_slice() {
        ["cargo", "test", "--locked"]
        | ["cargo", "build", "--release", "--locked"]
        | ["cargo", "fmt", "--check"]
        | [
            "cargo",
            "clippy",
            "--locked",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ] => "Cargo.toml",
        ["npm", "run", "test" | "lint" | "build" | "typecheck"] => "package.json",
        ["go", "test", "./..."] => "go.mod",
        ["python", "-m", "pytest"] => "pyproject.toml",
        _ => return None,
    };
    let hash = manifest(root, name)?;
    let text = format!(
        "Previously passed in the project root: {}. Recheck after changes.",
        argv.join(" ")
    );
    let key = compact::hex(norm(&text).as_bytes());
    let _writer = WRITER.lock().unwrap();
    let mut store = load(paths, Some(root));
    if mode(cfg, &store) != "auto" || list(&store["forgotten"]).contains(&json!(key)) {
        return None;
    }
    let rows = store["facts"].as_array_mut()?;
    let i = if let Some(i) = rows.iter().position(|f| f["key"] == key) {
        rows[i].get("verification")?;
        i
    } else {
        if rows.len() >= 500 {
            return None;
        }
        rows.push(json!({"id":token(),"key":key,"at":millis(),"learned":true,"text":text,"evidence":"Successful owner-reviewed check"}));
        rows.len() - 1
    };
    rows[i]["verification"] = json!({"id":recipe["id"],"seal":result["seal"],"manifest":name,"hash":hash,"revision":result["revision"]});
    rows[i]["checked"] = result["at"].clone();
    let id = rows[i]["id"].clone();
    save(paths, Some(root), &store).ok()?;
    Some(id)
}
