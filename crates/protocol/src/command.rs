//! What a window asks for.
use serde::Serialize;
use serde_json::Value;

use crate::{Given, Mode, Profile, ReplyDraft, SceneAct, ScreensSet, Text};

/// The name of a chat. An empty one is a chat that does not exist yet.
pub type Chat = Text;

fn no(b: &bool) -> bool {
    !b
}
fn none<T>(o: &Option<T>) -> bool {
    o.is_none()
}
fn empty<T>(v: &[T]) -> bool {
    v.is_empty()
}

/// A field that can be set to nothing: `Some(None)` takes a limit away, `None` leaves it as it is.
pub type Maybe<T> = Option<Option<T>>;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
#[rustfmt::skip]
pub enum Command {
    Hello { deltas: bool, tools: bool, #[serde(skip_serializing_if = "none")] since: Option<u64>, #[serde(skip_serializing_if = "none")] epoch: Option<Text> },
    /// which chats are being looked at: no notices about them
    Watch { chat: Chat, chats: Vec<Chat>, visible: bool, quiet: bool },

    // ── chats ──
    Open { chat: Chat },
    Rename { chat: Chat, title: String },
    Pin { chat: Chat, on: bool },
    Mute { chat: Chat, on: bool },
    Delete { chat: Chat },
    Wipe,
    Find { q: String },
    /// what goes on in these chats, in a few words
    Tiles { chats: Vec<Chat> },
    /// how often the words stand in what the steps of a chat have printed
    Seek { chat: Chat, q: String },
    /// files that can be named with an `@`
    Paths { chat: Chat, project: Text, q: String },
    /// the questions that are kept, also those of a project
    Recipes { chat: Chat, project: Text, #[serde(flatten)] act: RecipeAct },
    /// the repository of a project. `against` is `work`, `branch` or `chat`: what the files are compared with.
    Git { chat: Chat, project: Text, against: Text, #[serde(flatten)] act: GitAct },
    /// chats of other agents on this computer
    Bring { #[serde(flatten)] act: BringAct },
    Fork { chat: Chat, id: Text },
    Project { chat: Chat, path: String },
    Trust { chat: Chat, on: bool },
    Mode { chat: Chat, mode: Mode },
    ToolDetail { chat: Chat, message: Text, step: Text },

    // ── a question and its answer ──
    Draft { text: String, files: Vec<Text> },
    Forget { path: Text },
    Paste,
    Send(Box<Send>),
    /// one question to several models, and what becomes of their answers
    Race { #[serde(flatten)] act: RaceAct },
    Edit { chat: Chat, id: Text, text: String },
    Retry { chat: Chat, id: Text },
    Stop { chat: Chat },
    Pause { chat: Chat },
    Resume { chat: Chat },
    Allow { chat: Chat, step: Text, allow: bool, #[serde(skip_serializing_if = "no")] terminal: bool, #[serde(skip_serializing_if = "no")] follow: bool },
    Answer { chat: Chat, step: Text, revision: u64, answers: Value, cancel: bool },
    Plan { chat: Chat, step: Text, revision: u64, digest: Text, choice: Text, #[serde(flatten)] more: PlanMore },
    ReplyDraft { chat: Chat, step: Text, revision: u64, draft: ReplyDraft },
    Limits { #[serde(skip_serializing_if = "none")] chat: Option<Chat>, #[serde(skip_serializing_if = "none")] steps: Maybe<u64>, #[serde(skip_serializing_if = "none")] minutes: Maybe<u64>, #[serde(skip_serializing_if = "none")] tokens: Maybe<u64>, #[serde(skip_serializing_if = "no")] reset: bool },
    Capabilities { chat: Chat, model: Text },
    /// `scope` is `chat`, `model` or `global`
    Effort { chat: Chat, model: Text, scope: Text, value: Option<Text> },
    Cache { chat: Chat, model: Text, on: bool },

    // ── how much fits ──
    Inspect(Box<Inspect>),
    ContextLimit { route: Text, input: Option<u64> },
    Compact { chat: Chat, keep: String, by: Text },
    CompactApply { chat: Chat, id: Text },
    CompactUndo { chat: Chat },
    CompactMode { mode: Text },

    // ── files ──
    Changes { chat: Chat, #[serde(skip_serializing_if = "none")] step: Option<Text> },
    /// the steps of a chat; with `frames` how files look around some of them, and with `back` the project goes to one
    Film { chat: Chat, #[serde(skip_serializing_if = "empty")] frames: Vec<Text>, #[serde(skip_serializing_if = "none")] back: Option<Text>, #[serde(skip_serializing_if = "no")] preview: bool, #[serde(skip_serializing_if = "no")] leave: bool },
    Undo { chat: Chat, #[serde(skip_serializing_if = "empty")] steps: Vec<Text>, #[serde(skip_serializing_if = "none")] step: Option<Text>, #[serde(skip_serializing_if = "empty")] places: Vec<u64>, #[serde(skip_serializing_if = "no")] preview: bool },
    Copies { #[serde(skip_serializing_if = "none")] days: Option<u64>, #[serde(rename = "limitBytes", skip_serializing_if = "none")] limit_bytes: Maybe<u64> },
    Export { chat: Chat, format: Text, output: bool, #[serde(skip_serializing_if = "no")] preview: bool, #[serde(skip_serializing_if = "none")] seal: Option<Text>, #[serde(skip_serializing_if = "none")] offset: Option<u64> },
    Handoff { chat: Chat },
    HandoffCreate { chat: Chat, text: String, model: Text },

    // ── a command in a terminal ──
    /// The user runs this by hand, in the folder of the chat.
    Shell { chat: Chat, command: String, model: Text },
    /// A shell of their own beside the chats. One with this id that is there already is only shown.
    ShellOpen { id: Text, at: Text, cols: u64, rows: u64 },
    ShellClose { id: Text },
    Terminal { chat: Chat, step: Text, #[serde(skip_serializing_if = "none")] top: Option<u64> },
    TerminalInput { chat: Chat, step: Text, data: String },
    TerminalSize { chat: Chat, step: Text, cols: u64, rows: u64 },

    // ── what it knows ──
    Instructions { chat: Chat, #[serde(skip_serializing_if = "none")] path: Option<Text>, #[serde(skip_serializing_if = "none")] hash: Option<Text>, #[serde(skip_serializing_if = "none")] choice: Option<Text> },
    Skills { chat: Chat, #[serde(skip_serializing_if = "none")] id: Option<Text>, #[serde(skip_serializing_if = "none")] path: Option<Text>, #[serde(skip_serializing_if = "none")] hash: Option<Text>, #[serde(skip_serializing_if = "none")] choice: Option<Text> },
    Memory { chat: Chat, #[serde(flatten)] act: MemoryAct },
    Profiles { chat: Chat, model: Text, #[serde(skip_serializing_if = "none")] id: Option<Text>, #[serde(skip_serializing_if = "none")] seal: Option<Text>, #[serde(skip_serializing_if = "no")] preview: bool },
    ProfileSave { chat: Chat, profile: Value },
    ProfileDrop { chat: Chat, id: Text },

    // ── what runs beside it ──
    Verify { chat: Chat, #[serde(flatten)] act: CheckAct },
    Hooks { chat: Chat, #[serde(flatten)] act: HookAct },
    Schedules { chat: Chat, #[serde(flatten)] act: JobAct },
    Mcp { chat: Chat, #[serde(flatten)] act: ServerAct },
    Workers { #[serde(skip_serializing_if = "none")] chat: Option<Chat>, #[serde(flatten)] set: WorkersSet },
    /// `act` is `take` or `drop`
    Helper { chat: Chat, message: Text, step: Text, worker: usize, act: Text },

    // ── settings ──
    Model { #[serde(skip_serializing_if = "none")] chat: Option<Chat>, model: Text },
    Image { model: Text },
    Look { model: Text },
    Star { model: Text, on: bool },
    Provider(ProviderSet),
    Check(ProviderSet),
    ProviderDrop { id: Text },
    Fetch { id: Text },
    ModelAdd { id: Text, model: Text },
    ModelDrop { id: Text, model: Text },
    Alias { id: Option<Text>, #[serde(skip_serializing_if = "none")] name: Option<Text>, #[serde(skip_serializing_if = "none")] model: Option<Text> },
    AliasDrop { id: Text },
    Xvii { #[serde(skip_serializing_if = "no")] add: bool },
    Doctor { network: bool },
    /// What could be asked now. With `used` one of them was clicked, and nothing comes back.
    Ideas { #[serde(skip_serializing_if = "none")] used: Option<Text> },
    Notify { on: bool },
    /// What all answers have used, the sums for so many days back. `month` is a limit, and with `stop` nothing new
    /// begins once it is reached.
    Spending { #[serde(skip_serializing_if = "none")] days: Option<u64>, #[serde(skip_serializing_if = "none")] month: Maybe<f64>, #[serde(skip_serializing_if = "none")] stop: Option<bool> },
    Web(WebSet),
    Fence(FenceSet),
    /// `skip`: no step is asked for, anywhere. `follow`: `ask`, `auto` or `off`.
    Access { #[serde(skip_serializing_if = "none")] skip: Option<bool>, #[serde(skip_serializing_if = "none")] follow: Option<Text> },
    Link(LinkAct),
    /// what is open beside a chat, and the settings; `get` loads `obscura`, `axe` or `x86sim`
    Screens { chat: Chat, draft: Text, #[serde(skip_serializing_if = "none")] project: Option<Text>, #[serde(skip_serializing_if = "none")] set: Option<ScreensSet>, #[serde(skip_serializing_if = "none")] get: Option<Text> },
    Screen { #[serde(flatten)] act: SceneAct },

    // ── a few words, without a chat ──
    Quick { id: Text, act: Text, text: String, #[serde(skip_serializing_if = "none")] own: Option<String> },
    QuickStop,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Send {
    pub chat: Chat,
    pub text: String,
    pub files: Vec<Text>,
    /// `window`, `screenshot`, `clipboard`, `selection`…
    pub with: Vec<Text>,
    /// What is in the clipboard, when the window has read it. Without it the engine looks by itself.
    #[serde(skip_serializing_if = "none")]
    pub clip: Option<String>,
    pub model: Text,
    /// files outside the project that were picked by hand, their names stand in the text
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<Text>,
    /// the folder a new chat works in
    #[serde(skip_serializing_if = "none")]
    pub project: Option<Text>,
    /// it goes on after what runs now
    pub followup: bool,
    #[serde(skip_serializing_if = "none")]
    pub mode: Option<Mode>,
    #[serde(skip_serializing_if = "none")]
    pub effort: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub window: Option<Window>,
    /// What a new chat was called while it was not written yet: what was opened beside it stays with it.
    #[serde(skip_serializing_if = "none")]
    pub draft: Option<Text>,
    /// things on a screen that were pointed at
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pointed: Vec<Pointed>,
}
/// Words that go along with a question under a name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Pointed {
    pub name: Text,
    pub text: Text,
    /// its picture, which is among the files as well
    pub path: Text,
}
/// The window that was in front.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Window {
    pub app: Text,
    pub title: Text,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Inspect {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub named: Vec<Text>,
    pub seq: u64,
    pub chat: Chat,
    pub model: Text,
    pub text: String,
    pub files: Vec<Text>,
    pub with: Vec<Text>,
    pub effort: Text,
    #[serde(skip_serializing_if = "none")]
    pub mode: Option<Mode>,
    /// the server counts, instead of this computer
    pub exact: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PlanMore {
    #[serde(skip_serializing_if = "none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "none")]
    pub plan: Option<Value>,
    #[serde(skip_serializing_if = "none")]
    pub mode: Option<Mode>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkersSet {
    #[serde(skip_serializing_if = "none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub isolate: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub mode: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub model: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub role: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub parallel: Option<u64>,
    #[serde(skip_serializing_if = "none")]
    pub share: Option<u64>,
}
/// Without `key` the one that is there stays.
#[derive(Clone, Default, PartialEq, Serialize)]
pub struct ProviderSet {
    pub id: Option<Text>,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Text,
    pub url: String,
    #[serde(skip_serializing_if = "none")]
    pub key: Option<String>,
}
impl std::fmt::Debug for ProviderSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSet")
            .field("id", &self.id)
            .field("url", &self.url)
            .field("key", &self.key.as_ref().map(|_| "…"))
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WebSet {
    #[serde(skip_serializing_if = "none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub search: Option<Text>,
    #[serde(skip_serializing_if = "none")]
    pub searx: Option<String>,
    #[serde(skip_serializing_if = "no")]
    pub check: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FenceSet {
    #[serde(skip_serializing_if = "none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub net: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub open: Option<String>,
    #[serde(skip_serializing_if = "none")]
    pub write: Option<bool>,
    #[serde(skip_serializing_if = "none")]
    pub close: Option<Text>,
}
#[derive(Clone, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum LinkAct {
    Start {
        server: String,
        invite: String,
    },
    Join {
        code: String,
    },
    Code,
    Name {
        name: String,
    },
    Now,
    Stop,
    Erase,
    #[serde(untagged)]
    Tell {},
}
impl std::fmt::Debug for LinkAct {
    // an invite and a code open doors
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LinkAct")
    }
}

/// Acts of a panel. `Look` only asks how things are.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
#[rustfmt::skip]
pub enum MemoryAct {
    /// with `id` in the place of that fact
    Save { scope: Text, text: String, #[serde(skip_serializing_if = "none")] id: Option<Text> },
    Change { scope: Text, #[serde(skip_serializing_if = "none")] id: Option<Text>, #[serde(skip_serializing_if = "none")] pinned: Option<bool>, #[serde(skip_serializing_if = "none")] off: Option<bool>, #[serde(skip_serializing_if = "none")] drop: Option<bool>, #[serde(skip_serializing_if = "none")] mode: Option<Text> },
    Private { on: bool },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum CheckAct {
    Save {
        check: Value,
    },
    Drop {
        id: Text,
    },
    Run {
        ids: Vec<Text>,
    },
    Stop,
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum RecipeAct {
    /// `was` is its name from before, empty for a new one
    Save {
        was: Text,
        name: Text,
        about: Text,
        text: Text,
        fresh: bool,
    },
    Drop {
        name: Text,
    },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum BringAct {
    /// a copy of these as chats of ours
    Take { ids: Vec<Text> },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum RaceAct {
    /// 2 to 4 different ones, each answers in a chat of its own
    Start {
        models: Vec<Text>,
        #[serde(flatten)]
        send: Box<Send>,
    },
    /// This one goes on, the others go. Without `files` the project stays as it is.
    Take { chat: Chat, files: bool },
    /// this one goes
    Drop { chat: Chat },
    /// all of them go
    End { chat: Chat },
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum GitAct {
    /// how one file has changed, with all of its lines when it is `whole`
    Diff {
        path: Text,
        from: Text,
        whole: bool,
    },
    /// these files as they were shown, and nothing else
    Commit {
        files: Vec<crate::Changed>,
        message: String,
    },
    Push,
    Pull,
    Fetch,
    Switch {
        name: Text,
        new: bool,
    },
    /// the quick model finds the message for these files, or the words for a `request` to merge the branch
    Word {
        files: Vec<crate::Changed>,
        request: bool,
    },
    /// the address of the page where a request to merge is made
    Request {
        title: String,
        body: String,
    },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum HookAct {
    Save {
        hook: Value,
    },
    Drop {
        id: Text,
        seal: Text,
    },
    On {
        id: Text,
        seal: Text,
    },
    Off {
        id: Text,
        seal: Text,
    },
    Test {
        id: Text,
        seal: Text,
    },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
pub enum JobAct {
    Save {
        job: Value,
    },
    Drop {
        id: Text,
        seal: Text,
    },
    On {
        id: Text,
        seal: Text,
    },
    Off {
        id: Text,
        seal: Text,
    },
    Skip {
        id: Text,
        seal: Text,
        on: bool,
    },
    Run {
        id: Text,
        seal: Text,
    },
    #[serde(untagged)]
    Look {},
}
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "lowercase")]
#[rustfmt::skip]
pub enum ServerAct {
    Save { server: Value },
    Look { id: Text },
    /// `off` are the tools that are left out
    On { id: Text, seal: Text, tools: Vec<Value>, off: Vec<Text> },
    Off { id: Text },
    Drop { id: Text },
    #[serde(untagged)]
    Tell {},
}

impl Command {
    /// One line. `req` makes the engine say `ack`, and never do the same twice.
    pub fn line(&self, req: Option<&str>) -> String {
        let mut v = serde_json::to_value(self).expect("a command is plain data");
        if let Some(req) = req {
            v["req"] = req.into()
        }
        let mut line = v.to_string();
        line.push('\n');
        line
    }
}
/// The rows of a half written answer as the engine takes them.
pub fn answers(rows: impl IntoIterator<Item = (Text, Given, bool)>) -> Value {
    rows.into_iter()
        .map(|(id, given, skipped)| {
            let mut v = serde_json::json!({"id": id, "selected": given.selected});
            if !given.other.trim().is_empty() {
                v["other"] = given.other.trim().into()
            }
            if skipped {
                v["skipped"] = true.into()
            }
            v
        })
        .collect()
}
/// A way to work as the engine takes it.
pub fn profile(p: &Profile) -> Value {
    let mut v = serde_json::json!({"id": p.id, "name": p.name, "limits": {}});
    if let Some(m) = p.mode {
        v["mode"] = m.word().into()
    }
    let words = [
        ("model", &p.model),
        ("effort", &p.effort),
        ("compact", &p.compact),
        ("workers", &p.workers),
    ];
    for (name, word) in words {
        if !word.is_empty() {
            v[name] = Value::from(&**word)
        }
    }
    let l = p.limits.clone().unwrap_or_default();
    for (name, n) in [
        ("steps", l.steps),
        ("minutes", l.minutes),
        ("tokens", l.tokens),
    ] {
        if let Some(n) = n {
            v["limits"][name] = n.into()
        }
    }
    let list = |all: &[Text]| all.iter().map(|t| Value::from(&**t)).collect::<Value>();
    if let Some(tools) = &p.tools {
        v["tools"] = list(tools)
    }
    if !p.skills.is_empty() {
        v["skills"] = list(&p.skills)
    }
    v
}
macro_rules! asks {
    ($($t:ident $v:ident),*) => {$(
        impl Default for $t {
            fn default() -> Self {
                $t::$v {}
            }
        }
    )*};
}
asks!(LinkAct Tell, MemoryAct Look, CheckAct Look, HookAct Look, RecipeAct Look, BringAct Look, JobAct Look, ServerAct Tell);
