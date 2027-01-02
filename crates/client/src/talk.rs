//! One chat that is open: what was said in it, what is being written, and how it answers. Several stand side by side.
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_protocol::{
    Answered, Changes, Command, Copies, Delta, Dialog, Event, ExportPreview, Given, Handoff,
    Helped, Hooks, Idea, Inspect, Inspection, Instructions, Learned, LimitsNow, Memory, Message,
    Mode, Parent, Part, Path, Paths, PlanMore, Pointed, Profiles, RaceAct, Racing, ReplyDraft,
    Role, ScenePicked, Schedules, Screen, Send, ServerLook, Servers, Skills, Sought, State, Text,
    Thinking, Todo, TodoList, Verify, View,
};
use serde_json::Value;

use crate::{Said, Shared, desk::fresh_id, names, review, words::price};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TalkId(pub(crate) u32);
pub(crate) const FIRST: TalkId = TalkId(0);

/// A moment something is due.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Timer(Option<Instant>);
impl Timer {
    pub fn start(&mut self, now: Instant, ms: u64) {
        self.0 = Some(now + Duration::from_millis(ms))
    }
    pub fn stop(&mut self) {
        self.0 = None
    }
    pub fn runs(&self) -> bool {
        self.0.is_some()
    }
    pub fn at(&self) -> Option<Instant> {
        self.0
    }
    /// True once, when it is over.
    pub fn rings(&mut self, now: Instant) -> bool {
        let over = self.0.is_some_and(|t| t <= now);
        if over {
            self.0 = None
        }
        over
    }
}

/// What the panels have asked for.
#[derive(Clone, Default)]
pub struct Known {
    pub instructions: Option<Arc<Instructions>>,
    pub skills: Option<Arc<Skills>>,
    pub memory: Option<Arc<Memory>>,
    pub profiles: Option<Arc<Profiles>>,
    pub verify: Option<Arc<Verify>>,
    pub hooks: Option<Arc<Hooks>>,
    pub schedules: Option<Arc<Schedules>>,
    pub servers: Option<Arc<Servers>>,
    pub look: Option<Arc<ServerLook>>,
    pub copies: Option<Arc<Copies>>,
}
/// What a terminal shows: its end, and the part of its history that was asked for.
#[derive(Clone, Default)]
pub struct Screens {
    pub live: Option<Arc<Screen>>,
    pub page: Option<Arc<Screen>>,
    pub ended: bool,
}
impl Screens {
    pub(crate) fn take(&mut self, s: &Screen) {
        if s.ended {
            self.ended = true;
            return;
        }
        // answers cross live ones on their way
        let slot = if s.requested.is_some() {
            &mut self.page
        } else {
            self.ended = false;
            &mut self.live
        };
        if slot
            .as_ref()
            .is_none_or(|old| s.seq > old.seq || s.requested != old.requested)
        {
            *slot = Some(Arc::new(s.clone()))
        }
    }
}
/// Who shortens the chat right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compacting {
    Local,
    Model,
}
impl Compacting {
    pub fn word(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Model => "model",
        }
    }
}
/// For how long an effort counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Message,
    Chat,
    Model,
    Global,
}
impl Scope {
    pub fn word(self) -> &'static str {
        match self {
            Self::Message => "message",
            Self::Chat => "chat",
            Self::Model => "model",
            Self::Global => "global",
        }
    }
}
/// A line of the talk: a message of the user, or one part of an answer.
#[derive(Clone)]
pub struct Block {
    pub message: Arc<Message>,
    pub index: usize,
    pub part: Option<Arc<Part>>,
    /// nothing comes after it in this message
    pub tail: bool,
}
impl Block {
    /// The same line in the next version of the message.
    pub fn key(&self) -> (&Text, usize) {
        (&self.message.id, self.index)
    }
}

pub struct Talk {
    pub id: TalkId,
    /// the open one, empty for a new one
    pub current: Text,
    pub messages: Vec<Arc<Message>>,
    /// it grows with every change of the messages
    pub version: u64,
    /// `alias:ID` or `SERVER/MODEL`
    pub model: Text,
    /// ordinary commands run without a question; root always asks
    pub trusted: bool,
    pub mode: Mode,
    /// where plan mode and free mode go back to
    pub before: Mode,
    pub project: Text,
    pub workers: Text,
    pub muted: bool,
    pub branch: Option<Parent>,
    /// it is one of several that answer the same
    pub race: Option<Racing>,
    /// it is taken, the engine does it
    pub taking: bool,
    /// why it could not be: files that were changed in the project too
    pub clash: Vec<Text>,

    // ── the next question ──
    pub draft: String,
    pub files: Vec<Text>,
    /// `screenshot`, `clipboard`, `selection`
    pub extra: Vec<Text>,
    /// effort for the next message only
    pub once: Text,
    /// the next question goes to all of these
    pub several: Vec<Text>,
    /// and the one that is on its way went to these
    pub(crate) asked: Vec<Text>,
    pub note: Text,

    // ── how it weighs ──
    pub inspection: Option<Arc<Inspection>>,
    /// the last one of this chat, while the next is on its way
    pub counted: Option<Arc<Inspection>>,
    /// the open panel has the server count
    pub exact: bool,
    pub compaction: Option<Arc<View>>,
    pub folded: Option<Arc<View>>,
    pub compact_own: Text,
    pub compacting: Option<Compacting>,

    pub effort: Option<Arc<Thinking>>,
    pub limits: Option<LimitsNow>,
    /// what the pause waits for
    pub pausing: Text,
    pub changes: Option<Arc<Changes>>,
    pub handoff: Option<Arc<Handoff>>,
    pub export: Option<Arc<ExportPreview>>,
    pub learned: Option<Learned>,
    /// half written answers by step. They outlive a look at another chat.
    pub replies: HashMap<Text, ReplyDraft>,
    /// why the last answer was not taken
    pub refused: Text,
    pub known: Known,
    /// steps with all of their output, once they were opened
    pub details: HashMap<Text, Arc<Part>>,
    /// which steps have printed what is looked for
    pub sought: Option<Arc<Sought>>,
    /// what can be named for the letters behind an `@`
    pub paths: Option<Arc<Paths>>,
    /// files outside the project that were picked there
    pub named: Vec<Text>,
    /// what it is called as long as it is not written yet
    pub nick: Text,
    /// things on a screen that were pointed at, for the next question
    pub pointed: Vec<Pointed>,
    /// what the terminals of steps show
    pub screens: HashMap<Text, Screens>,
    /// how the last act with a helper went, by step and number
    pub helped: HashMap<(Text, usize), Helped>,

    seq: u64,
    pub(crate) wants: Text,
    pub(crate) sending: Timer,
    /// its answer has come, and the word that the chat is busy has not
    begins: Timer,
    recount: Timer,
    save: Timer,
    forget: Timer,
    reply: Timer,
    pending: Option<(Text, u64, ReplyDraft)>,
    ask_effort: bool,
    was: (bool, bool),
}

impl Talk {
    pub(crate) fn new(id: u32, model: Text) -> Self {
        Self {
            id: TalkId(id),
            current: "".into(),
            messages: vec![],
            version: 0,
            model,
            trusted: false,
            mode: Mode::Agent,
            before: Mode::Agent,
            project: "".into(),
            workers: "default".into(),
            muted: false,
            branch: None,
            race: None,
            taking: false,
            clash: vec![],
            several: vec![],
            asked: vec![],
            draft: String::new(),
            files: vec![],
            extra: vec![],
            once: "".into(),
            note: "".into(),
            inspection: None,
            counted: None,
            exact: false,
            compaction: None,
            folded: None,
            compact_own: "".into(),
            compacting: None,
            effort: None,
            limits: None,
            pausing: "".into(),
            changes: None,
            handoff: None,
            export: None,
            learned: None,
            replies: HashMap::new(),
            refused: "".into(),
            known: Known::default(),
            details: HashMap::new(),
            sought: None,
            paths: None,
            named: vec![],
            nick: fresh_id().into(),
            pointed: vec![],
            screens: HashMap::new(),
            helped: HashMap::new(),
            seq: 0,
            wants: "".into(),
            sending: Timer::default(),
            begins: Timer::default(),
            recount: Timer::default(),
            save: Timer::default(),
            forget: Timer::default(),
            reply: Timer::default(),
            pending: None,
            ask_effort: true,
            was: (false, false),
        }
    }

    // ── what it is like ──
    pub fn sent(&self) -> bool {
        self.sending.runs()
    }
    pub fn here<'a>(&self, desk: &'a Shared) -> Option<&'a argonaut_protocol::Row> {
        desk.chats.iter().find(|c| c.id == self.current)
    }
    pub fn runs(&self, desk: &Shared) -> bool {
        self.here(desk).is_some_and(|c| c.busy)
    }
    pub fn busy(&self, desk: &Shared) -> bool {
        self.runs(desk) || self.sent() || self.begins.runs()
    }
    /// A step that waits for a yes.
    pub fn waiting(&self) -> Option<&Arc<Part>> {
        self.messages.last()?.asks()
    }
    pub fn question(&self) -> Option<&Arc<Part>> {
        self.messages.last()?.question()
    }
    /// Why the last answer has ended early.
    pub fn halt(&self, desk: &Shared) -> Text {
        match self.messages.last() {
            Some(m) if !self.busy(desk) => m.halt.clone(),
            _ => "".into(),
        }
    }
    /// The last answer that is whole.
    pub fn answered(&self) -> Option<&Arc<Message>> {
        self.messages
            .iter()
            .rev()
            .find(|m| m.role == Role::Assistant && m.took.is_some())
    }
    /// It has stopped somewhere it can go on from.
    pub fn goes(&self, desk: &Shared) -> bool {
        desk.typed
            && !self.busy(desk)
            && self.messages.last().is_some_and(|m| {
                m.role == Role::Assistant
                    && &*m.halt != "scope"
                    && (!m.halt.is_empty() || m.cut || !m.error.is_empty() || &*m.note == "stopped")
            })
    }
    pub fn resume(&mut self, desk: &mut Shared) {
        desk.tell(Command::Resume {
            chat: self.current.clone(),
        })
    }
    pub fn pause(&mut self, desk: &mut Shared) {
        desk.tell(Command::Pause {
            chat: self.current.clone(),
        })
    }
    /// The newest list of steps to do, if it is not long ago.
    pub fn todo(&self) -> Vec<Todo> {
        self.messages
            .iter()
            .rev()
            .filter(|m| m.role == Role::Assistant)
            .take(3)
            .find_map(|m| {
                m.parts
                    .iter()
                    .rev()
                    .find(|p| {
                        &*p.name == "todo" && p.state == State::Done && p.args["items"].is_array()
                    })
                    .map(|p| p.read::<TodoList>().items)
            })
            .unwrap_or_default()
    }
    pub fn blocks(&self) -> Vec<Block> {
        let mut out = vec![];
        for m in &self.messages {
            for i in 0..m.parts.len().max(1) {
                out.push(Block {
                    message: m.clone(),
                    index: i,
                    part: m.parts.get(i).cloned(),
                    tail: i + 1 >= m.parts.len(),
                })
            }
        }
        out
    }
    /// Who would retell the earlier part.
    pub fn teller(&self, desk: &Shared) -> String {
        let cfg = &desk.config;
        let who = if self.tells_ahead(desk) {
            "alias:fast"
        } else {
            &self.model
        };
        names::model(cfg, cfg.target(who))
    }
    /// There is a quick model on the same server. Only such a one retells before there is a need for it.
    pub fn tells_ahead(&self, desk: &Shared) -> bool {
        let cfg = &desk.config;
        let server = |m: &str| m.split('/').next().unwrap_or_default().to_owned();
        let fast = cfg.target("alias:fast");
        !fast.is_empty() && server(fast) == server(cfg.target(&self.model))
    }
    /// The server behind the model, and the model behind an alias.
    pub fn about(&self, desk: &Shared) -> String {
        let cfg = &desk.config;
        let Some(p) = cfg.route(&self.model).and_then(|(s, _)| cfg.server(s)) else {
            return "no server".into();
        };
        if self.model.starts_with("alias:") {
            format!("{}, {}", names::model(cfg, cfg.target(&self.model)), p.name)
        } else {
            p.name.to_string()
        }
    }
    /// Why nothing can be asked.
    pub fn trouble(&self, desk: &Shared) -> String {
        let cfg = &desk.config;
        if cfg.providers.is_empty() {
            return "no server yet".into();
        }
        let id = cfg.target(&self.model).split('/').next().unwrap_or("");
        match cfg.server(id) {
            None => "no model is picked".into(),
            Some(s) if !s.off.is_empty() => s.off.to_string(),
            Some(s) if !s.missing.is_empty() => {
                format!("{} is not set for this session", s.missing)
            }
            _ => String::new(),
        }
    }
    fn looks(&self, desk: &Shared) -> bool {
        desk.watched
    }

    // ── what goes along with the next question ──
    pub fn write(&mut self, text: impl Into<String>, now: Instant) {
        let text = text.into();
        if text != self.draft {
            self.draft = text;
            self.weigh(now);
            self.save.start(now, 400)
        }
    }
    pub fn add(&mut self, paths: impl IntoIterator<Item = Text>, now: Instant) {
        for p in paths {
            if !p.is_empty() && !self.files.contains(&p) {
                self.files.push(p)
            }
        }
        self.weigh(now);
        self.save.start(now, 400)
    }
    /// The name under which its screens are kept.
    pub fn key(&self) -> Text {
        match self.current.is_empty() {
            true => self.nick.clone(),
            false => self.current.clone(),
        }
    }
    /// Something on a screen goes along with the next question, in words and as a picture.
    pub fn point(&mut self, p: ScenePicked, now: Instant) {
        if self.pointed.len() < 12 {
            let ScenePicked {
                name, text, path, ..
            } = p;
            self.pointed.push(Pointed { name, text, path })
        }
        self.weigh(now)
    }
    pub fn unpoint(&mut self, i: usize, desk: &mut Shared, now: Instant) {
        if i < self.pointed.len() {
            let path = self.pointed.remove(i).path;
            self.weigh(now);
            if !path.is_empty() {
                desk.tell(Command::Forget { path })
            }
        }
    }
    pub fn remove(&mut self, path: &str, desk: &mut Shared, now: Instant) {
        self.files.retain(|f| &**f != path);
        self.weigh(now);
        self.save.start(now, 400);
        desk.tell(Command::Forget { path: path.into() })
    }
    pub fn flip(&mut self, name: &str, now: Instant) {
        if self.extra.iter().any(|e| &**e == name) {
            self.extra.retain(|e| &**e != name)
        } else {
            self.extra.push(name.into())
        }
        self.weigh(now)
    }
    /// A word under the title, for a moment.
    pub fn hint(&mut self, text: impl Into<Text>, now: Instant) {
        self.note = text.into();
        self.forget.start(now, 7000)
    }

    // ── files that are named ──
    /// The letters behind an `@`: what could be meant by them is looked up.
    pub fn look_for(&mut self, q: &str, desk: &mut Shared) {
        let known = self.paths.as_ref().is_some_and(|p| *p.q == *q);
        if !known || q.is_empty() {
            desk.tell(Command::Paths {
                chat: self.current.clone(),
                project: self.project.clone(),
                q: q.into(),
            })
        }
    }
    /// One of them is taken.
    pub fn name(&mut self, p: &Path) {
        if p.outside && !self.named.contains(&p.path) {
            self.named.push(p.path.clone())
        }
    }

    // ── asking ──
    /// `with` instead of what is picked. False when there is nothing to send or nobody to send it to.
    pub fn send(
        &mut self,
        text: &str,
        with: Option<Vec<Text>>,
        desk: &mut Shared,
        now: Instant,
    ) -> bool {
        let with = with.unwrap_or_else(|| self.extra.clone());
        let followup = self.runs(desk);
        let nothing = text.trim().is_empty()
            && with.is_empty()
            && self.files.is_empty()
            && self.pointed.is_empty();
        if !desk.up || self.sent() && !followup || nothing || self.race.is_some() {
            return false;
        }
        let many = self.many().to_vec();
        if !many.is_empty() {
            let why = match self.alone(desk) {
                "" if many.len() > desk.room + 1 => format!(
                    "there is room for {} beside this one, close some of the others",
                    desk.room
                ),
                why => why.into(),
            };
            if !why.is_empty() {
                self.hint(why, now);
                return false;
            }
        }
        if with.iter().any(|w| &**w == "screenshot") {
            desk.veil.start(now, 1500);
            desk.veiled = self.id;
            desk.said.push(Said::StepAside(self.id))
        }
        if !followup {
            // a large project takes a while to be copied
            self.sending
                .start(now, if many.is_empty() { 6000 } else { 180_000 })
        }
        let send = Box::new(Send {
            clip: None,
            chat: self.current.clone(),
            text: text.into(),
            files: std::mem::take(&mut self.files)
                .into_iter()
                .chain(self.pointed.iter().map(|p| p.path.clone()))
                .filter(|p| !p.is_empty())
                .collect(),
            with,
            named: std::mem::take(&mut self.named),
            model: self.model.clone(),
            project: (self.current.is_empty() && !self.project.is_empty())
                .then(|| self.project.clone()),
            followup,
            mode: desk.typed.then_some(self.mode),
            effort: (!self.once.is_empty()).then(|| self.once.clone()),
            window: None,
            draft: (self.current.is_empty() && desk.screens).then(|| self.nick.clone()),
            pointed: std::mem::take(&mut self.pointed),
        });
        self.asked = many.clone();
        desk.tell(match many.is_empty() {
            true => Command::Send(send),
            false => Command::Race {
                act: RaceAct::Start { models: many, send },
            },
        });
        self.several.clear();
        self.extra.clear();
        self.draft.clear();
        self.once = "".into();
        self.save.start(now, 400);
        self.weigh(now);
        true
    }
    /// The folder it works in. A chat that is not there yet takes it along with its first question.
    pub fn work_in(&mut self, path: &str, desk: &mut Shared, now: Instant) {
        if self.current.is_empty() && desk.thinks {
            self.project = path.into();
            self.weigh(now)
        } else {
            desk.tell(Command::Project {
                chat: self.current.clone(),
                path: path.into(),
            })
        }
    }
    /// The notes that were written beside the changes go to the agent as one question. What one writes here stays.
    pub fn send_notes(&mut self, desk: &mut Shared, now: Instant) -> bool {
        let r = desk.reviewing(&self.project);
        if r.notes.is_empty() {
            return false;
        }
        let prefix = r.git.as_ref().map_or("".into(), |g| g.prefix.clone());
        let (text, named) = review::question(&r.notes, &prefix);
        let sent = self.send_beside(&text, named, desk, now);
        if sent {
            desk.reviewing(&self.project).notes.clear()
        }
        sent
    }
    /// A question that was not written here: the draft, its files and all that goes with it wait for their own.
    pub fn send_beside(
        &mut self,
        text: &str,
        named: Vec<Text>,
        desk: &mut Shared,
        now: Instant,
    ) -> bool {
        let was = std::mem::replace(&mut self.named, named);
        let sent = self.send_with(text, vec![], desk, now);
        self.named = was;
        sent
    }
    /// The same with files of its own.
    pub fn send_with(
        &mut self,
        text: &str,
        files: Vec<Text>,
        desk: &mut Shared,
        now: Instant,
    ) -> bool {
        let files = std::mem::replace(&mut self.files, files);
        let pointed = std::mem::take(&mut self.pointed);
        let (draft, extra, once) = (self.draft.clone(), self.extra.clone(), self.once.clone());
        let several = std::mem::take(&mut self.several);
        let sent = self.send(text, Some(vec![]), desk, now);
        (self.several, self.pointed) = (several, pointed);
        (self.files, self.draft, self.extra, self.once) = (files, draft, extra, once);
        sent
    }
    /// What an empty chat suggests: it is asked, or the chat it is about is opened.
    pub fn take_up(&mut self, idea: &Idea, desk: &mut Shared, now: Instant) {
        if !idea.chat.is_empty() {
            return self.open(&idea.chat, desk);
        }
        let was = std::mem::replace(&mut self.project, idea.project.clone());
        if self.send(&idea.text, Some(idea.with.clone()), desk, now) {
            desk.tell(Command::Ideas {
                used: Some(idea.id.clone()),
            })
        } else {
            self.project = was
        }
    }
    /// A command of the user, run at once and without the model. It hears of it with the next question.
    pub fn by_hand(&mut self, command: &str, desk: &mut Shared, now: Instant) -> bool {
        let command = command.trim();
        if !desk.up || command.is_empty() || self.sent() {
            return false;
        }
        if self.runs(desk) {
            self.hint(
                "wait for the current answer, or open a terminal beside it",
                now,
            );
            return false;
        }
        // a new chat gets its name with it
        if self.current.is_empty() {
            self.sending.start(now, 6000)
        }
        desk.tell(Command::Shell {
            chat: self.current.clone(),
            command: command.into(),
            model: self.model.clone(),
        });
        self.draft.clear();
        self.save.start(now, 400);
        self.weigh(now);
        true
    }
    pub fn edit(&mut self, id: &Text, text: &str, desk: &mut Shared) {
        if !text.trim().is_empty() {
            desk.tell(Command::Edit {
                chat: self.current.clone(),
                id: id.clone(),
                text: text.into(),
            })
        }
    }
    pub fn retry(&mut self, id: &Text, desk: &mut Shared) {
        desk.tell(Command::Retry {
            chat: self.current.clone(),
            id: id.clone(),
        })
    }
    pub fn stop(&mut self, desk: &mut Shared) {
        desk.tell(Command::Stop {
            chat: self.current.clone(),
        })
    }
    pub fn allow(&mut self, step: &Text, yes: bool, terminal: bool, desk: &mut Shared) {
        desk.tell(Command::Allow {
            chat: self.current.clone(),
            step: step.clone(),
            allow: yes,
            terminal,
            follow: false,
        })
    }
    /// A yes, and the chat works in the project of this step from then on.
    pub fn move_there(&mut self, step: &Text, desk: &mut Shared) {
        desk.tell(Command::Allow {
            chat: self.current.clone(),
            step: step.clone(),
            allow: true,
            terminal: false,
            follow: true,
        })
    }
    pub fn trust(&mut self, on: bool, desk: &mut Shared) {
        self.trusted = on;
        desk.tell(Command::Trust {
            chat: self.current.clone(),
            on,
        })
    }
    pub fn open(&mut self, id: &str, desk: &mut Shared) {
        if id != &*self.current {
            self.wants = id.into();
            desk.tell(Command::Open { chat: id.into() })
        }
    }
    /// Another chat was asked for, and is not here yet.
    pub fn comes(&self) -> bool {
        !self.wants.is_empty()
    }
    /// A new chat. The one that was here stays saved.
    pub fn fresh(&mut self, desk: &Shared, now: Instant) {
        self.wants = "".into();
        self.become_("".into(), now);
        self.messages.clear();
        self.version += 1;
        self.trusted = false;
        self.set_model(desk.config.model.clone(), now);
        self.mode = Mode::Agent;
        self.project = "".into();
        self.workers = "default".into();
        self.muted = false
    }
    /// What is in the clipboard comes here: words into the field, files beside it.
    pub fn paste(&mut self, desk: &mut Shared) {
        desk.pastes = self.id;
        desk.tell(Command::Paste)
    }
    /// The model of this chat, and of new ones.
    pub fn pick(&mut self, model: &str, desk: &mut Shared, now: Instant) {
        self.set_model(model.into(), now);
        desk.tell(Command::Model {
            chat: Some(self.current.clone()),
            model: model.into(),
        })
    }
    pub fn set_mode(&mut self, mode: Mode, desk: &mut Shared, now: Instant) {
        if !desk.typed || mode == self.mode {
            return;
        }
        let marked = |m| matches!(m, Mode::Plan | Mode::Free);
        if marked(mode) && !(marked(self.mode) && self.before == mode) {
            self.before = self.mode
        }
        self.mode = mode;
        self.weigh(now);
        if !self.current.is_empty() {
            desk.tell(Command::Mode {
                chat: self.current.clone(),
                mode,
            })
        }
    }
    /// Plan mode or free mode, and back.
    pub fn toggle(&mut self, mode: Mode, desk: &mut Shared, now: Instant) {
        let to = match self.mode == mode {
            true if self.before == mode => Mode::Agent,
            true => self.before,
            false => mode,
        };
        self.set_mode(to, desk, now)
    }
    /// Nobody will look at what it does, so there has to be a project with a fence around it.
    pub fn may_be_free(&self, desk: &Shared) -> bool {
        desk.typed
            && !self.current.is_empty()
            && !self.project.is_empty()
            && desk.config.agent.fence.on != Some(false)
            && desk.fence.missing.is_empty()
    }
    pub fn set_effort(&mut self, scope: Scope, value: Text, desk: &mut Shared, now: Instant) {
        if scope == Scope::Message {
            self.once = value;
            self.weigh(now)
        } else {
            desk.tell(Command::Effort {
                chat: self.current.clone(),
                model: self.model.clone(),
                scope: scope.word().into(),
                value: (!value.is_empty()).then_some(value),
            })
        }
    }

    // ── answers to the agent ──
    /// What is chosen so far. The engine keeps it, it is no answer yet.
    pub fn reply(&mut self, step: &Text, draft: ReplyDraft, desk: &mut Shared, now: Instant) {
        self.replies.insert(step.clone(), draft.clone());
        let Some(revision) = self
            .question()
            .filter(|q| &q.id == step)
            .and_then(|q| q.args["revision"].as_u64())
        else {
            return;
        };
        if self.pending.as_ref().is_some_and(|p| &p.0 != step) {
            self.flush(desk)
        }
        self.pending = Some((step.clone(), revision, draft));
        self.reply.start(now, 180)
    }
    fn flush(&mut self, desk: &mut Shared) {
        self.reply.stop();
        if let Some((step, revision, draft)) = self.pending.take() {
            desk.tell(Command::ReplyDraft {
                chat: self.current.clone(),
                step,
                revision,
                draft,
            })
        }
    }
    /// All answers at once, or none of them when it is closed.
    pub fn answer(
        &mut self,
        part: &Part,
        rows: BTreeMap<String, Given>,
        cancel: bool,
        desk: &mut Shared,
    ) {
        self.refused = "".into();
        let answers = argonaut_protocol::answers(
            rows.into_iter()
                .map(|(id, given)| (Text::from(id), given, false)),
        );
        desk.tell(Command::Answer {
            chat: self.current.clone(),
            step: part.id.clone(),
            revision: part.args["revision"].as_u64().unwrap_or_default(),
            answers,
            cancel,
        })
    }
    /// `choice` is `approve`, `stay`, `edit` or `exit`.
    pub fn decide(&mut self, part: &Part, choice: &str, more: PlanMore, desk: &mut Shared) {
        self.refused = "".into();
        desk.tell(Command::Plan {
            chat: self.current.clone(),
            step: part.id.clone(),
            revision: part.args["revision"].as_u64().unwrap_or_default(),
            digest: part.arg("digest").into(),
            choice: choice.into(),
            more,
        })
    }

    // ── how much fits ──
    fn forget_inspection(&mut self, desk: &mut Shared) {
        desk.asked += 1;
        self.seq = desk.asked;
        self.inspection = None
    }
    /// What goes along has changed: it is weighed anew in a moment.
    pub fn weigh(&mut self, now: Instant) {
        self.inspection = None;
        self.seq = 0;
        self.recount.start(now, 900)
    }
    pub fn inspect(&mut self, desk: &mut Shared) {
        self.recount.stop();
        if !desk.engine {
            return;
        }
        self.forget_inspection(desk);
        desk.tell(Command::Inspect(Box::new(Inspect {
            seq: self.seq,
            chat: self.current.clone(),
            model: self.model.clone(),
            text: self.draft.clone(),
            files: self.files.clone(),
            with: self.extra.clone(),
            named: self.named.clone(),
            effort: self.once.clone(),
            mode: desk.typed.then_some(self.mode),
            exact: self.exact,
        })))
    }
    pub fn set_input_limit(&mut self, input: Option<u64>, desk: &mut Shared) {
        if let Some(i) = self.inspection.as_ref().filter(|i| !i.route.is_empty()) {
            desk.tell(Command::ContextLimit {
                route: i.route.clone(),
                input,
            })
        }
    }
    pub fn compact(&mut self, keep: &str, by: Compacting, desk: &mut Shared) {
        self.compaction = None;
        if !desk.engine || self.current.is_empty() || self.busy(desk) {
            return;
        }
        self.compacting = Some(by);
        desk.tell(Command::Compact {
            chat: self.current.clone(),
            keep: keep.into(),
            by: by.word().into(),
        })
    }
    pub fn apply_compact(&mut self, desk: &mut Shared) {
        if let Some(c) = self.compaction.as_ref().filter(|c| !c.id.is_empty()) {
            desk.tell(Command::CompactApply {
                chat: self.current.clone(),
                id: c.id.clone(),
            })
        }
    }

    // ── what the engine says ──
    fn set_model(&mut self, model: Text, now: Instant) {
        if model != self.model {
            self.model = model;
            self.once = "".into();
            self.effort = None;
            self.ask_effort = true;
            self.weigh(now)
        }
    }
    /// Another chat in the same place: nothing of the last one stays.
    fn become_(&mut self, id: Text, now: Instant) {
        if id == self.current {
            return;
        }
        self.current = id;
        self.counted = None;
        self.branch = None;
        self.race = None;
        self.taking = false;
        self.clash.clear();
        self.several.clear();
        self.asked.clear();
        self.compact_own = "".into();
        self.export = None;
        self.learned = None;
        self.known = Known::default();
        self.compaction = None;
        self.compacting = None;
        self.folded = None;
        self.pausing = "".into();
        self.changes = None;
        self.handoff = None;
        self.limits = None;
        self.refused = "".into();
        self.once = "".into();
        self.details.clear();
        self.sought = None;
        self.paths = None;
        self.named.clear();
        self.nick = fresh_id().into();
        self.screens.clear();
        self.helped.clear();
        self.ask_effort = true;
        self.weigh(now)
    }
    /// The chat that was asked for, or that has just got its name.
    pub(crate) fn show(&mut self, d: Dialog, desk: &Shared, now: Instant) {
        let asked = self.sent();
        self.sending.stop();
        self.wants = "".into();
        self.become_(d.id, now);
        if let Some(r) = d.reply {
            self.replies.entry(r.step).or_insert(r.draft);
        }
        self.messages = d.messages;
        self.version += 1;
        self.trusted = d.trusted;
        let model = if d.model.is_empty() {
            desk.config.model.clone()
        } else {
            d.model
        };
        self.set_model(model, now);
        self.mode = d.mode;
        self.project = d.project;
        self.workers = if d.workers.is_empty() {
            "default".into()
        } else {
            d.workers
        };
        self.muted = d.mute;
        self.branch = d.parent;
        self.race = d.race;
        if self.race.is_none() {
            self.taking = false;
            self.clash.clear()
        }
        self.compact_own = d.compact;
        self.folded = d.view.map(Arc::new);
        // the answer is here already, and the word that the chat is busy comes right after it
        let begins = |m: &Arc<Message>| m.role == Role::Assistant && m.took.is_none();
        if asked && !self.runs(desk) && self.messages.last().is_some_and(begins) {
            self.begins.start(now, 400)
        }
    }
    /// A question that was not taken comes back into the composer.
    pub(crate) fn restore(&mut self, b: argonaut_protocol::Back, now: Instant) {
        self.sending.stop();
        if !self.asked.is_empty() {
            self.several = std::mem::take(&mut self.asked)
        }
        self.draft = b.text.to_string();
        self.files = b.files;
        self.pointed = b.pointed;
        let of = |f: &Text| self.pointed.iter().any(|p| p.path == *f);
        self.files.retain(|f| !of(f));
        self.extra = b.with;
        self.once = b.effort;
        self.weigh(now)
    }
    pub(crate) fn lost(&mut self, now: Instant) {
        self.sending.stop();
        self.asked.clear();
        self.taking = false;
        self.compacting = None;
        self.weigh(now)
    }
    pub(crate) fn reconfigure(&mut self, desk: &Shared, now: Instant) {
        if self.current.is_empty()
            && (self.model.is_empty() || desk.config.target(&self.model).is_empty())
        {
            self.set_model(desk.config.model.clone(), now)
        }
        self.weigh(now);
        if self
            .effort
            .as_ref()
            .is_some_and(|e| &*e.route != desk.config.target(&self.model))
        {
            self.effort = None
        }
        self.ask_effort = true
    }
    /// What is there already is newer.
    fn stale(old: &Message, new: &Message) -> bool {
        match (&old.run, &new.run) {
            (Some(a), Some(b)) if !a.id.is_empty() && !b.id.is_empty() => {
                a.id != b.id || a.seq >= b.seq
            }
            _ => false,
        }
    }
    fn put(&mut self, m: Message) {
        if let Some(old) = self.messages.iter_mut().find(|o| o.id == m.id)
            && !Self::stale(old, &m)
        {
            *old = Arc::new(m);
            self.version += 1
        }
    }
    /// Only the changed end of a message has come. When the start is not here, all of it is asked for.
    fn patch(&mut self, d: Delta, desk: &mut Shared) {
        let old = self.messages.iter().find(|m| m.id == d.message.id);
        if old.is_some_and(|o| Self::stale(o, &d.message)) {
            return;
        }
        let whole = old.filter(|o| {
            o.parts.len() >= d.from
                && (d.from == 0
                    || d.previous.is_none()
                    || o.run.as_ref().map(|r| r.seq) == d.previous)
        });
        let Some(old) = whole else {
            return desk.tell(Command::Open {
                chat: self.current.clone(),
            });
        };
        let mut m = d.message;
        m.parts = old.parts[..d.from].iter().cloned().chain(d.parts).collect();
        self.put(m)
    }
    /// The engine tells every chat everything. This takes what was meant for this one.
    pub(crate) fn take(&mut self, e: &Event, desk: &mut Shared, now: Instant) {
        let mine = |chat: &Text| *chat == self.current;
        match e {
            Event::Delta(d) if mine(&d.chat) => self.patch((**d).clone(), desk),
            Event::Live(l) | Event::Message(l) if mine(&l.chat) => self.put(l.message.clone()),
            Event::Sync(s) if mine(&s.chat) => {
                self.messages = s.messages.clone();
                self.version += 1;
                if let Some(mode) = s.mode {
                    self.mode = mode
                }
            }
            Event::Thinking(t)
                if mine(&t.chat)
                    && (t.route.is_empty() || &*t.route == desk.config.target(&self.model)) =>
            {
                self.effort = Some(Arc::new((**t).clone()))
            }
            Event::Learned(l) if mine(&l.chat) && l.root == self.project => {
                self.learned = Some(l.clone());
                self.weigh(now)
            }
            Event::Trusted(t) if mine(&t.chat) => self.trusted = t.on,
            Event::Mute(t) if mine(&t.chat) => self.muted = t.on,
            Event::Workers(w) if mine(&w.chat) => {
                self.workers = w.mode.clone();
                self.weigh(now)
            }
            Event::Project(p) if mine(&p.chat) => {
                self.project = p.root.clone();
                self.learned = None;
                if p.moved {
                    let name = p.root.rsplit('/').next().unwrap_or_default();
                    self.hint(format!("works in {name} now"), now)
                }
                self.weigh(now)
            }
            Event::Pausing(p) if mine(&p.chat) => self.pausing = p.waits.clone(),
            Event::Limits(l) if mine(&l.chat) => self.limits = Some(l.clone()),
            Event::Changes(c) if mine(&c.chat) => self.changes = Some(Arc::new(c.clone())),
            Event::Handoff(h)
                if if h.created {
                    desk.front == self.id
                } else {
                    mine(&h.chat)
                } =>
            {
                self.handoff = Some(Arc::new(h.clone()))
            }
            Event::ExportPreview(p) if mine(&p.chat) => self.export = Some(Arc::new(p.clone())),
            Event::Inspection(i) if mine(&i.chat) && i.seq == self.seq => {
                let i = Arc::new((**i).clone());
                self.counted = Some(i.clone());
                self.inspection = Some(i)
            }
            Event::Detail(d) if mine(&d.chat) => {
                self.details
                    .insert(d.part.id.clone(), Arc::new(d.part.clone()));
            }
            Event::Sought(s) if mine(&s.chat) => self.sought = Some(Arc::new(s.clone())),
            Event::Paths(p) if mine(&p.chat) => self.paths = Some(Arc::new(p.clone())),
            Event::Screen(s) if mine(&s.chat) => {
                self.screens.entry(s.step.clone()).or_default().take(s)
            }
            Event::Compaction(c) if mine(&c.chat) => {
                self.compacting = None;
                self.compaction = Some(Arc::new((**c).clone()))
            }
            Event::Decided(d) if mine(&d.chat) => {
                self.refused = d.error.clone();
                if d.error.is_empty() {
                    self.replies.remove(&d.step);
                    self.pending.take_if(|p| p.0 == d.step);
                    desk.said.push(Said::Answered(self.id, d.step.clone()))
                }
            }
            Event::Helped(h) if mine(&h.chat) => self.settle_helper(h),
            Event::Compacted(c) if mine(&c.chat) => {
                self.compaction = None;
                self.folded = c.view.clone().map(Arc::new);
                if c.auto {
                    let text = match &c.view {
                        Some(v) if &*v.method == "model" => {
                            let cost = price(v.spent.as_ref().and_then(|s| s.cost.as_ref()));
                            let what = match v.layers.len() {
                                0 => format!("earlier part retold by {}", v.model),
                                1 => "earlier part folded into one piece".into(),
                                n => format!("earlier part folded into {n} pieces"),
                            };
                            [what, cost, "the chat keeps all of it".into()]
                                .into_iter()
                                .filter(|t| !t.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ")
                        }
                        _ => "earlier part shortened · the chat keeps all of it".into(),
                    };
                    self.hint(text, now)
                } else {
                    self.inspect(desk)
                }
            }
            Event::Instructions(v) if mine(&v.chat) => {
                self.known.instructions = Some(Arc::new(v.clone()))
            }
            Event::Skills(v) if mine(&v.chat) => self.known.skills = Some(Arc::new(v.clone())),
            Event::Memory(v) if mine(&v.chat) => self.known.memory = Some(Arc::new(v.clone())),
            Event::Profiles(v) if mine(&v.chat) => self.known.profiles = Some(Arc::new(v.clone())),
            // these are of the project or of everything, not of a chat
            Event::Verify(v) => self.known.verify = Some(Arc::new(v.clone())),
            Event::Hooks(v) => self.known.hooks = Some(Arc::new(v.clone())),
            Event::Schedules(v) => self.known.schedules = Some(Arc::new(v.clone())),
            Event::Servers(v) => self.known.servers = Some(Arc::new(v.clone())),
            Event::ServerLook(v) => self.known.look = Some(Arc::new(v.clone())),
            Event::Copies(v) => self.known.copies = Some(Arc::new(v.clone())),
            _ => {}
        }
    }
    fn settle_helper(&mut self, h: &Helped) {
        self.helped.insert((h.step.clone(), h.worker), h.clone());
        let (Some(settled), Some(m)) = (
            &h.settled,
            self.messages.iter_mut().find(|m| m.id == h.message),
        ) else {
            return;
        };
        if let Some(p) = Arc::make_mut(m).parts.iter_mut().find(|p| p.id == h.step)
            && let Some(w) = Arc::make_mut(p).workers.get_mut(h.worker)
        {
            w.settled = Some(settled.clone());
            self.version += 1
        }
    }

    // ── time ──
    pub(crate) fn due(&self) -> impl Iterator<Item = Instant> {
        [
            self.sending,
            self.begins,
            self.recount,
            self.save,
            self.forget,
            self.reply,
        ]
        .into_iter()
        .filter_map(|t| t.at())
    }
    pub(crate) fn tick(&mut self, desk: &mut Shared, now: Instant) {
        self.sending.rings(now);
        self.begins.rings(now);
        if self.forget.rings(now) {
            self.note = "".into()
        }
        if self.reply.rings(now) {
            self.flush(desk)
        }
        if self.save.rings(now) && desk.front == self.id {
            desk.tell(Command::Draft {
                text: self.draft.clone(),
                files: self.files.clone(),
            })
        }
        if self.recount.rings(now) && self.looks(desk) && !self.busy(desk) {
            self.inspect(desk)
        }
    }
    /// After every change: what follows from it.
    pub(crate) fn follow(&mut self, desk: &mut Shared, now: Instant) {
        let is = (self.busy(desk), self.looks(desk));
        if is.0 != self.was.0 {
            self.weigh(now);
            if !is.0 {
                self.pausing = "".into()
            }
        }
        if is.1 && !self.was.1 && self.inspection.is_none() {
            self.recount.start(now, 900)
        }
        self.was = is;
        if self.ask_effort && desk.engine {
            self.ask_effort = false;
            desk.tell(Command::Capabilities {
                chat: self.current.clone(),
                model: self.model.clone(),
            })
        }
    }
}
/// How an answer to a question reads.
pub fn told(a: &Answered) -> String {
    let mut out: Vec<&str> = a.labels.iter().map(|l| &**l).collect();
    if !a.other.is_empty() {
        out.push(&a.other)
    }
    out.join(", ")
}
/// The arguments of a tool as they were given, for a step without a face of its own.
pub fn plain(args: &Value) -> String {
    match args {
        Value::Object(o) if !o.is_empty() => serde_json::to_string_pretty(args).unwrap_or_default(),
        _ => String::new(),
    }
}
