//! What the panels beside a chat ask for, and the news that go with them.
use std::{collections::BTreeMap, sync::Arc};

use serde_json::Value;

use crate::{Limits, Message, Mode, Part, Text, Usage, View, Weight};

wire! {
    // ── knowledge ──
    pub struct Instructions {
        pub chat: Text,
        pub rows: Vec<Instruction>,
    }
    /// A file of rules in the project. It counts for its hash only.
    pub struct Instruction {
        pub path: Text,
        pub hash: Text,
        pub bytes: u64,
        pub tokens: u64,
        pub text: Text,
        /// `new`, `once`, `trusted`, `changed`, `refused` or `ignored`
        pub state: Text,
        pub scope: Text,
        pub reason: Text,
    }
    pub struct Skills {
        pub chat: Text,
        pub rows: Vec<Skill>,
    }
    pub struct Skill {
        pub id: Text,
        pub name: Text,
        pub description: Text,
        /// `built in`, `yours` or `project`
        pub source: Text,
        pub text: Text,
        pub state: Text,
        pub version: Text,
        pub on: bool,
        pub pinned: bool,
        pub tokens: u64,
        pub path: Text,
        pub hash: Text,
        pub conflict: Text,
        pub reason: Text,
    }
    pub struct Memory {
        pub chat: Text,
        pub root: Text,
        pub private: bool,
        pub global: Option<Store>,
        pub project: Option<Store>,
    }
    pub struct Store {
        /// `auto`, `ask` or `off`
        pub mode: Text,
        pub facts: Vec<Fact>,
    }
    pub struct Fact {
        pub id: Text,
        pub key: Text,
        pub text: Text,
        pub at: u64,
        pub learned: bool,
        pub evidence: Text,
        pub checked: u64,
        pub used: bool,
        pub pinned: bool,
        pub off: bool,
        pub stale: bool,
    }
    pub struct Profiles {
        pub chat: Text,
        pub rows: Vec<Profile>,
        pub change: Option<ProfileChange>,
    }
    pub struct Profile {
        pub id: Text,
        pub name: Text,
        pub mode: crate::config::Way,
        pub model: Text,
        pub effort: Text,
        pub compact: Text,
        pub workers: Text,
        pub template: bool,
        pub edited: bool,
        pub limits: Option<Limits>,
        pub skills: Vec<Text>,
        pub tools: Option<Vec<Text>>,
    }
    /// What a profile would change in this chat.
    pub struct ProfileChange {
        pub id: Text,
        pub seal: Text,
        pub done: bool,
        pub missing: Vec<Text>,
        pub rows: Vec<ProfileRow>,
    }
    pub struct ProfileRow {
        pub what: Text,
        pub from: Value,
        pub to: Value,
    }

    // ── checks, hooks, plans in time, tool servers ──
    pub struct Verify {
        pub root: Text,
        pub rows: Vec<Check>,
        pub offers: Vec<Check>,
        pub revision: Text,
    }
    pub struct Check {
        pub id: Text,
        pub label: Text,
        pub argv: Vec<Text>,
        pub dir: Text,
        pub timeout: u64,
        pub edits: bool,
        pub running: bool,
        pub last: Option<Checked>,
    }
    pub struct Checked {
        /// `passed`, `failed`, `broken` or `stopped`
        pub state: Text,
        pub code: Option<i64>,
        pub seconds: Option<f64>,
        pub at: u64,
        pub output: Text,
        /// the project has changed since
        pub stale: bool,
        /// it has changed files itself
        pub changed: bool,
    }
    pub struct Learned {
        pub chat: Text,
        pub root: Text,
        pub fact: Text,
    }
    pub struct Hooks {
        pub rows: Vec<Hook>,
        pub events: Vec<Text>,
        pub log: Vec<Hooked>,
    }
    pub struct Hook {
        pub id: Text,
        pub event: Text,
        pub argv: Vec<Text>,
        pub timeout: u64,
        pub blocking: bool,
        pub tools: Vec<Text>,
        pub on: bool,
        /// `on`, `off` or `review`
        pub state: Text,
        pub seal: Text,
        pub approved: Text,
    }
    pub struct Hooked {
        pub hook: Text,
        pub event: Text,
        pub id: Text,
        pub at: u64,
        pub code: Option<i64>,
        pub seconds: Option<f64>,
        pub output: Text,
    }
    pub struct Schedules {
        pub rows: Vec<Job>,
        /// only the engine that runs on its own keeps the time
        pub works: bool,
        pub profiles: Vec<Profile>,
    }
    pub struct Job {
        pub id: Text,
        pub title: Text,
        pub prompt: Text,
        pub when: When,
        pub limits: Option<Limits>,
        pub profile: Text,
        pub project: Text,
        pub model: Text,
        pub tools: Vec<Text>,
        pub preview: Option<u64>,
        pub resolved: Text,
        pub seal: Text,
        pub approved: Text,
        pub next: Option<u64>,
        pub on: bool,
        /// the next time is left out
        pub skip: bool,
        /// after this it asks no more
        pub expires: Option<u64>,
        pub last: Option<JobRun>,
    }
    pub struct JobRun {
        pub at: u64,
        pub state: Text,
        pub chat: Text,
    }
    pub struct Servers {
        pub rows: Vec<ToolServer>,
    }
    /// A program that brings tools of its own.
    pub struct ToolServer {
        pub id: Text,
        pub argv: Vec<Text>,
        pub env: Vec<Text>,
        pub on: bool,
        pub active: bool,
        pub tools: Vec<ServerTool>,
        pub off: Vec<Text>,
    }
    pub struct ServerLook {
        pub id: Text,
        pub seal: Text,
        pub error: Text,
        pub tools: Option<Vec<Value>>,
    }
    pub struct ServerTool {
        pub name: Text,
        pub description: Text,
    }
    pub struct Copies {
        pub count: u64,
        pub bytes: u64,
        pub gone: u64,
        #[serde(rename = "limitBytes")]
        pub limit_bytes: Option<u64>,
        pub error: Text,
    }

    // ── files ──
    pub struct Changes {
        pub chat: Text,
        pub rows: Vec<Edit>,
        pub undo: Option<Undone>,
        pub places: Option<Places>,
    }
    /// One edit of a file by the agent.
    pub struct Edit {
        pub step: Text,
        pub path: Text,
        pub existed: bool,
        pub added: u64,
        pub removed: u64,
        pub at: u64,
        pub state: Text,
        /// `applied`, `conflict` or `undone`
        pub now: Text,
        /// the command that has done it, when it was no step of its own, or `undo`, `race`, `helper` and `back:SHOT`
        pub by: Text,
        pub undone_at: Option<u64>,
    }
    pub struct Undone {
        pub preview: bool,
        pub rows: Vec<UndoRow>,
    }
    pub struct UndoRow {
        pub step: Text,
        pub path: Text,
        /// `ready`, `conflict`, `undone` or `failed`
        pub result: Text,
        pub error: Text,
    }
    /// The places of one edit, each can be taken back alone.
    pub struct Places {
        pub step: Text,
        pub rows: Vec<PlaceRow>,
        pub undo: Option<PlacesUndo>,
        pub error: Text,
    }
    pub struct PlaceRow {
        pub index: u64,
        pub diff: Text,
    }
    pub struct PlacesUndo {
        pub step: Text,
        pub places: u64,
        pub diff: Text,
        pub preview: bool,
    }
    pub struct Exported {
        pub chat: Text,
        pub path: Text,
    }
    pub struct ExportPreview {
        pub chat: Text,
        pub format: Text,
        pub output: bool,
        pub seal: Text,
        pub text: Text,
        pub offset: u64,
        pub end: u64,
        pub bytes: u64,
        pub error: Text,
    }
    pub struct Handoff {
        pub chat: Text,
        pub text: Text,
        pub tokens: u64,
        pub model: Text,
        pub at: u64,
        pub active: bool,
        pub created: bool,
        pub error: Text,
    }

    // ── what a request weighs ──
    pub struct Inspection {
        pub seq: u64,
        pub chat: Text,
        pub route: Text,
        pub trusted: bool,
        pub destination: Text,
        pub mode: Text,
        pub effort: crate::Effort,
        pub view: Option<View>,
        /// pieces of the earlier part that are told and wait until room gets short
        pub ready: u64,
        pub draft: bool,
        pub usage: Option<Used>,
        pub tools: Vec<ToolShown>,
        pub guidance: Text,
        pub clipped: bool,
        pub context: Option<Weight>,
        pub partial: bool,
        pub sources: Vec<Source>,
        pub stale: bool,
        pub error: Text,
    }
    pub struct Used {
        pub chat: Text,
        pub run: Option<Usage>,
        pub conversation: Option<Usage>,
        /// titles and the shortening
        pub service: Option<Usage>,
        pub quick: Option<Usage>,
    }
    pub struct ToolShown {
        pub name: Text,
        pub fields: Vec<Text>,
    }
    pub struct Source {
        pub name: Text,
        /// `capture`, `text`, `image`, `other`, `file`, `result`
        pub kind: Text,
        /// `included`, `omitted`, `local` or `blocked`
        pub status: Text,
        pub reason: Text,
        pub draft: bool,
        pub size: Option<u64>,
        pub index: Option<u64>,
        pub message: Text,
        pub step: Text,
    }
    /// How hard a model can think, and how hard it will.
    pub struct Thinking {
        pub chat: Text,
        pub route: Text,
        pub record: Dial,
        pub next: crate::EffortSent,
        pub saved: SavedEffort,
        pub cache: Cache,
    }
    pub struct Dial {
        /// `enum`, `token_budget` or `none`
        pub control: Text,
        /// `supported`, `unsupported` or `unknown`
        pub status: Text,
        pub source: Text,
        pub values: Vec<Text>,
        pub default: Text,
        pub min: Option<u64>,
        pub max: Option<u64>,
        pub stale: bool,
        pub fetched: Option<u64>,
    }
    pub struct SavedEffort {
        pub chat: Text,
        pub model: Text,
        pub global: Text,
        pub roles: BTreeMap<String, Text>,
    }
    pub struct Cache {
        pub possible: bool,
        pub on: bool,
        pub refused: bool,
    }
    pub struct LimitsNow {
        pub chat: Text,
        pub now: Limits,
        pub own: Option<Limits>,
    }

    // ── news ──
    pub struct Delta {
        pub chat: Text,
        /// parts before this one stay
        pub from: usize,
        pub previous: Option<u64>,
        pub parts: Vec<Arc<Part>>,
        pub message: Message,
    }
    pub struct Live {
        pub chat: Text,
        pub message: Message,
    }
    pub struct Sync {
        pub chat: Text,
        pub messages: Vec<Arc<Message>>,
        pub mode: Option<Mode>,
    }
    pub struct Detail {
        pub chat: Text,
        pub part: Part,
    }
    pub struct Decided {
        pub chat: Text,
        pub step: Text,
        pub error: Text,
    }
    pub struct Compacted {
        pub chat: Text,
        pub auto: bool,
        pub view: Option<View>,
    }
    pub struct Helped {
        pub chat: Text,
        pub message: Text,
        pub step: Text,
        pub worker: usize,
        pub settled: Option<crate::Settled>,
        pub conflicts: Vec<Text>,
        pub kept: bool,
        pub error: Text,
    }
    pub struct Screen {
        pub chat: Text,
        pub step: Text,
        pub seq: u64,
        pub cols: u64,
        pub rows: u64,
        pub cwd: Text,
        pub elapsed: u64,
        pub first: u64,
        pub bottom: u64,
        pub end: u64,
        pub top: u64,
        pub requested: Option<u64>,
        pub alternate: bool,
        pub cursor: Option<Vec<u64>>,
        pub lines: Vec<Vec<Letters>>,
        pub ended: bool,
        /// what the program calls itself
        pub title: Text,
        /// arrows are sent in the other way, and a paste is put between marks
        pub arrows: bool,
        pub pastes: bool,
        /// the last command of a shell, when no other one runs
        pub over: Option<Over>,
    }
    pub struct Over {
        /// the how manieth it was
        pub n: u64,
        pub command: Text,
        pub code: i64,
        /// it has failed, and was not stopped by hand
        pub bad: bool,
    }
    /// Letters of one look in a terminal.
    pub struct Letters {
        pub t: Text,
        pub f: Value,
        pub b: Value,
        /// 1 bold, 2 underline, 4 inverse
        pub s: u8,
    }
    pub struct Doctor {
        pub rows: Vec<Health>,
        pub done: bool,
        pub network: bool,
    }
    pub struct Health {
        pub name: Text,
        /// `ok`, `failed`, `missing`, `warning`, `not_tested` or `unreachable`
        pub state: Text,
        pub text: Text,
        pub provider: Text,
        pub protocol: Text,
        pub models: Option<u64>,
        pub network: bool,
    }
    pub struct ServerCheck {
        pub id: Text,
        pub url: Text,
        pub ok: bool,
        pub text: Text,
        pub fetched: bool,
    }
    pub struct Told {
        pub ok: bool,
        pub text: Text,
    }
    pub struct FenceNow {
        /// why there is none on this computer
        pub missing: Text,
        pub error: Text,
    }
    /// The same chats on other computers.
    pub struct LinkNow {
        pub on: bool,
        /// `ok`, `busy`, `away` or `shut`
        pub state: Text,
        pub text: Text,
        pub server: Text,
        pub name: Text,
        pub chats: u64,
        pub at: Option<u64>,
        pub bytes: Option<u64>,
        pub limit: Option<u64>,
        pub devices: Vec<Device>,
        pub left: Vec<Text>,
    }
    pub struct Device {
        pub name: Text,
        pub os: Text,
        pub at: u64,
        pub here: bool,
    }
    pub struct Linking {
        pub busy: bool,
        pub error: Text,
        /// what the other computer needs. it opens every chat
        pub code: Text,
    }
    pub struct Found {
        pub q: Text,
        pub hits: Vec<Hit>,
    }
    /// All that was used, on all days and in all chats.
    pub struct Spending {
        pub today: Text,
        /// what the sums are about, nothing for all of it. The days are always all there.
        pub back: Option<u64>,
        pub total: Spent,
        pub days: Vec<Spent>,
        pub models: Vec<Spent>,
        pub chats: Vec<Spent>,
        pub projects: Vec<Spent>,
        /// answers by the day of the week, a monday first, and the hour
        pub hours: Vec<Vec<u64>>,
        pub currency: Text,
        /// answers without a price, and with one that the server has not said itself
        pub unpriced: u64,
        pub guessed: u64,
        /// what the cache has made cheaper
        pub saved: f64,
        pub streak: u64,
        #[serde(rename = "longestStreak")]
        pub longest_streak: u64,
        /// the longest answer, in seconds
        pub longest: f64,
        #[serde(rename = "longestChat")]
        pub longest_chat: Text,
        pub month: f64,
        pub limit: Option<f64>,
        pub stop: bool,
    }
    /// What was used on a day, by a model, in a chat or in a folder: one of these says which.
    pub struct Spent {
        pub day: Text,
        pub id: Text,
        pub provider: Text,
        pub model: Text,
        pub chat: Text,
        pub path: Text,
        pub models: Vec<Share>,
        pub answers: u64,
        pub input: u64,
        pub output: u64,
        pub cached: u64,
        pub cost: f64,
        pub steps: u64,
        pub added: u64,
        pub removed: u64,
    }
    pub struct Share {
        pub model: Text,
        pub tokens: u64,
        pub cost: f64,
    }
    pub struct Sought {
        pub chat: Text,
        pub q: Text,
        pub steps: Vec<Printed>,
    }
    /// what can be named with an `@` for these letters, the best first
    pub struct Paths {
        pub chat: Text,
        pub q: Text,
        pub found: Vec<Path>,
    }
    pub struct Path {
        /// as it is written, a folder with its `/`
        pub path: Text,
        /// the chat has worked with it
        pub near: bool,
        /// it is not in the project
        pub outside: bool,
    }
    /// questions that are kept
    pub struct Recipes {
        /// of this folder are those of a project
        pub project: Text,
        pub rows: Vec<Recipe>,
        /// why one was not kept
        pub problem: Text,
        /// this one was
        pub saved: Text,
    }
    pub struct Recipe {
        pub name: Text,
        /// what it is for; empty when nobody has said it
        pub about: Text,
        /// with blanks like `{file}`
        pub text: Text,
        /// it is asked in a new chat
        pub fresh: bool,
        /// `yours`, `claude` for one of Claude Code, or `project`
        pub from: Text,
        pub path: Text,
    }
    pub struct Bring {
        /// the newest first
        pub rows: Vec<Foreign>,
    }
    /// A chat that was held with another agent on this computer.
    pub struct Foreign {
        pub id: Text,
        /// `claude` for Claude Code, or `codex`
        pub from: Text,
        pub title: Text,
        /// the folder where it was held
        pub project: Text,
        pub branch: Text,
        pub at: u64,
        /// of its file
        pub size: u64,
        /// our chat, when it was taken already
        pub here: Text,
        /// there is more in it since
        pub grown: bool,
    }
    pub struct Brought {
        pub id: Text,
        /// ours; empty when there is a `problem`
        pub chat: Text,
        pub problem: Text,
        /// so many of those that were asked for are still to come
        pub left: u64,
    }
    /// What goes on with a question to several models: it has begun (`chats`), it is over (`took`), or one of them is gone.
    pub struct Race {
        pub id: Text,
        pub of: Text,
        pub chats: Vec<Text>,
        /// The chat that goes on, without a name when none is left.
        pub took: Option<Text>,
        /// the chat that one has become
        pub was: Text,
        pub gone: Vec<Text>,
        /// what was written into the project, and what could not be
        pub files: Vec<Text>,
        pub left: Vec<Text>,
        /// what was asked, when none was taken
        pub text: Text,
        /// one could not be taken: these files have changed in the project too, in the same places
        pub chat: Text,
        pub conflicts: Vec<Text>,
        pub problem: Text,
    }
    /// a step whose output has the words, and how often
    pub struct Printed {
        pub step: Text,
        pub n: usize,
    }
    pub struct Hit {
        pub id: Text,
        pub bit: Text,
    }
    pub struct Quick {
        pub id: Text,
        pub text: Text,
        pub done: bool,
        pub error: Text,
    }
    pub struct Show {
        pub chat: Text,
        pub message: Text,
        pub step: Text,
        pub review: bool,
    }
    pub struct Draft {
        pub text: Text,
        pub files: Vec<Text>,
    }
    /// A question that was not taken.
    pub struct Back {
        pub text: Text,
        pub files: Vec<Text>,
        pub with: Vec<Text>,
        pub effort: Text,
        pub pointed: Vec<crate::Pointed>,
    }
    pub struct ChatSwitch {
        pub chat: Text,
        pub on: bool,
    }
    pub struct ChatWord {
        pub chat: Text,
        pub mode: Text,
        pub waits: Text,
        pub root: Text,
        /// it is another one because the work went there
        pub moved: bool,
    }
    pub struct Hello {
        pub deltas: bool,
        pub tools: bool,
        /// it knows `shell` and `shell-open`
        pub shells: bool,
        /// it knows what could be asked now
        pub ideas: bool,
        /// it keeps questions
        pub recipes: bool,
        /// it looks at repositories
        pub git: bool,
        /// it takes chats of other agents
        pub bring: bool,
        /// it asks several models at once
        pub race: bool,
        /// it shows the way of a chat step by step
        pub film: bool,
        /// it opens pages, phones and programs beside a chat
        pub screens: bool,
        pub v: Option<u64>,
        pub at: Option<Place>,
    }
    /// Something that could be asked now.
    pub struct Idea {
        pub id: Text,
        pub icon: Text,
        pub title: Text,
        pub detail: Text,
        /// the question, and what goes along with it
        pub text: Text,
        pub with: Vec<Text>,
        /// the folder it is about
        pub project: Text,
        /// it is no question: this chat is opened
        pub chat: Text,
    }
    pub struct Place {
        pub epoch: Text,
        pub seq: u64,
        /// something was missed, chats have to be opened anew
        pub gap: bool,
    }
}
/// When a plan runs.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct When {
    /// `once`, `daily` or `every`
    pub kind: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<Text>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<Text>,
}
impl ServerLook {
    /// The tools as they are read. What is sent back is the whole of them.
    pub fn read(&self) -> Vec<ServerTool> {
        self.tools
            .iter()
            .flatten()
            .map(|t| serde_json::from_value(t.clone()).unwrap_or_default())
            .collect()
    }
}
