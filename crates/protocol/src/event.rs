//! What the engine says.
use serde_json::Value;

use crate::*;

/// Everything one line has said. Mostly one event, now and then two: a note and the words that come back.
#[derive(Debug, Default)]
pub struct Line {
    pub events: Vec<Event>,
    /// what was not as it should be; only for a log
    pub faults: Vec<String>,
}

macro_rules! events {
    ($($(#[$m:meta])* $name:ident($t:ty) = $key:literal),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum Event {
            $($(#[$m])* $name($t),)*
        }
        fn event(key: &str, v: Value) -> Option<Event> {
            Some(match key {
                $($key => Event::$name(crate::read(v)),)*
                _ => return None,
            })
        }
    };
}
events! {
    /// the first word of an engine
    Hello(Hello) = "hello",
    Config(Box<Config>) = "config",
    Chats(Vec<Row>) = "chats",
    Dialog(Box<Dialog>) = "dialog",
    Live(Box<Live>) = "live",
    Delta(Box<Delta>) = "delta",
    Message(Box<Live>) = "message",
    Sync(Sync) = "sync",
    Detail(Box<Detail>) = "detail",
    Thinking(Box<Thinking>) = "effort",
    Decided(Decided) = "decided",
    Inspection(Box<Inspection>) = "inspection",
    Compaction(Box<View>) = "compaction",
    Compacted(Box<Compacted>) = "compacted",
    Trusted(ChatSwitch) = "trusted",
    Mute(ChatSwitch) = "mute",
    Workers(ChatWord) = "workers",
    Project(ChatWord) = "project",
    Pausing(ChatWord) = "pausing",
    Limits(LimitsNow) = "limits",
    Changes(Changes) = "changes",
    Handoff(Handoff) = "handoff",
    ExportPreview(ExportPreview) = "exportPreview",
    Exported(Exported) = "exported",
    Learned(Learned) = "learned",
    Screen(Box<Screen>) = "terminal",
    Helped(Helped) = "helper",
    Instructions(Instructions) = "instructions",
    Skills(Skills) = "skills",
    Memory(Memory) = "memory",
    Profiles(Profiles) = "profiles",
    Verify(Verify) = "verify",
    Hooks(Hooks) = "hooks",
    Hooked(Hooked) = "hooked",
    Schedules(Schedules) = "schedules",
    Servers(Servers) = "mcp",
    ServerLook(ServerLook) = "mcp-look",
    Copies(Copies) = "copies",
    Doctor(Doctor) = "doctor",
    Ideas(Vec<Idea>) = "ideas",
    Web(Told) = "web",
    Fence(FenceNow) = "fence",
    Link(Box<LinkNow>) = "link",
    Linking(Linking) = "linking",
    Show(Show) = "show",
    Quick(Quick) = "quick",
    Found(Found) = "found",
    Sought(Sought) = "sought",
    Paths(Paths) = "paths",
    Recipes(Recipes) = "recipes",
    Git(Box<Git>) = "git",
    GitDiff(GitDiff) = "gitDiff",
    /// what has become of a step
    GitSaid(GitSaid) = "gitSaid",
    /// chats of other agents that could go on here
    Bring(Bring) = "bring",
    /// what has become of one of them
    Brought(Brought) = "brought",
    /// what goes on with a question to several models
    Race(Race) = "race",
    /// the steps of a chat, one after the other
    Film(Box<Film>) = "film",
    Tiles(Vec<Tile>) = "tiles",
    /// what is open beside a chat, and what can be opened here
    Scenes(Box<Scenes>) = "screens",
    /// the state of one of them
    Scene(Box<Scene>) = "screen",
    SceneFrame(Box<SceneFrame>) = "frame",
    SceneLog(SceneLog) = "screen-log",
    SceneUnder(SceneUnder) = "screen-under",
    ScenePicked(ScenePicked) = "picked",
    SceneNote(SceneNote) = "screen-note",
    SceneCells(SceneCells) = "screen-cells",
    SceneShot(SceneShot) = "screen-shot",
    SceneFilm(SceneFilm) = "screen-film",
    SceneApps(SceneApps) = "screen-apps",
    SceneGet(SceneGet) = "screen-get",
    SceneGone(SceneGone) = "screen-gone",
    SceneWords(SceneWords) = "screen-words",
    Phones(Phones) = "screen-devices",
    ServerCheck(ServerCheck) = "checked",
    /// a server was saved, this is its id
    Saved(Text) = "saved",
    Draft(Draft) = "draft",
    /// the screen may be seen again
    Shot(bool) = "shot",
    /// files from the clipboard; nothing when there are only words in it
    Pasted(Option<Vec<Text>>) = "pasted",
    Back(Back) = "back",
    Note(Text) = "note",
    Usage(Box<Used>) = "usage",
    Spending(Box<Spending>) = "spending",
    /// numbers or words, what was sent as `req`
    Ack(Value) = "ack",
    Engine(Engine) = "engine",
}
/// The first line of an engine.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Engine {
    pub version: u64,
    /// it runs on its own and other windows may be there
    pub detached: bool,
    /// how chats get shorter: `auto`, `local` or `manual`
    pub compact: Text,
    /// of the program, like `0.1.0`. Old ones do not say it.
    pub release: Text,
}
impl<'de> serde::Deserialize<'de> for Engine {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Engine {
            version: u64::deserialize(d)?,
            ..Default::default()
        })
    }
}

impl Line {
    pub fn read(line: &str) -> Self {
        let mut out = Self::default();
        let mut all = match serde_json::from_str(line) {
            Ok(Value::Object(all)) => all,
            Ok(_) => return out,
            Err(e) => {
                out.faults.push(e.to_string());
                return out;
            }
        };
        if let Some(version) = all.remove("engine") {
            out.events.push(Event::Engine(Engine {
                version: crate::read(version),
                detached: crate::read(all.remove("detached").unwrap_or_default()),
                compact: crate::read(all.remove("compact").unwrap_or_default()),
                release: crate::read(all.remove("release").unwrap_or_default()),
            }))
        }
        for (key, v) in all {
            if let Some(e) = event(&key, v) {
                out.events.push(e)
            }
            out.faults
                .extend(crate::faults().into_iter().map(|f| format!("{key}: {f}")));
        }
        // the words come back first, then it is said why
        out.events.sort_by_key(|e| matches!(e, Event::Note(_)));
        out
    }
}
