//! Puts the chat of another agent together, one thing after another, as if it had been held here.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::HashMap;

/// So much of what the tools have said and written stays as it is, counted from the end. A chat is stored again with
/// every step of it, so an old output keeps only its beginning and its end.
const ROOM: usize = 3 << 20;
/// How much of one output is kept: its beginning and its end.
const OUTPUT: (usize, usize) = (16_000, 8_000);
const OLD: (usize, usize) = (500, 250);
const DIFF: usize = 200_000;
const PICTURE: usize = 10 << 20;
const PICTURES: usize = 100;

pub(super) struct Call {
    pub id: String,
    /// empty for a command
    pub name: String,
    pub args: V,
    pub command: String,
    pub why: String,
    pub change: Option<Change>,
}
impl Call {
    pub fn command(id: &str, command: &str, why: &str) -> Self {
        Self {
            id: id.into(),
            name: String::new(),
            args: V::Null,
            command: command.into(),
            why: why.into(),
            change: None,
        }
    }
}
#[derive(Clone, Default)]
pub(super) struct Change {
    pub path: String,
    /// Without one the change is known only by its file.
    pub diff: String,
    pub new: bool,
}
/// How a call has ended.
pub(super) struct End {
    pub text: String,
    /// `done`, `refused` or `stopped`
    pub state: &'static str,
    pub code: i64,
}
impl End {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            state: "done",
            code: 0,
        }
    }
}
struct Place {
    message: usize,
    part: usize,
    at: u64,
}
pub(super) struct Story<'a> {
    home: &'a Path,
    files: PathBuf,
    /// Where the work is: paths are told from there.
    pub cwd: PathBuf,
    /// Who it is from, for a reader.
    by: &'static str,
    pub model: String,
    pub messages: Vec<V>,
    calls: HashMap<String, Vec<Place>>,
    group: String,
    step: u64,
    last: u64,
    /// The next words begin another answer.
    over: bool,
    /// Something has to be asked before an answer can follow.
    bare: bool,
    fold: Option<(usize, String)>,
    /// What goes along with the next question.
    along: Vec<V>,
    pictures: usize,
}
impl<'a> Story<'a> {
    pub fn new(home: &'a Path, files: PathBuf, by: &'static str) -> Self {
        Self {
            home,
            files,
            cwd: PathBuf::new(),
            by,
            model: String::new(),
            messages: vec![],
            calls: HashMap::new(),
            group: String::new(),
            step: 0,
            last: 0,
            over: true,
            bare: true,
            fold: None,
            along: vec![],
            pictures: 0,
        }
    }
    fn user(&mut self, mut m: V, at: u64) {
        // what the user thought about does not count as work
        self.over = true;
        self.seen(at);
        m["id"] = json!(token());
        m["role"] = json!("user");
        m["at"] = json!(self.last);
        m["context"] = V::Array(std::mem::take(&mut self.along));
        self.messages.push(m);
        self.bare = false
    }
    /// The time never goes back.
    fn seen(&mut self, at: u64) {
        self.last = self.last.max(at);
        if let Some(m) = self.messages.last_mut()
            && m["role"] == "assistant"
            && !self.over
        {
            let began = m["at"].as_u64().unwrap_or(self.last);
            m["took"] = json!(self.last.saturating_sub(began) / 1000)
        }
    }
    pub fn ask(&mut self, text: &str, files: Vec<V>, at: u64) {
        let text = text.trim();
        if text.is_empty() && files.is_empty() {
            return;
        }
        self.user(json!({"text":text,"files":files}), at)
    }
    /// Words that came from no one who sat there: the end of something that ran beside.
    pub fn told(&mut self, text: &str, about: &str, at: u64) {
        let text = clip(text.trim(), OUTPUT);
        let about = chats::first_words(about, 90);
        self.user(json!({"text":text,"files":[],"auto":true,"note":about}), at)
    }
    /// What goes along with the next question without being a part of its words.
    pub fn along(&mut self, name: &str, text: &str) {
        let text = clip(text.trim(), OUTPUT);
        self.along.push(json!({"name":name,"text":text}))
    }
    pub fn by_hand(&mut self, command: &str, output: &str, code: i64, at: u64) {
        let output = clip(output.trim_end(), OUTPUT);
        let cwd = self.cwd.display().to_string();
        let told = format!(
            "The user has run this by hand, in {cwd}:\n$ {command}\nexit code {code}\n{}",
            or_nothing(&output)
        );
        self.along("command", &told);
        let part = json!({"type":"tool","id":token(),"name":"","root":false,"why":"run by hand","command":command,"cwd":cwd,
            "state":"done","code":code,"output":output,"took":0});
        self.user(json!({"text":"","files":[],"parts":[part]}), at)
    }
    fn answer(&mut self, group: &str, at: u64) -> &mut V {
        if self.bare {
            self.user(json!({"text":GO_ON,"files":[],"auto":true}), at)
        }
        if self.over {
            let asked = self.messages.last().filter(|m| m.get("parts").is_none());
            let began = asked.and_then(|m| m["at"].as_u64()).unwrap_or(at);
            self.messages.push(json!({"id":token(),"role":"assistant","parts":[],"at":began,"model":self.model,"took":0}));
            (self.over, self.step) = (false, 0);
        } else if self.group != group {
            self.step += 1
        }
        if self.group != group {
            self.group = group.into()
        }
        self.seen(at);
        self.messages.last_mut().expect("an answer")
    }
    /// `group` tells what was said in one go.
    pub fn text(&mut self, group: &str, text: &str, at: u64) {
        if text.trim().is_empty() {
            return;
        }
        let part = json!({"type":"text","text":text.trim(),"step":0});
        self.part(group, part, at);
    }
    fn part(&mut self, group: &str, mut part: V, at: u64) -> Place {
        self.answer(group, at);
        part["step"] = json!(self.step);
        let message = self.messages.len() - 1;
        let parts = self.messages[message]["parts"]
            .as_array_mut()
            .expect("the parts of an answer");
        parts.push(part);
        Place {
            message,
            part: parts.len() - 1,
            at,
        }
    }
    /// The same call may change several files: each of them is a step of its own.
    pub fn call(&mut self, group: &str, calls: Vec<Call>, at: u64) {
        let of = calls.first().map(|c| c.id.clone()).unwrap_or_default();
        let mut places = vec![];
        for (i, c) in calls.into_iter().enumerate() {
            let mut call = plain(&c.id, 60);
            if call.is_empty() || self.calls.contains_key(&c.id) {
                call = format!("call_{}", token())
            } else if i > 0 {
                call += &format!("_{}", i + 1)
            }
            let mut part = json!({"type":"tool","id":token(),"call":call,"root":false,"why":c.why,"command":c.command,
                "state":"stopped","output":"","told":"This was stopped, or its end was not kept."});
            if !c.name.is_empty() {
                part["name"] = json!(plain(&c.name, 64));
                part["args"] = c.args
            }
            if let Some(change) = &c.change {
                self.put(&mut part, change)
            }
            places.push(self.part(group, part, at))
        }
        if !of.is_empty() {
            self.calls.insert(of, places);
        }
    }
    fn put(&self, part: &mut V, change: &Change) {
        let path = self.cwd.join(&change.path);
        let (shown, outside) = self.shown(&path);
        let of = |c: char| change.diff.lines().filter(|l| l.starts_with(c)).count();
        let (added, removed) = (of('+'), of('-'));
        part["change"] = json!({"path":path,"shown":shown,"added":added,"removed":removed,"new":change.new,"outside":outside});
        if (1..DIFF).contains(&change.diff.len()) {
            part["diff"] = json!(change.diff);
            // what is in the diff is not kept twice
            for k in ["content", "old", "new", "patch"] {
                let n = s(&part["args"][k]).len();
                if n > 2000 {
                    part["args"][k] = json!(format!("({n} bytes, see the diff)"))
                }
            }
        }
    }
    pub fn shown(&self, path: &Path) -> (String, bool) {
        let inside = path.strip_prefix(&self.cwd).ok();
        if let Some(p) = inside.filter(|_| !self.cwd.as_os_str().is_empty()) {
            let p = p.display().to_string();
            return (if p.is_empty() { ".".into() } else { p }, false);
        }
        let home = path.strip_prefix(self.home).ok();
        let shown = home.map_or(path.display().to_string(), |p| format!("~/{}", p.display()));
        (shown, true)
    }
    /// Every step that came from this call, one after the other.
    fn each(&mut self, call: &str, mut change: impl FnMut(&Self, usize, &Place, &mut V)) {
        let places = self.calls.remove(call).unwrap_or_default();
        for (i, place) in places.iter().enumerate() {
            let parts = |m: &mut Self| -> Option<V> {
                let m = m.messages.get_mut(place.message)?;
                Some(m["parts"].get_mut(place.part)?.take())
            };
            if let Some(mut p) = parts(self) {
                change(self, i, place, &mut p);
                self.messages[place.message]["parts"][place.part] = p
            }
        }
        self.calls.insert(call.into(), places);
    }
    pub fn end(&mut self, call: &str, end: End, at: u64) {
        self.seen(at);
        let bad = end.state != "done" || end.code != 0;
        let text = clip(end.text.trim_end(), OUTPUT);
        self.each(call, |_, i, place, p| {
            // the steps of one call have one end
            let output = if i == 0 || bad { &*text } else { "" };
            p["state"] = json!(end.state);
            p["output"] = json!(output);
            p["took"] = json!(at.saturating_sub(place.at) / 1000);
            let mut told = or_nothing(output).to_owned();
            if end.state == "done" {
                p["code"] = json!(end.code);
                if p.get("name").is_none() {
                    told = format!("exit code {}\n{told}", end.code)
                }
            }
            p["told"] = json!(told);
            if bad {
                // nothing was written
                remove(p, "change");
                remove(p, "diff");
            }
        })
    }
    /// What a call has changed, told before its end.
    pub fn changed(&mut self, call: &str, changes: &[Change]) {
        self.each(call, |story, _, _, p| {
            let known = PathBuf::from(s(&p["change"]["path"]));
            if let Some(c) = changes.iter().find(|c| story.cwd.join(&c.path) == known) {
                story.put(p, c)
            }
        })
    }
    /// The user has stopped the answer.
    pub fn stop(&mut self) {
        if let Some(m) = self.messages.last_mut()
            && m["role"] == "assistant"
        {
            m["note"] = json!("stopped");
            self.over = true
        }
    }
    /// The turn was cut short, whatever it was doing.
    pub fn end_of_turn(&mut self, at: u64) {
        self.seen(at);
        self.stop()
    }
    /// From here on the other agent knew what was before only from this text.
    pub fn fold(&mut self, text: &str, at: u64) {
        (self.over, self.bare) = (true, true);
        self.seen(at);
        let text = clip(text.trim(), (50_000, 10_000));
        self.along.clear();
        if self.messages.is_empty() {
            self.along("earlier conversation", &text)
        } else if !text.is_empty() {
            self.fold = Some((self.messages.len(), text))
        }
    }
    /// The last questions were taken back, with all that has followed.
    pub fn back(&mut self, questions: u64) {
        for _ in 0..questions {
            let asked = |m: &V| m["role"] == "user" && m["auto"] != true;
            let Some(i) = self.messages.iter().rposition(asked) else {
                break;
            };
            self.messages.truncate(i);
            for places in self.calls.values_mut() {
                places.retain(|p| p.message < i)
            }
        }
        if self
            .fold
            .as_ref()
            .is_some_and(|f| f.0 > self.messages.len())
        {
            self.fold = None
        }
        (self.over, self.bare) = (true, self.messages.is_empty())
    }
    /// A picture of a question, as a file of ours.
    pub fn picture(&mut self, mime: &str, data: &str) -> Option<V> {
        let ext = match mime {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/gif" => "gif",
            "image/webp" => "webp",
            _ => return None,
        };
        if self.pictures >= PICTURES || data.len() > PICTURE * 4 / 3 + 4 {
            return None;
        }
        let bytes = STANDARD.decode(data.trim()).ok()?;
        // the same picture gets the same name: a chat that is taken again keeps its files
        let path = self
            .files
            .join(format!("{}.{ext}", &compact::hex(&bytes)[..24]));
        storage::private(&self.files).ok()?;
        if !path.exists() {
            let mut f = tempfile::NamedTempFile::new_in(&self.files).ok()?;
            f.write_all(&bytes).ok()?;
            f.persist(&path).ok()?;
        }
        self.pictures += 1;
        let name = format!("picture {}.{ext}", self.pictures);
        Some(json!({"name":name,"path":path,"size":bytes.len(),"kind":"image","mime":mime}))
    }
    /// The messages, and the view that stands for what was folded.
    pub fn done(mut self) -> (Vec<V>, Option<V>) {
        lighten(&mut self.messages);
        let view = self.fold.take().and_then(|(at, text)| {
            // the one that is answered now always stays
            let asked = |m: &V| m["role"] == "user";
            let covered = match self.messages.get(at).is_some_and(asked) {
                true => at,
                false => *compact::turns(&self.messages).last()?,
            };
            (covered > 0).then(|| compact::taken(&self.messages, covered, self.by, &text))
        });
        (self.messages, view)
    }
}
/// Old results are made short, so that the chat stays a light one.
fn lighten(messages: &mut [V]) {
    let mut left = ROOM;
    let parts = messages
        .iter_mut()
        .rev()
        .filter_map(|m| m.get_mut("parts")?.as_array_mut());
    for p in parts
        .flat_map(|p| p.iter_mut().rev())
        .filter(|p| p["type"] == "tool")
    {
        let size: usize = ["output", "told", "diff", "command"]
            .iter()
            .map(|k| s(&p[k]).len())
            .sum();
        let size = size + p["args"].to_string().len();
        if size <= left {
            left -= size;
            continue;
        }
        left = 0;
        for k in ["output", "told", "command"] {
            if s(&p[k]).len() > OLD.0 + OLD.1 {
                p[k] = json!(clip(s(&p[k]), OLD))
            }
        }
        if s(&p["diff"]).len() > 4 * OLD.0 {
            remove(p, "diff");
        }
        for v in p["args"]
            .as_object_mut()
            .into_iter()
            .flat_map(|o| o.values_mut())
        {
            if s(v).len() > OLD.0 + OLD.1 {
                *v = json!(clip(s(v), OLD))
            }
        }
    }
}
pub(super) fn clip(text: &str, (head, tail): (usize, usize)) -> String {
    compact::cut(text, head, tail, "")
}
fn or_nothing(text: &str) -> &str {
    match text.trim().is_empty() {
        true => "(no output)",
        false => text,
    }
}
/// A name that every server takes.
fn plain(name: &str, most: usize) -> String {
    let fits = |c: char| c.is_ascii_alphanumeric() || "_-".contains(c);
    name.chars()
        .take(most)
        .map(|c| if fits(c) { c } else { '_' })
        .collect()
}
/// Lines of a new file, as they are told by a change.
pub(super) fn all_new(content: &str) -> String {
    let n = content.lines().count();
    let lines: String = content.lines().map(|l| format!("+{l}\n")).collect();
    match n {
        0 => String::new(),
        n => format!("@@ -0,0 +1,{n} @@\n{lines}"),
    }
}
