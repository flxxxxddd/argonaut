//! A chat: what was said in it, and every step of an answer.
use std::{collections::BTreeMap, sync::Arc};

use serde_json::Value;

use crate::Text;

word! {
    /// What a chat does right now.
    pub enum Does {
        #[default]
        Nothing = "",
        Thinks = "thinks",
        Writes = "writes",
        Runs = "runs",
        /// a step waits for a yes or a no
        Asks = "asks",
        Question = "question",
        Plan = "plan",
    }
    pub enum Mode {
        /// it reads, writes and runs, and asks before it does
        #[default]
        Agent = "agent",
        /// only words
        Chat = "chat",
        /// it looks around in the project and changes nothing
        Ask = "ask",
        /// it makes a plan first
        Plan = "plan",
        /// it goes on by itself inside of what is allowed
        Autonomous = "autonomous",
        /// it asks nothing and stays behind the fence, until the login ends
        Free = "free",
    }
    pub enum Role {
        #[default]
        Assistant = "assistant",
        User = "user",
    }
    pub enum Kind {
        #[default]
        Text = "text",
        Thinking = "thinking",
        Tool = "tool",
    }
    /// How a step is.
    pub enum State {
        #[default]
        Done = "done",
        /// it waits for a yes
        Ask = "ask",
        /// it waits for an answer
        Question = "question",
        Running = "running",
        Refused = "refused",
        Stopped = "stopped",
    }
}

wire! {
    /// A row in the list of chats.
    pub struct Row {
        pub id: Text,
        pub title: Text,
        pub updated: u64,
        pub model: Text,
        pub count: u64,
        pub busy: bool,
        pub asks: bool,
        pub pinned: bool,
        /// the folder it works in
        pub project: Text,
        /// the other computer that has written last
        pub from: Text,
        /// the question it answers together with others
        pub race: Text,
    }
    /// What goes on in a chat, in a few words.
    pub struct Tile {
        pub chat: Text,
        pub does: Does,
        /// the step that is done or asked for: what it is for, and the thing itself
        pub step: Text,
        pub why: Text,
        pub what: Text,
        /// all of what is asked for is in `what`, and it is nothing unusual
        pub brief: bool,
        /// the end of what was said
        pub last: Text,
        pub error: Text,
        pub steps: u64,
        /// when the answer has begun, and how long it has taken
        pub at: Option<u64>,
        pub took: Option<f64>,
    }
    /// A whole chat.
    pub struct Dialog {
        pub id: Text,
        pub messages: Vec<Arc<Message>>,
        pub model: Text,
        pub trusted: bool,
        pub project: Text,
        pub parent: Option<Parent>,
        pub mode: Mode,
        /// `auto`, `local` or `manual`, when this chat has its own way to get shorter
        pub compact: Text,
        pub view: Option<View>,
        pub workers: Text,
        pub mute: bool,
        pub reply: Option<Reply>,
        pub race: Option<Racing>,
    }
    /// One of several chats with the same question, each with another model. One of them is taken.
    pub struct Racing {
        pub id: Text,
        /// the chat where it was asked; empty for a new one
        pub of: Text,
        /// its place among them, from 0, and how many there were
        pub at: usize,
        pub n: usize,
        /// how the chat works once it is taken
        pub mode: Mode,
        /// it has a copy of the project for itself
        pub copy: bool,
    }
    pub struct Parent {
        pub chat: Text,
        pub message: Text,
    }
    /// The shortened start of a chat, as the model sees it.
    pub struct View {
        pub id: Text,
        pub at: u64,
        /// `model` or `local`
        pub method: Text,
        pub model: Text,
        pub spent: Option<Usage>,
        pub keep: Text,
        pub before: u64,
        pub after: u64,
        pub digest: Text,
        pub covered: u64,
        pub results: u64,
        pub paid: bool,
        pub error: Text,
        pub chat: Text,
        /// the pieces it is made of, if it was told in pieces
        pub layers: Vec<Layer>,
    }
    /// Some earlier turns, told by a quick model.
    pub struct Layer {
        pub id: Text,
        pub title: Text,
        /// 3 is what later work rests on, 1 is small talk
        pub weight: u64,
        /// how much of it the model sees: 0 all, 1 a brief, 2 one line, 3 nothing
        pub level: u64,
        pub messages: u64,
    }
    /// An answer to a question of the agent that is not sent yet.
    pub struct Reply {
        pub step: Text,
        pub revision: u64,
        pub draft: ReplyDraft,
    }
    pub struct Message {
        pub id: Text,
        pub role: Role,
        pub at: u64,
        // of the user
        pub text: Text,
        pub files: Vec<File>,
        pub context: Vec<Context>,
        pub mode: Option<Mode>,
        /// the plan this message has approved
        pub plan: Option<Approved>,
        /// the other models that were asked, when the answer of this one was taken
        pub beat: Vec<Beaten>,
        // of the agent
        pub parts: Vec<Arc<Part>>,
        pub model: Text,
        pub name: Text,
        pub took: Option<f64>,
        /// what it does right now, while it does
        pub busy: Text,
        pub wait: Text,
        pub note: Text,
        pub error: Text,
        /// why it has ended early: `paused`, `steps`, `time`, `tokens`, `repeat`, `scope`, `boundary`
        pub halt: Text,
        pub cut: bool,
        pub auto: bool,
        pub effort: Effort,
        pub run: Option<Run>,
        pub receipt: Option<Usage>,
        pub unsent: Vec<Arc<Message>>,
        pub queued: Vec<Arc<Message>>,
        /// what has changed on the screen with this answer
        pub seen: Option<crate::Seen>,
    }
    pub struct Beaten {
        pub model: Text,
        pub took: Option<f64>,
    }
    pub struct File {
        pub path: Text,
        pub name: Text,
        /// `image`, `text`, `pdf`, `other`…
        pub kind: Text,
        pub size: u64,
    }
    /// What went along with a question.
    pub struct Context {
        pub name: Text,
        /// where it is, when it is a file that was named
        pub at: Text,
        pub text: Text,
        /// something on a screen that was pointed at
        pub point: bool,
    }
    pub struct Approved {
        pub revision: u64,
        pub digest: Text,
    }
    /// One execution of the agent. `seq` grows with every change of its message.
    pub struct Run {
        pub id: Text,
        pub turn: Text,
        pub seq: u64,
        pub updated: u64,
        pub steps: u64,
        pub ended: Option<u64>,
        /// why the notice of its end was not shown
        pub untold: Text,
    }
    /// How hard the model was told to think.
    pub struct EffortSent {
        pub policy: Text,
        pub from: Text,
        pub sent: Text,
        pub source: Text,
        pub reason: Text,
    }
    /// One piece of an answer: words, a thought or a step.
    pub struct Part {
        #[serde(rename = "type")]
        pub kind: Kind,
        pub text: Text,
        pub id: Text,
        /// the tool; a plain command has none
        pub name: Text,
        pub state: State,
        pub command: Text,
        pub root: bool,
        pub why: Text,
        /// `true` when the arguments were left out, see `tool-detail`
        pub args: Value,
        pub lazy: bool,
        pub output: Text,
        /// an edit before it is written, and after
        pub diff: Text,
        pub code: Option<i64>,
        pub at: u64,
        /// milliseconds, when its work has started
        pub began: Option<u64>,
        /// seconds
        pub took: Option<f64>,
        pub since: Option<f64>,
        pub base: Text,
        pub project: Text,
        pub budget: Option<u64>,
        pub fact: Text,
        /// `inside` or `outside` of the fence
        pub place: Text,
        /// it has asked to be let out
        pub outside: bool,
        /// why it is not inside
        pub unfenced: Text,
        /// why reading is asked for: `outside` of the project, or a file that may hold `keys`
        pub reach: Text,
        /// a trusted chat does it without a question
        pub plain: bool,
        /// the project it works in, when that is another one than that of the chat
        pub elsewhere: Text,
        /// the project of the chat after it
        pub moved: Text,
        pub terminal: bool,
        pub change: Option<Change>,
        /// what a command has done to files
        pub changed: Option<Left>,
        pub answer: Option<Answer>,
        pub revisions: Vec<Plan>,
        pub workers: Vec<Worker>,
        pub links: Vec<Link>,
        pub page: Option<Page>,
        /// the screen it works on, and what it does there
        pub screen: Text,
        pub act: Text,
        pub shots: Vec<crate::SceneShot>,
        pub video: Text,
        /// whose page it is, when that is asked for
        pub host: Text,
        /// a server or a program behind the fence, which goes on after the step
        pub serves: bool,
    }
    pub struct Left {
        /// some of them by their names
        pub files: Vec<LeftFile>,
        pub count: u64,
        /// so many of these have no copy
        pub more: u64,
    }
    pub struct LeftFile {
        pub path: Text,
        pub added: u64,
        pub removed: u64,
    }
    /// What an edit does to a file.
    pub struct Change {
        pub path: Text,
        pub shown: Text,
        pub added: u64,
        pub removed: u64,
        pub new: bool,
        pub outside: bool,
    }
    /// What the user has answered to a question or a plan.
    pub struct Answer {
        pub choice: Text,
        pub revision: u64,
        pub text: Text,
        pub note: Text,
        pub cancelled: bool,
        pub answers: Vec<Answered>,
    }
    pub struct Answered {
        pub id: Text,
        pub selected: Vec<Text>,
        pub labels: Vec<Text>,
        pub other: Text,
        pub skipped: bool,
    }
    pub struct Link {
        pub url: Text,
        pub title: Text,
    }
    pub struct Page {
        pub url: Text,
        pub title: Text,
        /// the address was known from the talk
        pub near: bool,
    }
    /// A helper of the agent.
    pub struct Worker {
        pub title: Text,
        pub task: Text,
        /// `explore`, `review` or `implement`
        pub role: Text,
        pub model: Text,
        /// `waits`, `works`, `done`, `stopped`, `failed`
        pub state: Text,
        pub steps: u64,
        pub files: Vec<Text>,
        /// the folder with its edits
        pub tree: Text,
        pub doing: Text,
        pub partial: bool,
        pub tokens: Option<u64>,
        pub report: Text,
        pub diff: Text,
        pub settled: Option<Settled>,
    }
    /// What became of the edits of a helper.
    pub struct Settled {
        /// `taken` or `dropped`
        pub how: Text,
        pub at: u64,
        pub files: Vec<Text>,
    }
    pub struct Plan {
        pub goal: Text,
        pub steps: Vec<PlanStep>,
        pub assumptions: Vec<Text>,
        pub alternatives: Vec<Text>,
        pub risks: Vec<Text>,
        pub verification: Vec<Text>,
        pub unresolved: Vec<Text>,
        pub rollback: Text,
        pub rationale: Text,
        pub next: Text,
        /// the folder it is about
        pub scope: Text,
        pub revision: u64,
        pub digest: Text,
        pub base: BTreeMap<String, Value>,
    }
    pub struct PlanStep {
        pub id: Text,
        pub text: Text,
        pub files: Vec<Text>,
        pub after: Vec<Text>,
    }
    pub struct Questions {
        pub why: Text,
        pub revision: u64,
        pub questions: Vec<Question>,
    }
    pub struct Question {
        pub id: Text,
        pub title: Text,
        /// `single`, `multiple` or `text`
        #[serde(rename = "type")]
        pub kind: Text,
        pub required: bool,
        pub min: Option<u64>,
        pub max: Option<u64>,
        pub allow_other: bool,
        pub options: Vec<Choice>,
    }
    pub struct Choice {
        pub id: Text,
        pub label: Text,
        pub description: Text,
        pub recommended: bool,
    }
    pub struct Todo {
        pub id: Text,
        pub text: Text,
        /// `open`, `active`, `done` or `failed`
        pub state: Text,
    }
    pub struct TodoList {
        pub items: Vec<Todo>,
    }
    /// What requests have used, as the server has reported it.
    pub struct Usage {
        pub attempts: u64,
        pub incomplete: u64,
        pub route: Option<Route>,
        pub reported: Option<Tokens>,
        pub samples: Option<Tokens>,
        #[serde(rename = "cacheHitRatio")]
        pub cache_hit_ratio: Option<f64>,
        pub stopped: bool,
        pub cost: Option<Cost>,
        pub searches: u64,
        #[serde(rename = "untrackedRuns")]
        pub untracked_runs: u64,
        pub last: Option<LastRequest>,
    }
    pub struct Route {
        pub provider: Text,
        pub model: Text,
    }
    pub struct Tokens {
        pub input: Option<u64>,
        pub output: Option<u64>,
        pub cached: Option<u64>,
        pub writes: Option<u64>,
        pub reasoning: Option<u64>,
    }
    pub struct Cost {
        pub currency: Text,
        pub source: Text,
        pub amount: Option<Text>,
        pub savings: Option<Text>,
    }
    pub struct LastRequest {
        pub context: Option<Weight>,
        pub usage: Option<Tokens>,
    }
    /// How much of a model a request fills.
    pub struct Weight {
        pub provider: Text,
        pub model: Text,
        pub path: Text,
        pub bytes: u64,
        #[serde(rename = "breakdownBytes")]
        pub breakdown_bytes: BTreeMap<String, u64>,
        pub estimate: Option<u64>,
        pub floor: Option<u64>,
        pub media: u64,
        pub method: Text,
        #[serde(rename = "limitSource")]
        pub limit_source: Text,
        #[serde(rename = "limitFetched")]
        pub limit_fetched: Option<u64>,
        #[serde(rename = "limitStale")]
        pub limit_stale: bool,
        #[serde(rename = "ownerInput")]
        pub owner_input: Option<u64>,
        pub window: Option<u64>,
        #[serde(rename = "inputLimit")]
        pub input_limit: Option<u64>,
        #[serde(rename = "outputLimit")]
        pub output_limit: Option<u64>,
        pub reserve: Option<u64>,
        pub margin: Option<u64>,
        pub usable: Option<u64>,
        pub free: Option<i64>,
        #[serde(rename = "estimatedInputCost")]
        pub estimated_input_cost: Option<Text>,
        pub pricing: Option<Pricing>,
    }
    pub struct Pricing {
        pub currency: Text,
        pub unit: Text,
        pub input: Text,
        pub output: Text,
        pub cache_read: Text,
        pub cache_write: Text,
        pub source: Text,
        pub fetched: u64,
    }
}
/// Old chats have only the word, newer ones all of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effort(pub EffortSent);
impl<'de> serde::Deserialize<'de> for Effort {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Effort(match Value::deserialize(d)? {
            Value::String(s) => EffortSent {
                policy: s.as_str().into(),
                sent: s.as_str().into(),
                ..Default::default()
            },
            v => crate::read(v),
        }))
    }
}

/// Answers by the id of the question.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ReplyDraft {
    /// the question that is shown
    pub at: usize,
    pub rows: BTreeMap<String, Given>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Given {
    pub selected: Vec<Text>,
    pub other: Text,
}

impl Message {
    pub fn asks(&self) -> Option<&Arc<Part>> {
        self.parts.iter().find(|p| p.state == State::Ask)
    }
    pub fn question(&self) -> Option<&Arc<Part>> {
        self.parts.iter().find(|p| p.state == State::Question)
    }
    /// What it has said, without thoughts and steps.
    pub fn said(&self) -> String {
        let texts: Vec<_> = self
            .parts
            .iter()
            .filter(|p| p.kind == Kind::Text && !p.text.is_empty())
            .map(|p| &*p.text)
            .collect();
        texts.join("\n\n")
    }
}
impl Part {
    /// The arguments as what they should be; a lazy step has none.
    pub fn read<T: serde::de::DeserializeOwned + Default>(&self) -> T {
        serde_json::from_value(self.args.clone()).unwrap_or_default()
    }
    pub fn arg(&self, name: &str) -> &str {
        self.args[name].as_str().unwrap_or_default()
    }
    /// The arguments were left out, `tool-detail` brings them.
    pub fn short(&self) -> bool {
        self.lazy || self.args == Value::Bool(true)
    }
    pub fn over(&self) -> bool {
        matches!(self.state, State::Done | State::Refused | State::Stopped)
    }
}
