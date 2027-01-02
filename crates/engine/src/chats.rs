use crate::{protocol::emit, storage::*, *};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::Duration,
};
pub fn valid(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
/// What is allowed to a chat until the user logs out: `trusted`, or `free`.
fn grant(id: &str, what: &str) -> Option<PathBuf> {
    let dir = argonaut_platform::dirs::Dirs::discover().ok()?.run?;
    let session = argonaut_platform::user::session()?;
    let name = if what == "trusted" {
        id.to_owned()
    } else {
        format!("{id}.{what}")
    };
    valid(id).then(|| dir.join("trust").join(session).join(name))
}
pub(crate) fn unlink(p: &Path) -> io::Result<()> {
    match fs::remove_file(p) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}
const GRANTS: [&str; 2] = ["trusted", "free"];
fn allow(id: &str, what: &str, on: bool) -> io::Result<()> {
    if let Some(path) = grant(id, what) {
        if on {
            store(&path, &json!(true))?
        } else {
            unlink(&path)?
        }
    }
    Ok(())
}
pub fn printed(path: &Path) -> io::Result<String> {
    let mut f = fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut head = vec![];
    (&mut f).take(16000).read_to_end(&mut head)?;
    let mut text = String::from_utf8_lossy(&head).into_owned();
    if size > 16000 {
        f.seek(SeekFrom::Start(16000.max(size - 8000)))?;
        let mut tail = vec![];
        f.take(8000).read_to_end(&mut tail)?;
        text += &format!(
            "\n[... {size} bytes in all, the middle is left out ...]\n{}",
            String::from_utf8_lossy(&tail)
        )
    }
    Ok(text.trim().into())
}
fn interrupted(m: &mut V, runs: &Path) {
    remove(m, "busy");
    remove(m, "wait");
    remove(m, "retrying");
    if !list(&m["queued"]).is_empty() {
        m["unsent"] = remove(m, "queued").unwrap()
    }
    m["took"] = json!(0);
    m["cut"] = json!(true);
    m["usage"]["stopped"] = json!(true);
    m["note"] = json!("interrupted: argonaut has started anew");
    for p in m["parts"].as_array_mut().into_iter().flatten() {
        remove(p, "since");
        if p["state"] == "ask" {
            p["state"] = json!("stopped");
            p["told"] = json!("This did not run: argonaut started anew before the user answered.")
        } else if p["state"] == "running" {
            let id = s(&p["id"]);
            let mut code = None;
            let mut text = String::new();
            if valid(id) {
                let path = runs.join(id);
                for _ in 0..25 {
                    code = read(path.with_extension("code"))
                        .ok()
                        .and_then(|v| v.as_i64());
                    if code.is_some() || !path.exists() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100))
                }
                text = if p.get("args").is_some() {
                    tools::platform_output(&path)
                } else {
                    printed(&path)
                }
                .unwrap_or_default()
            }
            p["output"] = json!(text);
            if let Some(code) = code {
                p["state"] = json!("done");
                p["code"] = json!(code);
                p["told"] = json!(format!(
                    "Argonaut started anew while this ran, it ran to its end.\nexit code {code}\n{}",
                    if text.is_empty() {
                        "(no output)"
                    } else {
                        &text
                    }
                ))
            } else {
                p["state"] = json!("stopped");
                let mut told="This command was started, then argonaut started anew and the answer was cut off. It may have done all of its work, a part or nothing: look before you run it again.".to_owned();
                if !text.is_empty() {
                    told += &format!("\nWhat it had printed:\n{text}")
                }
                p["told"] = json!(told)
            }
        }
    }
}
/// The command of a message that is one the user has run by hand.
pub fn by_hand(m: &V) -> Option<&V> {
    (m["role"] == "user").then(|| list(&m["parts"]).first())?
}
pub fn preview(m: &V) -> V {
    let mut view = V::Object(
        m.as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| !matches!(k.as_str(), "parts" | "context" | "usage" | "screens"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    );
    if m.get("took").is_some() && m["usage"]["attempts"].is_u64() {
        let mut receipt = accounting::summary(&m["usage"]);
        receipt["route"] = pick(&m["usage"]["last"]["context"], &["provider", "model"]);
        view["receipt"] = receipt;
    }
    if m.get("context").is_some() {
        view["context"] = V::Array(
            list(&m["context"])
                .iter()
                .map(|x| pick(x, &["name", "at", "point"]))
                .collect(),
        )
    }
    // Small and shown as cards of their own: they never load later.
    let card = |p: &V| {
        matches!(
            s(&p["name"]),
            "todo" | "ask_user" | "propose_plan" | "delegate"
        )
    };
    if m.get("parts").is_some() {
        let parts=list(&m["parts"]).iter().map(|p| {
            // what the user has run is there to be read
            let short = by_hand(m).is_some() && s(&p["output"]).len() < 8000;
            if p["type"]=="tool" && !short && !card(p) && p["state"]=="done" && !s(&p["id"]).is_empty(){
                let mut v=json!({"type":"tool","id":p["id"],"state":"done","lazy":!s(&p["output"]).is_empty() || p.get("diff").is_some(),"command":s(&p["command"]),"args":p["args"].as_object().is_some_and(|a|!a.is_empty()),"why":s(&p["why"]),"code":p["code"],"root":p["root"]==true});
                for key in ["name","change","fact","links","page","stepId","attempt","at","took","cwd","changed","moved","screen","act","shots","video","host"] {
                    if let Some(value)=p.get(key){v[key]=value.clone();}
                }
                v
            }else{
                let mut v=p.clone();remove(&mut v,"told");v
            }
        }).collect();
        view["parts"] = V::Array(parts);
    }
    view
}
/// The begin of a line as a name, cut between words.
pub(crate) fn first_words(line: &str, most: usize) -> String {
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most - 1).collect();
    let whole = cut.rsplit_once(' ').map_or("", |(a, _)| a);
    let cut = if whole.chars().count() * 2 > most {
        whole
    } else {
        &cut
    };
    format!("{}…", cut.trim_end_matches(|c: char| !c.is_alphanumeric()))
}
pub(crate) fn searchable(c: &V) -> String {
    let mut whole = s(&c["title"]).to_owned();
    for m in list(&c["messages"]) {
        whole.push('\n');
        if m["role"] == "user" {
            whole += s(&m["text"])
        } else {
            let mut newline = false;
            for p in list(&m["parts"]).iter().filter(|p| p["type"] == "text") {
                if newline {
                    whole.push('\n')
                }
                whole += s(&p["text"]);
                newline = true;
            }
        }
    }
    whole
}
/// The steps whose output or change has these words. A window does not have that text until a step is opened.
fn printed_with(c: &V, q: &str) -> Vec<V> {
    let steps = list(&c["messages"]).iter().flat_map(|m| list(&m["parts"]));
    steps
        .filter(|p| p["type"] == "tool")
        .filter_map(|p| {
            let text = match s(&p["diff"]) {
                "" => s(&p["output"]),
                diff => diff,
            };
            let n = argonaut_protocol::seek::places(text, q).len();
            (n > 0).then(|| json!({"step":p["id"],"n":n}))
        })
        .collect()
}
/// A chat as it is on the disk: without the trust, which ends with the login. A run is saved with every step, and a copy
/// of a long chat for that took as long as the writing.
struct Kept<'a>(&'a V);
impl serde::Serialize for Kept<'_> {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_map(
            self.0
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(k, _)| !GRANTS.contains(&k.as_str())),
        )
    }
}
pub struct Chats {
    pub items: BTreeMap<String, V>,
    /// What was written or deleted since somebody last asked.
    pub touched: std::cell::RefCell<std::collections::BTreeSet<String>>,
    state: PathBuf,
}
impl Chats {
    pub fn load(state: &Path) -> io::Result<Self> {
        let mut db = Self {
            items: BTreeMap::new(),
            touched: Default::default(),
            state: state.into(),
        };
        let dir = state.join("chats");
        if !dir.try_exists()? {
            return Ok(db);
        }
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if !entry.file_type()?.is_file() || path.extension().is_none_or(|v| v != "json") {
                continue;
            }
            let Ok(mut c) = read(&path) else { continue };
            let id = s(&c["id"]).to_owned();
            if !valid(&id)
                || !c["messages"].is_array()
                || path.file_stem().and_then(|s| s.to_str()) != Some(&id)
            {
                continue;
            }
            renamed::chat(&mut c);
            for what in GRANTS {
                c[what] = json!(grant(&id, what).and_then(|g| read(g).ok()) == Some(json!(true)));
            }
            let mut dirty = false;
            for m in c["messages"].as_array_mut().unwrap() {
                if m["role"] == "assistant" && m.get("took").is_none() {
                    interrupted(m, &state.join("runs"));
                    dirty = true
                } else if let Some(p) = by_hand(m).filter(|p| p["state"] == "running") {
                    let text = format!(
                        "The user has run `{}` by hand. It was stopped: argonaut has started anew.",
                        s(&p["command"])
                    );
                    if list(&m["context"]).is_empty() {
                        m["context"] = json!([{"name":"command","text":text}])
                    }
                    m["parts"][0]["state"] = json!("stopped");
                    dirty = true
                }
            }
            if dirty {
                db.save(&c)?
            }
            db.items.insert(id, c);
        }
        Ok(db)
    }
    pub fn save(&self, c: &V) -> io::Result<()> {
        let id = s(&c["id"]);
        if !valid(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.touched.borrow_mut().insert(id.into());
        store(
            &self.state.join("chats").join(format!("{id}.json")),
            &Kept(c),
        )
    }
    /// Nobody is asked in this chat. Another mode ends it, and so does the login.
    pub fn free(c: &V) -> bool {
        c["free"] == true && c["mode"] == "free"
    }
    pub fn set_free(&mut self, id: &str, on: bool) -> io::Result<()> {
        if let Some(c) = self.items.get_mut(id) {
            allow(id, "free", on)?;
            c["free"] = json!(on);
            if on {
                c["mode"] = json!("free")
            }
        }
        Ok(())
    }
    pub(crate) fn set_trusted(&mut self, id: &str, on: bool) -> io::Result<()> {
        if let Some(c) = self.items.get_mut(id) {
            allow(id, "trusted", on)?;
            c["trusted"] = json!(on)
        }
        Ok(())
    }
    pub fn rows(&self) -> io::Result<()> {
        let mut rows: Vec<_> = self
            .items
            .values()
            .map(|c| {
                let msgs = list(&c["messages"]);
                let mut row = pick(c, &["id", "title", "updated", "pinned", "model", "project"]);
                row["count"] = json!(msgs.iter().filter(|m| m["role"] == "user").count());
                if let Some(from) = c["link"]["from"].as_str() {
                    row["from"] = json!(from)
                }
                if let Some(race) = c["race"]["id"].as_str() {
                    row["race"] = json!(race)
                }
                row["busy"] = json!(
                    msgs.last()
                        .is_some_and(|m| m["role"] == "assistant" && m.get("took").is_none())
                );
                row["asks"] = json!(msgs.last().is_some_and(|m| {
                    list(&m["parts"])
                        .iter()
                        .any(|p| matches!(s(&p["state"]), "ask" | "question"))
                }));
                row
            })
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r["updated"].as_u64().unwrap_or_default()));
        emit(json!({"chats":rows}))
    }
    pub fn dialog(&self, id: &str) -> io::Result<()> {
        let c = self.items.get(id).unwrap_or(&V::Null);
        let msgs: Vec<_> = list(&c["messages"]).iter().map(preview).collect();
        let mut out = json!({"id":s(&c["id"]),"messages":msgs,"model":s(&c["model"]),"trusted":c["trusted"]==true});
        // The mode of the next message, as chosen or as it was last time.
        let sent = list(&c["messages"])
            .iter()
            .rev()
            .find(|m| m["role"] == "user" && m["mode"].is_string())
            .map(|m| &m["mode"]);
        if let Some(mode) = c.get("mode").or(sent) {
            out["mode"] = if *mode == "free" && !Self::free(c) {
                json!("agent")
            } else {
                mode.clone()
            }
        }
        for k in ["project", "view", "workers", "mute", "parent", "compact"] {
            if let Some(v) = c.get(k) {
                out[k] = if k == "view" {
                    let mut view = pick(
                        v,
                        &["id", "at", "before", "after", "method", "model", "spent"],
                    );
                    view["covered"] = json!(list(&v["covered"]).len());
                    view
                } else {
                    v.clone()
                }
            }
        }
        if c["race"].is_object() {
            out["race"] = pick(&c["race"], &["id", "of", "at", "n", "mode"]);
            out["race"]["copy"] = json!(c["race"]["tree"].is_string())
        }
        if let Some(reply) = c.get("reply")
            && msgs.last().is_some_and(|m| {
                list(&m["parts"]).iter().any(|p| {
                    p["state"] == "question"
                        && p["id"] == reply["step"]
                        && p["args"]["revision"] == reply["revision"]
                })
            })
        {
            out["reply"] = reply.clone();
        }
        emit(json!({"dialog":out}))
    }
    pub(crate) fn delete(&mut self, id: &str) -> io::Result<()> {
        if !self.items.contains_key(id) {
            return Ok(());
        }
        let _checkpoints = edits::checkpoint_lock(&self.state)?;
        for what in GRANTS {
            allow(id, what, false)?
        }
        unlink(&self.state.join("chats").join(format!("{id}.json")))?;
        self.items.remove(id);
        self.touched.borrow_mut().insert(id.into());
        let files = self.state.join("files").join(id);
        if files.try_exists()? {
            fs::remove_dir_all(files)?
        }
        let copies = self.state.join("checkpoints").join(id);
        if copies.try_exists()? {
            fs::remove_dir_all(copies)?
        }
        Ok(())
    }
    pub fn command(&mut self, cmd: &V) -> io::Result<bool> {
        let id = s(&cmd["chat"]);
        let op = s(&cmd["do"]);
        match op {
            "open" => self.dialog(id)?,
            "draft" => store(
                &self.state.join("draft.json"),
                &pick(cmd, &["text", "files"]),
            )?,
            "forget" => {
                let path = Path::new(s(&cmd["path"]));
                if path.parent() == Some(&self.state.join("made")) {
                    unlink(path)?
                }
            }
            "wipe" => {
                for id in self.items.keys().cloned().collect::<Vec<_>>() {
                    self.delete(&id)?
                }
                self.dialog("")?;
                self.rows()?
            }
            "delete" => {
                self.delete(id)?;
                self.rows()?
            }
            "trust" => {
                if self.items.contains_key(id) {
                    let on = cmd["on"] == true;
                    self.set_trusted(id, on)?;
                    emit(json!({"trusted":{"chat":id,"on":on}}))?
                }
            }
            "tool-detail" => {
                if let Some(c) = self.items.get(id)
                    && let Some(m) = list(&c["messages"])
                        .iter()
                        .rev()
                        .find(|m| m["id"] == cmd["message"])
                    && let Some(part) = list(&m["parts"]).iter().find(|p| {
                        p["id"] == cmd["step"] && p["type"] == "tool" && p["state"] == "done"
                    })
                {
                    let mut view = part.clone();
                    remove(&mut view, "told");
                    emit(json!({"detail":{"chat":id,"part":view}}))?
                }
            }
            "seek" => {
                let q: String = s(&cmd["q"]).chars().take(200).collect();
                let steps = self.items.get(id).map_or(vec![], |c| printed_with(c, &q));
                emit(json!({"sought":{"chat":id,"q":cmd["q"],"steps":steps}}))?
            }
            "rename" | "pin" | "model" => {
                if let Some(mut c) = self.items.get(id).cloned() {
                    match op {
                        "rename" => {
                            let title = s(&cmd["title"]).trim();
                            if title.is_empty() {
                                return Ok(true);
                            }
                            c["title"] = json!(title.chars().take(120).collect::<String>());
                            c["named"] = json!(true)
                        }
                        "pin" => c["pinned"] = json!(cmd["on"] == true),
                        _ => c["model"] = cmd["model"].clone(),
                    }
                    self.save(&c)?;
                    self.items.insert(id.into(), c);
                    self.rows()?
                }
                return Ok(op != "model");
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::first_words;

    #[test]
    fn a_first_name_is_cut_between_words() {
        assert_eq!(first_words("  why  is it slow?", 60), "why is it slow?");
        let long = "Look at what loads this computer right now (cpu, memory, temperature)";
        assert_eq!(
            first_words(long, 60),
            "Look at what loads this computer right now (cpu, memory…"
        );
        assert_eq!(first_words(&"щ".repeat(80), 60).chars().count(), 60);
        assert_eq!(
            first_words("https://example.org/a/very/long/path x", 20),
            "https://example.org…"
        );
    }
}
