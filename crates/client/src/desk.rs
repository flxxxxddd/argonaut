//! What all open chats share: the settings, the list, the line to the engine.
use std::{
    collections::{HashMap, HashSet},
    ops::{Deref, DerefMut},
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_protocol::{
    Command, Config, Event, FenceNow, Found, GitAct, Health as Row_, Idea, Line, LinkNow, Linking,
    Quick, RaceAct, Recipe, RecipeAct, Recipes, Row, Send, ServerCheck, Spending, Text, Tile, Told,
};

use crate::{
    bring::Bringing,
    film::Reel,
    grid::{Grid, Seat, Side},
    review::Review,
    stage::Stage,
    talk::{Screens, Talk, TalkId, Timer},
};

/// So many chats and terminals can be open at once.
pub const MOST: usize = 6;

/// What only a window can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// a notice was clicked
    Summon,
    /// a server got its id
    Saved(Text),
    Quick(Quick),
    /// there are only words in the clipboard
    PasteText(TalkId),
    /// a picture of the screen is taken now
    StepAside(TalkId),
    /// and it is over
    StepBack(TalkId),
    /// the engine has taken an answer
    Answered(TalkId, Text),
    /// what was open before is there again
    Reopened,
    /// a page that the user wants to see in the browser
    Visit(Text),
    /// words of a screen, for the clipboard
    Copied(Text),
}
/// How servers and programs do.
#[derive(Clone, Debug, Default)]
pub struct Health {
    pub rows: Vec<Row_>,
    pub busy: bool,
}
pub struct Shared {
    pub config: Arc<Config>,
    pub chats: Vec<Row>,
    /// the process is there
    pub up: bool,
    /// it is an engine that knows how to weigh a request
    pub engine: bool,
    /// it runs on its own and stays when the window goes
    pub detached: bool,
    /// its version, empty when it does not say
    pub release: Text,
    /// it knows tools, modes and plans
    pub typed: bool,
    /// the engine runs what the user types by hand, and keeps shells of their own
    pub shells_too: bool,
    /// `auto`, `local` or `manual`
    pub compact_mode: Text,
    /// why there is no engine
    pub down: String,
    pub checked: Option<ServerCheck>,
    pub found: Option<Arc<Found>>,
    pub fence: FenceNow,
    pub link: Option<Arc<LinkNow>>,
    pub linking: Linking,
    pub web: Option<Told>,
    pub health: Option<Health>,
    /// what goes on in the chats, when it was last asked
    pub tiles: Vec<Tile>,
    pub spending: Option<Arc<Spending>>,
    /// chats that were done while one looked elsewhere
    pub done: HashSet<Text>,
    /// the engine knows what could be asked now
    pub thinks: bool,
    /// what an empty chat suggests. One that is there keeps its place as long as it makes sense.
    pub ideas: Option<Vec<Idea>>,
    /// when they were asked for
    thought: Option<Instant>,
    /// the engine keeps questions
    keeps: bool,
    /// those that were kept, by the folder that is worked in
    recipes: HashMap<Text, Arc<Recipes>>,
    /// and the last word about one of them
    pub recipe_said: Option<Arc<Recipes>>,
    /// the engine asks several models at once
    pub races: bool,
    /// so many more could stand here
    pub room: usize,
    /// the engine takes chats of other agents
    pub brings: bool,
    pub bringing: Bringing,
    /// the engine looks at repositories
    pub gits: bool,
    /// what is known of them, by the folder that is worked in
    reviews: HashMap<Text, Arc<Review>>,
    /// the engine shows the way of a chat step by step
    pub films: bool,
    /// the one that is looked at
    pub film: Option<Arc<Reel>>,
    /// the engine opens pages, phones and programs beside a chat
    pub screens: bool,
    pub stage: Stage,
    /// the page with the chats is in front of the eyes
    pub watched: bool,
    /// something lies over the chats in this window
    pub covered: bool,
    /// no notices at all
    pub quiet: bool,
    pub front: TalkId,
    /// what the engine is to do, in order
    pub out: Vec<Command>,
    pub said: Vec<Said>,
    pub(crate) asked: u64,
    pub(crate) veil: Timer,
    /// who has asked for it
    pub(crate) veiled: TalkId,
    /// who gets what is in the clipboard
    pub(crate) pastes: TalkId,
}
impl Shared {
    pub fn tell(&mut self, c: Command) {
        if self.up {
            self.out.push(c)
        }
    }
    /// Looks at the servers and programs; with `network` it goes there too.
    pub fn diagnose(&mut self, network: bool) {
        let rows = self
            .health
            .take()
            .filter(|_| network)
            .map(|h| h.rows)
            .unwrap_or_default();
        self.health = Some(Health { rows, busy: true });
        self.tell(Command::Doctor { network })
    }
    // ── the way of the files in a chat ──
    fn ask_film(&mut self, chat: &Text) {
        self.tell(Command::Film {
            chat: chat.clone(),
            frames: vec![],
            back: None,
            preview: false,
            leave: false,
        })
    }
    pub fn watch_film(&mut self, chat: &Text) {
        self.film = Some(Arc::new(Reel::new(chat.clone())));
        self.ask_film(chat)
    }
    /// What is to be seen at this moment and soon after it.
    pub fn film_at(&mut self, t: f32) {
        let Some(f) = self.film.as_mut().filter(|_| self.up) else {
            return;
        };
        let f = Arc::make_mut(f);
        let frames = f.wants(t);
        let chat = f.chat.clone();
        if !frames.is_empty() {
            self.tell(Command::Film {
                chat,
                frames,
                back: None,
                preview: false,
                leave: false,
            })
        }
    }
    /// The project goes back to after this many steps, or it is only told what would be.
    pub fn film_back(&mut self, done: usize, preview: bool) {
        let Some(f) = self.film.as_mut().map(Arc::make_mut) else {
            return;
        };
        let to = done.checked_sub(1).and_then(|i| f.shots.get(i));
        let to = to.map_or(Text::default(), |s| s.id.clone());
        let chat = f.chat.clone();
        if preview {
            f.back = None
        }
        self.tell(Command::Film {
            chat,
            frames: vec![],
            back: Some(to),
            preview,
            // what can not go was shown before
            leave: !preview,
        })
    }
    // ── the repository of a folder ──
    pub fn review(&self, project: &str) -> Option<&Arc<Review>> {
        self.reviews.get(project)
    }
    /// What one does there. It begins with what is not committed.
    pub fn reviewing(&mut self, project: &Text) -> &mut Review {
        let all = &mut self.reviews;
        let new = || Arc::new(Review::new());
        Arc::make_mut(all.entry(project.clone()).or_insert_with(new))
    }
    fn git(&mut self, chat: &Text, project: &Text, act: GitAct) {
        let against = self.reviewing(project).against.clone();
        self.tell(Command::Git {
            chat: chat.clone(),
            project: project.clone(),
            against,
            act,
        })
    }
    /// How things are now. Not while it is being found out.
    pub fn look_at_changes(&mut self, chat: &Text, project: &Text) {
        if self.gits && self.up && !std::mem::replace(&mut self.reviewing(project).asks, true) {
            self.git(chat, project, GitAct::Look {})
        }
    }
    /// The files are compared with something else.
    pub fn compare(&mut self, chat: &Text, project: &Text, against: &str) {
        let r = self.reviewing(project);
        if *r.against != *against {
            r.against = against.into();
            r.asks = false;
            self.look_at_changes(chat, project)
        }
    }
    /// The change of a file is asked for, when it is not known how it is now.
    pub fn look_at_diff(&mut self, chat: &Text, project: &Text, path: &Text, whole: bool) {
        let r = self.reviewing(project);
        if r.wants(path, whole) {
            let file = r.files().iter().find(|f| f.path == *path);
            let from = file.map(|f| f.from.clone()).unwrap_or_default();
            let path = path.clone();
            self.git(chat, project, GitAct::Diff { path, from, whole })
        }
    }
    /// A step, if none is on its way.
    pub fn git_step(&mut self, chat: &Text, project: &Text, act: GitAct) {
        let name = match &act {
            GitAct::Commit { .. } => "commit",
            GitAct::Push => "push",
            GitAct::Pull => "pull",
            GitAct::Fetch => "fetch",
            GitAct::Switch { .. } => "switch",
            GitAct::Word { .. } => "word",
            GitAct::Request { .. } => "request",
            GitAct::Diff { .. } | GitAct::Look {} => return,
        };
        let up = self.up;
        let r = self.reviewing(project);
        if up && r.runs.is_empty() {
            r.runs = name.into();
            r.said = None;
            self.git(chat, project, act)
        }
    }
    /// The questions that are kept and can be asked in this folder.
    pub fn recipes(&self, project: &str) -> &[Recipe] {
        self.recipes.get(project).map_or(&[], |r| &r.rows)
    }
    /// They are files, and may be others by now.
    pub fn look_for_recipes(&mut self, chat: &Text, project: &Text) {
        self.recipe(chat, project, RecipeAct::Look {})
    }
    pub fn recipe(&mut self, chat: &Text, project: &Text, act: RecipeAct) {
        if self.keeps {
            self.tell(Command::Recipes {
                chat: chat.clone(),
                project: project.clone(),
                act,
            })
        }
    }
    pub fn star(&mut self, model: &str, on: bool) {
        self.tell(Command::Star {
            model: model.into(),
            on,
        })
    }
}
/// A terminal of the user beside the chats. The engine keeps it, also while there is no window.
pub struct Shell {
    pub n: u32,
    /// what the engine calls it
    pub id: Text,
    /// the folder it is in
    pub at: Text,
    pub screens: Screens,
}
impl Shell {
    fn open(&self) -> Command {
        let size = self.screens.live.as_ref().map(|s| (s.cols, s.rows));
        let (cols, rows) = size.unwrap_or((90, 24));
        Command::ShellOpen {
            id: self.id.clone(),
            at: self.at.clone(),
            cols,
            rows,
        }
    }
}
/// What a question takes along of it.
pub fn given(id: &str) -> Text {
    format!("shell:{id}").into()
}
/// The last command in it that is over, and what that has written.
pub fn failed(id: &str) -> Text {
    format!("failed:{id}").into()
}
/// The chats that are open. The one in front has the panels and the shortcuts.
pub struct Desk {
    shared: Shared,
    pub talks: Vec<Talk>,
    /// the one of the small window, which stands in no place here, and whether that window is there
    small: Option<TalkId>,
    small_up: bool,
    pub shells: Vec<Shell>,
    /// how they stand
    pub grid: Grid,
    /// chats that were closed here, with the words that were not sent
    closed: Vec<(Text, String)>,
    made: u32,
    serial: u64,
    client: String,
    watch: Option<(Text, Vec<Text>, bool, bool)>,
}
impl Deref for Desk {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.shared
    }
}
impl DerefMut for Desk {
    fn deref_mut(&mut self) -> &mut Shared {
        &mut self.shared
    }
}
/// For so long suggestions are good.
const THOUGHT: Duration = Duration::from_secs(90);
/// New suggestions take the places of those that are gone, so nothing moves away under the pointer.
fn settled(was: Option<Vec<Idea>>, mut new: Vec<Idea>) -> Vec<Idea> {
    let mut out: Vec<Option<Idea>> = was
        .unwrap_or_default()
        .into_iter()
        .map(|old| {
            let i = new.iter().position(|n| n.id == old.id)?;
            Some(new.remove(i))
        })
        .collect();
    let mut new = new.into_iter();
    for place in &mut out {
        if place.is_none() {
            *place = new.next()
        }
    }
    out.into_iter().flatten().chain(new).collect()
}
/// Nobody else has made this one.
pub(crate) fn fresh_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    format!("{:016x}", RandomState::new().build_hasher().finish())
}
impl Desk {
    /// `client` is a name no other window has. A command is never done twice under one.
    pub fn new(client: impl Into<String>) -> Self {
        Self {
            shared: Shared {
                config: Default::default(),
                chats: vec![],
                up: false,
                engine: false,
                detached: false,
                release: Text::default(),
                typed: false,
                shells_too: false,
                compact_mode: "auto".into(),
                down: String::new(),
                checked: None,
                found: None,
                fence: Default::default(),
                link: None,
                linking: Default::default(),
                web: None,
                health: None,
                thinks: false,
                ideas: None,
                tiles: vec![],
                spending: None,
                done: HashSet::new(),
                thought: None,
                keeps: false,
                recipes: HashMap::new(),
                races: false,
                room: 0,
                brings: false,
                bringing: Bringing::default(),
                gits: false,
                films: false,
                film: None,
                screens: false,
                stage: Stage::default(),
                reviews: HashMap::new(),
                recipe_said: None,
                watched: false,
                covered: false,
                quiet: false,
                front: TalkId(0),
                out: vec![],
                said: vec![],
                asked: 0,
                veil: Timer::default(),
                veiled: crate::talk::FIRST,
                pastes: crate::talk::FIRST,
            },
            talks: vec![Talk::new(0, "".into())],
            small: None,
            small_up: false,
            shells: vec![],
            grid: Grid::one(Seat::Talk(TalkId(0))),
            closed: vec![],
            made: 0,
            serial: 0,
            client: client.into(),
            watch: None,
        }
    }

    // ── which chats are open ──
    pub fn front(&self) -> &Talk {
        self.talk(self.shared.front)
            .expect("one is always in front")
    }
    pub fn talk(&self, id: TalkId) -> Option<&Talk> {
        self.talks.iter().find(|t| t.id == id)
    }
    /// A chat together with what it shares.
    pub fn with<R>(
        &mut self,
        id: TalkId,
        f: impl FnOnce(&mut Talk, &mut Shared, Instant) -> R,
    ) -> Option<R> {
        let now = Instant::now();
        let t = self.talks.iter_mut().find(|t| t.id == id)?;
        let out = f(t, &mut self.shared, now);
        self.follow(now);
        Some(out)
    }
    /// From the left, and in a column from the top.
    pub fn order(&self) -> Vec<TalkId> {
        self.grid
            .seats()
            .filter_map(|s| match s {
                Seat::Talk(id) => Some(id),
                _ => None,
            })
            .collect()
    }
    pub fn place(&self, id: TalkId) -> Option<usize> {
        self.order().iter().position(|t| *t == id)
    }
    /// So many chats stand here.
    pub fn count(&self) -> usize {
        self.order().len()
    }
    /// Where a chat is open, or is on its way.
    pub fn at(&self, chat: &str) -> Option<TalkId> {
        if chat.is_empty() {
            return None;
        }
        self.talks
            .iter()
            .filter(|t| Some(t.id) != self.small)
            .find(|t| &*t.current == chat || &*t.wants == chat)
            .map(|t| t.id)
    }
    pub fn face(&mut self, id: TalkId) {
        if self.talk(id).is_some() {
            self.shared.front = id;
            self.follow(Instant::now())
        }
    }
    pub fn open(&mut self, chat: &str) {
        match self.at(chat) {
            Some(id) => self.face(id),
            None => {
                self.with(self.shared.front, |t, d, _| t.open(chat, d));
            }
        }
    }
    /// Next to the one in front. One that is open already is only shown; an empty name is a new chat.
    pub fn beside(&mut self, chat: &str) -> TalkId {
        let front = self.shared.front;
        self.add(chat, Seat::Talk(front), Side::Right)
    }
    /// The same at a place of its own.
    pub fn add(&mut self, chat: &str, by: Seat, side: Side) -> TalkId {
        if let Some(id) = self.at(chat) {
            self.face(id);
            return id;
        }
        let front = self.shared.front;
        if self.full() {
            self.with(front, |t, d, now| {
                if chat.is_empty() {
                    t.fresh(d, now)
                } else {
                    t.open(chat, d)
                }
            });
            return front;
        }
        self.made += 1;
        let mut t = Talk::new(self.made, self.shared.config.model.clone());
        let id = t.id;
        if !chat.is_empty() {
            t.open(chat, &mut self.shared)
        }
        self.talks.push(t);
        self.grid.put(Seat::Talk(id), by, side);
        if self.grid.find(Seat::Talk(id)).is_none() {
            self.grid
                .put(Seat::Talk(id), Seat::Talk(front), Side::Right)
        }
        self.face(id);
        id
    }
    /// There is no room for one more.
    pub fn full(&self) -> bool {
        self.grid.len() >= MOST
    }
    /// A terminal at this place, in the folder of the chat in front.
    pub fn terminal(&mut self, by: Seat, side: Side) -> Option<u32> {
        let at = self.front().project.clone();
        let n = self.shell_at(fresh_id().into(), at, by, side)?;
        // a chat needs more of a column than what is typed under it
        if let (Side::Down, Some((i, j))) = (side, self.grid.find(Seat::Shell(n)))
            && j > 0
            && matches!(by, Seat::Talk(_))
        {
            self.grid.pull(i, Some(j - 1), 0.6, 0.4)
        }
        Some(n)
    }
    fn shell_at(&mut self, id: Text, at: Text, by: Seat, side: Side) -> Option<u32> {
        if self.full() {
            return None;
        }
        self.made += 1;
        let n = self.made;
        let shell = Shell {
            n,
            id,
            at,
            screens: Screens::default(),
        };
        self.shared.tell(shell.open());
        self.shells.push(shell);
        self.grid.put(Seat::Shell(n), by, side);
        if self.grid.find(Seat::Shell(n)).is_none() {
            let front = Seat::Talk(self.shared.front);
            self.grid.put(Seat::Shell(n), front, Side::Right)
        }
        Some(n)
    }
    pub fn shell(&self, n: u32) -> Option<&Shell> {
        self.shells.iter().find(|s| s.n == n)
    }
    /// It ends, and what runs in it too.
    pub fn end_shell(&mut self, n: u32) {
        if let Some(id) = self.shell(n).map(|s| s.id.clone()) {
            self.tell(Command::ShellClose { id });
            self.drop_shell(n)
        }
    }
    fn drop_shell(&mut self, n: u32) {
        if let Some(i) = self.shells.iter().position(|s| s.n == n) {
            let given = given(&self.shells.remove(i).id);
            self.grid.take(Seat::Shell(n));
            for t in &mut self.talks {
                t.extra.retain(|e| *e != given)
            }
        }
    }
    /// The chat stays saved. The last one can not be closed.
    pub fn shut(&mut self, id: TalkId) {
        let Some(i) = self.place(id).filter(|_| self.count() > 1) else {
            return;
        };
        if let Some(t) = self.talk(id) {
            let was = (t.current.clone(), t.draft.clone());
            if !was.0.is_empty() || !was.1.trim().is_empty() {
                self.closed.push(was)
            }
        }
        self.talks.retain(|t| t.id != id);
        self.grid.take(Seat::Talk(id));
        if self.shared.front == id {
            let left = self.order();
            self.shared.front = left[i.min(left.len() - 1)]
        }
        self.follow(Instant::now())
    }

    // ── the small window ──
    pub fn small(&self) -> Option<&Talk> {
        self.small.and_then(|id| self.talk(id))
    }
    pub fn is_small(&self, id: TalkId) -> bool {
        self.small == Some(id)
    }
    /// It is there now, with what was in it before or with a new chat.
    pub fn small_opens(&mut self, fresh: bool) -> TalkId {
        let id = self.small.unwrap_or_else(|| {
            self.made += 1;
            let t = Talk::new(self.made, self.shared.config.model.clone());
            let id = t.id;
            self.talks.push(t);
            self.small = Some(id);
            id
        });
        self.small_up = true;
        let busy = self.talk(id).is_some_and(|t| t.busy(&self.shared));
        self.with(id, |t, d, now| {
            // words that were not sent are still there
            if fresh && !busy && !t.current.is_empty() {
                t.fresh(d, now)
            }
        });
        id
    }
    pub fn small_goes(&mut self) {
        self.small_up = false;
        self.follow(Instant::now())
    }
    /// Its chat stands in the large window from now on, as it is, and the small one has a new one the next time.
    pub fn small_over(&mut self) -> Option<TalkId> {
        let id = self.small?;
        let chat = self.talk(id)?.current.clone();
        if let Some(there) = self.at(&chat) {
            // it is open there already
            let words = self.talk(id).map_or(String::new(), |t| t.draft.clone());
            self.talks.retain(|t| t.id != id);
            (self.small, self.small_up) = (None, false);
            self.with(there, |t, _, now| {
                if t.draft.is_empty() {
                    t.write(words, now)
                }
            });
            self.face(there);
            return Some(there);
        }
        let front = self.shared.front;
        let empty = |t: &Talk| {
            t.current.is_empty() && !t.busy(&self.shared) && !t.comes() && t.draft.trim().is_empty()
        };
        let free = self.talk(front).is_some_and(empty);
        (self.small, self.small_up) = (None, false);
        if !free && self.full() {
            // the one in front is the one that one has seen last, so it goes
            self.closed.extend(
                self.talk(front)
                    .map(|t| (t.current.clone(), t.draft.clone())),
            )
        }
        if free || self.full() {
            let (by, seat) = (Seat::Talk(front), Seat::Talk(id));
            self.grid.put(seat, by, Side::Middle);
            self.talks.retain(|t| t.id != front);
        } else {
            self.grid
                .put(Seat::Talk(id), Seat::Talk(front), Side::Right);
        }
        self.face(id);
        Some(id)
    }
    /// Something was closed that could come back.
    pub fn may_go_back(&self) -> bool {
        self.closed.iter().any(|(chat, _)| self.lost(chat))
    }
    /// It is not open again, and nobody has deleted it.
    fn lost(&self, chat: &str) -> bool {
        chat.is_empty() || self.at(chat).is_none() && self.chats.iter().any(|c| &*c.id == chat)
    }
    /// The last one that was closed stands beside the others again.
    pub fn back(&mut self) -> Option<TalkId> {
        if self.full() {
            return None;
        }
        while let Some((chat, words)) = self.closed.pop() {
            if !self.lost(&chat) {
                continue;
            }
            let id = self.beside(&chat);
            if !words.is_empty() {
                self.with(id, |t, _, now| t.write(words, now));
            }
            return Some(id);
        }
        None
    }
    /// These do not come back.
    pub(crate) fn forget_closed(&mut self, gone: impl Fn(&str) -> bool) {
        self.closed.retain(|c| !gone(&c.0))
    }
    pub fn fresh(&mut self) {
        self.with(self.shared.front, |t, d, now| t.fresh(d, now));
    }
    /// A new chat with these words in it, from elsewhere.
    pub fn ask(&mut self, text: &str) {
        self.with(self.shared.front, |t, d, now| {
            t.fresh(d, now);
            t.write(text, now)
        });
    }
    pub fn delete(&mut self, chat: &str) {
        self.closed.retain(|c| &*c.0 != chat);
        if let Some(id) = self.at(chat) {
            if self.count() > 1 {
                self.shut(id);
                self.closed.retain(|c| &*c.0 != chat)
            } else {
                self.with(id, |t, d, now| t.fresh(d, now));
            }
        }
        self.tell(Command::Delete { chat: chat.into() })
    }
    /// What is open, to have it again after a restart. The words in the front one are kept by the engine.
    pub fn opened(&self) -> serde_json::Value {
        let front = self.shared.front;
        // the stage comes back by itself, when there is something on it
        let mut grid = self.grid.clone();
        grid.take(Seat::Stage);
        serde_json::json!({
            "at": self.place(front),
            "open": self.order().into_iter()
                .filter_map(|id| self.talk(id))
                .map(|t| (&*t.current, if t.id == front { "" } else { &t.draft }))
                .collect::<Vec<_>>(),
            "sizes": grid.sizes(),
            "shells": grid.seats().enumerate()
                .filter_map(|(i, s)| match s {
                    Seat::Shell(n) => self.shell(n).map(|s| (i, &*s.id, &*s.at)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
    }
    pub fn reopen(&mut self, was: &serde_json::Value) {
        let rows = was["open"].as_array().cloned().unwrap_or_default();
        for (i, row) in rows.iter().take(MOST).enumerate() {
            let (chat, words) = (
                row[0].as_str().unwrap_or_default(),
                row[1].as_str().unwrap_or_default(),
            );
            if i > 0 {
                self.beside(chat);
            } else if !chat.is_empty() {
                self.with(self.shared.front, |t, d, _| t.open(chat, d));
            }
            if !words.is_empty() {
                self.with(self.shared.front, |t, _, now| t.write(words, now));
            }
        }
        let mut seats: Vec<_> = self.grid.seats().collect();
        for row in was["shells"].as_array().into_iter().flatten() {
            let (Some(i), Some(id), Some(at)) = (row[0].as_u64(), row[1].as_str(), row[2].as_str())
            else {
                continue;
            };
            let by = Seat::Talk(self.shared.front);
            if let Some(n) = self.shell_at(id.into(), at.into(), by, Side::Right) {
                seats.insert((i as usize).min(seats.len()), Seat::Shell(n))
            }
        }
        self.grid.resize(&was["sizes"], &seats);
        if let Some(id) = was["at"]
            .as_u64()
            .and_then(|i| self.order().get(i as usize).copied())
        {
            self.face(id)
        }
        // the keyboard is still in the first one, and would bring that to the front
        self.shared.said.push(Said::Reopened)
    }
    /// An answer is on its way in some chat.
    pub fn working(&self) -> bool {
        self.talks.iter().any(Talk::sent) || self.chats.iter().any(|c| c.busy)
    }
    pub fn watch(&mut self, watched: bool) {
        self.shared.watched = watched;
        self.follow(Instant::now())
    }

    // ── the engine ──
    pub fn up(&mut self) {
        self.shared.up = true;
        self.shared.down.clear();
        for t in &self.talks {
            if !t.current.is_empty() {
                self.shared.out.push(Command::Open {
                    chat: t.current.clone(),
                })
            }
        }
        for s in &self.shells {
            self.shared.out.push(s.open())
        }
    }
    pub fn down(&mut self, why: String) {
        let now = Instant::now();
        let d = &mut self.shared;
        d.out.clear();
        d.up = false;
        d.engine = false;
        d.typed = false;
        d.detached = false;
        d.down = why;
        for c in &mut d.chats {
            c.busy = false;
            c.asks = false
        }
        self.watch = None;
        for t in &mut self.talks {
            t.lost(now)
        }
        self.follow(now)
    }
    /// The questions that wait and take the clipboard along, as long as nobody has read it for them.
    pub fn clipped(&mut self) -> impl Iterator<Item = &mut Send> {
        let sends = self.shared.out.iter_mut().filter_map(|c| match c {
            Command::Send(s) => Some(s),
            Command::Race {
                act: RaceAct::Start { send, .. },
            } => Some(send),
            _ => None,
        });
        sends
            .map(|s| &mut **s)
            .filter(|s| s.clip.is_none() && s.with.iter().any(|w| &**w == "clipboard"))
    }
    /// The commands that wait, as lines.
    pub fn lines(&mut self) -> Vec<String> {
        let detached = self.shared.detached;
        let out = std::mem::take(&mut self.shared.out);
        out.iter()
            .map(|c| {
                if !detached {
                    return c.line(None);
                }
                self.serial += 1;
                c.line(Some(&format!("{}{}", self.client, self.serial)))
            })
            .collect()
    }
    pub fn take(&mut self, line: Line) {
        let now = Instant::now();
        // who has asked, before an answer changes it
        let asks = self
            .talks
            .iter()
            .find(|t| t.sent())
            .map_or(self.shared.front, |t| t.id);
        for e in line.events {
            self.event(e, asks, now)
        }
        self.follow(now)
    }
    fn event(&mut self, e: Event, asks: TalkId, now: Instant) {
        let d = &mut self.shared;
        match e {
            Event::Engine(e) => {
                d.engine = e.version >= 1;
                d.detached = e.detached;
                d.release = e.release;
                d.compact_mode = if e.compact.is_empty() {
                    "auto".into()
                } else {
                    e.compact
                };
                d.tell(Command::Hello {
                    deltas: true,
                    tools: true,
                    since: None,
                    epoch: None,
                });
                for t in &mut self.talks {
                    t.reconfigure(d, now)
                }
            }
            Event::Hello(h) => {
                (d.typed, d.shells_too, d.thinks) = (h.tools, h.shells, h.ideas);
                d.keeps = h.recipes;
                d.recipes.clear();
                d.gits = h.git;
                d.films = h.film;
                d.screens = h.screens;
                d.stage.lost();
                if d.screens {
                    for t in &self.talks {
                        d.look_for_screens(t)
                    }
                }
                d.brings = h.bring;
                d.races = h.race;
                d.bringing.lost();
                if let Some(chat) = d.film.as_mut().map(Arc::make_mut).map(|f| {
                    f.lost();
                    f.chat.clone()
                }) {
                    d.ask_film(&chat)
                }
                for r in d.reviews.values_mut().map(Arc::make_mut) {
                    // an engine that has ended answers nothing
                    (r.asks, r.runs) = (false, "".into())
                }
                d.thought = None
            }
            Event::Tiles(t) => d.tiles = t,
            Event::Film(f) => {
                if let Some(r) = d.film.as_mut().filter(|r| r.chat == f.chat) {
                    Arc::make_mut(r).take(&f)
                }
            }
            Event::Scenes(s) => d.stage.listed(*s),
            Event::Scene(s) => d.stage.heard(*s),
            Event::SceneLog(l) => d.stage.logged(l),
            Event::SceneNote(n) => d.stage.said(n),
            Event::SceneGet(g) => d.stage.got(g),
            Event::SceneCells(c) => {
                let id = c.id.clone();
                d.stage.add(&id, |s| s.cells = Some(Arc::new(c)))
            }
            Event::SceneFilm(f) => {
                let id = f.id.clone();
                d.stage.add(&id, |s| s.film = Some(Arc::new(f)))
            }
            Event::SceneShot(s) => {
                let id = s.id.clone();
                d.stage.add(&id, |o| o.shot = Some(Arc::new(s)))
            }
            Event::SceneApps(a) => {
                let (id, rows) = (a.id, Arc::new(a.rows));
                d.stage.add(&id, |o| o.apps = Some(rows))
            }
            Event::SceneWords(w) => {
                if !w.text.is_empty() {
                    d.said.push(Said::Copied(w.text))
                }
            }
            Event::SceneGone(g) => {
                let chat = d.stage.whose.clone();
                let gone = argonaut_protocol::Scene {
                    id: g.id,
                    chat,
                    gone: true,
                    ..Default::default()
                };
                d.stage.heard(gone)
            }
            Event::Phones(p) => {
                d.stage.phones = Some(Arc::new(p));
                d.stage.seeks = false
            }
            Event::ScenePicked(p) => {
                // it goes along with the next question of its chat
                let to = self.talks.iter_mut().find(|t| t.key() == p.chat);
                if let Some(t) = to {
                    t.point(p, now)
                }
            }
            Event::Bring(b) => d.bringing.listed(b),
            Event::Race(r) => self.raced(r, now),
            Event::Brought(b) => {
                if let Some(chat) = d.bringing.heard(b) {
                    self.open(&chat)
                }
            }
            Event::Spending(s) => d.spending = Some(Arc::new(*s)),
            Event::Recipes(r) => {
                let r = Arc::new(r);
                // one that was changed is another one in every folder
                if !r.saved.is_empty() || !r.problem.is_empty() {
                    d.recipe_said = Some(r.clone())
                }
                let had = d.recipes.insert(r.project.clone(), r.clone());
                let own = |r: &Recipes| -> Vec<Recipe> {
                    let all = r.rows.iter().filter(|r| &*r.from == "yours");
                    all.cloned().collect()
                };
                let had = had.filter(|h| !h.rows.is_empty());
                if !r.saved.is_empty() || had.is_some_and(|h| own(&h) != own(&r)) {
                    d.recipes.retain(|p, _| *p == r.project)
                }
            }
            Event::Git(g) => {
                if let Some(r) = d.reviews.get_mut(&g.project) {
                    Arc::make_mut(r).take(*g)
                }
            }
            Event::GitDiff(g) => {
                if let Some(r) = d.reviews.get_mut(&g.project) {
                    Arc::make_mut(r).show(g)
                }
            }
            Event::GitSaid(g) => {
                if g.ok && &*g.act == "request" && g.url.starts_with("https://") {
                    d.said.push(Said::Visit(g.url.clone()))
                }
                if let Some(r) = d.reviews.get_mut(&g.project) {
                    Arc::make_mut(r).heard(g)
                }
            }
            Event::Ideas(new) => d.ideas = Some(settled(d.ideas.take(), new)),
            Event::Config(c) => {
                d.config = Arc::new(*c);
                if !d.config.agent.compact.is_empty() {
                    d.compact_mode = d.config.agent.compact.clone()
                }
                for t in &mut self.talks {
                    t.reconfigure(d, now)
                }
            }
            Event::Chats(rows) => {
                let was = std::mem::replace(&mut d.chats, rows);
                let mut more = false;
                for c in &d.chats {
                    let worked = was.iter().any(|w| w.id == c.id && w.busy);
                    if worked && !c.busy {
                        d.done.insert(c.id.clone());
                        more |= d.film.as_ref().is_some_and(|f| f.chat == c.id)
                    } else if c.busy {
                        d.done.remove(&c.id);
                    }
                }
                // an answer that one waits for has become a part of the film
                if more && let Some(chat) = d.film.as_ref().map(|f| f.chat.clone()) {
                    d.ask_film(&chat)
                }
                for t in &mut self.talks {
                    let there = |rows: &[Row]| rows.iter().any(|c| c.id == t.current);
                    if !t.current.is_empty() && there(&was) && !there(&d.chats) {
                        t.fresh(d, now);
                        t.hint("this chat was deleted on another computer", now)
                    }
                }
            }
            Event::Dialog(dialog) => {
                let is = |t: &Talk| t.current == dialog.id || t.wants == dialog.id;
                // the small window may have the same one
                let small = self.small.filter(|s| self.talk(*s).is_some_and(is));
                let to = self.at(&dialog.id);
                let to = to.or_else(|| {
                    let new = |t: &&Talk| t.current.is_empty() && t.sent();
                    let new = self.talks.iter().find(new).map(|t| t.id);
                    new.filter(|_| small.is_none())
                });
                let to = match (to, small) {
                    (None, None) => Some(self.shared.front),
                    (to, _) => to,
                };
                let d = &mut self.shared;
                let mut of = |id: TalkId, dialog: argonaut_protocol::Dialog| {
                    if let Some(t) = self.talks.iter_mut().find(|t| t.id == id) {
                        if t.sent() && t.current.is_empty() {
                            d.stage.rename(&t.nick, &dialog.id)
                        }
                        let other = t.current != dialog.id;
                        t.show(dialog, d, now);
                        if other {
                            d.look_for_screens(t)
                        }
                    }
                };
                match (to, small) {
                    (Some(a), Some(b)) => {
                        of(a, (*dialog).clone());
                        of(b, *dialog)
                    }
                    (Some(id), None) | (None, Some(id)) => of(id, *dialog),
                    (None, None) => {}
                }
            }
            Event::Doctor(r) => {
                let old = d.health.take().map(|h| h.rows).unwrap_or_default();
                let mut rows: Vec<_> = old
                    .into_iter()
                    .filter(|a| r.network && !r.rows.iter().any(|b| b.name == a.name))
                    .collect();
                rows.extend(r.rows);
                d.health = Some(Health {
                    rows,
                    busy: !r.done,
                })
            }
            Event::Exported(e) => {
                let front = d.front;
                if let Some(t) = self.talks.iter_mut().find(|t| t.id == front) {
                    t.export = None;
                    t.hint(format!("saved: {}", e.path), now)
                }
            }
            Event::Web(w) => d.web = Some(w),
            Event::Fence(f) => d.fence = f,
            Event::Link(l) => d.link = Some(Arc::new(*l)),
            Event::Linking(l) => d.linking = l,
            Event::Show(s) => {
                if d.chats.iter().any(|c| c.id == s.chat) {
                    self.open(&s.chat);
                    self.shared.said.push(Said::Summon)
                }
            }
            Event::Hooked(_) => {
                let front = self.front();
                if front.known.hooks.is_some() {
                    let chat = front.current.clone();
                    self.tell(Command::Hooks {
                        chat,
                        act: Default::default(),
                    })
                }
            }
            Event::Quick(q) => d.said.push(Said::Quick(q)),
            Event::Found(f) => d.found = Some(Arc::new(f)),
            Event::ServerCheck(c) => d.checked = Some(c),
            Event::Saved(id) => d.said.push(Said::Saved(id)),
            Event::Draft(draft) => {
                let front = d.front;
                if let Some(t) = self.talks.iter_mut().find(|t| t.id == front)
                    && t.draft.is_empty()
                    && t.files.is_empty()
                {
                    t.draft = draft.text.to_string();
                    t.files = draft.files;
                    t.weigh(now)
                }
            }
            Event::Screen(s) if s.chat.is_empty() => {
                let Some(shell) = self.shells.iter_mut().find(|i| i.id == s.step) else {
                    return;
                };
                if s.ended {
                    let n = shell.n;
                    return self.drop_shell(n);
                }
                if !s.cwd.is_empty() {
                    shell.at = s.cwd.clone()
                }
                shell.screens.take(&s)
            }
            Event::Shot(_) => self.step_back(),
            Event::Pasted(Some(files)) => {
                self.with(self.shared.pastes, |t, _, now| t.add(files, now));
            }
            Event::Pasted(None) => d.said.push(Said::PasteText(d.pastes)),
            Event::Back(back) => {
                self.step_back();
                if let Some(t) = self.talks.iter_mut().find(|t| t.id == asks) {
                    t.restore(back, now)
                }
            }
            Event::Note(text) => {
                if let Some(t) = self.talks.iter_mut().find(|t| t.id == asks) {
                    t.hint(text, now)
                }
            }
            e => {
                for t in &mut self.talks {
                    t.take(&e, &mut self.shared, now)
                }
            }
        }
    }
    fn step_back(&mut self) {
        if self.shared.veil.runs() {
            self.shared.veil.stop();
            self.shared.said.push(Said::StepBack(self.shared.veiled))
        }
    }

    /// The stage has a place as long as a chat that is open wants it.
    fn stand(&mut self) {
        let mut all = self.order();
        all.sort_by_key(|id| *id != self.shared.front);
        let keys: Vec<Text> = all
            .iter()
            .filter_map(|id| Some(self.talk(*id)?.key()))
            .collect();
        let d = &mut self.shared;
        let up = d.stage.belongs(&keys) && !d.stage.free;
        let whose = keys.iter().position(|k| *k == d.stage.whose);
        let there = self.grid.find(Seat::Stage).is_some();
        if there && !up {
            self.grid.take(Seat::Stage)
        }
        if up && !there {
            let by = Seat::Talk(all[whose.unwrap_or(0)]);
            self.grid.put(Seat::Stage, by, Side::Right);
            // what is looked at needs more of it than what is said
            if let (Some((i, _)), Some((j, _))) = (self.grid.find(by), self.grid.find(Seat::Stage))
                && j == i + 1
            {
                self.grid.pull(i, None, 0.42, 0.58)
            }
        }
    }

    // ── time ──
    /// When [`Desk::tick`] has something to do.
    pub fn due(&self) -> Option<Instant> {
        self.talks
            .iter()
            .flat_map(|t| t.due())
            .chain(self.shared.veil.at())
            .min()
    }
    pub fn tick(&mut self, now: Instant) {
        for t in &mut self.talks {
            t.tick(&mut self.shared, now)
        }
        if self.shared.veil.rings(now) {
            self.shared.said.push(Said::StepBack(self.shared.veiled))
        }
        self.follow(now)
    }
    fn follow(&mut self, now: Instant) {
        self.shared.room = MOST.saturating_sub(self.grid.len());
        for t in &mut self.talks {
            t.follow(&mut self.shared, now)
        }
        self.stand();
        if !self.shared.typed {
            return;
        }
        let empty = |t: &Talk| t.current.is_empty() && !t.sent() && !t.comes();
        let d = &mut self.shared;
        // they are old, or a new chat has just begun
        let old = d
            .thought
            .is_none_or(|at| now.saturating_duration_since(at) > THOUGHT);
        if d.thinks && (d.watched || self.small_up) && old && self.talks.iter().any(empty) {
            d.thought = Some(now);
            d.tell(Command::Ideas { used: None })
        }
        let front = self.talks.iter().find(|t| t.id == d.front);
        if let Some(t) = front.filter(|t| d.keeps && !d.recipes.contains_key(&t.project)) {
            // asked for once, the answer takes the place of this
            d.recipes.insert(t.project.clone(), Arc::default());
            d.look_for_recipes(&t.current, &t.project)
        }
        let small = self.small.filter(|_| self.small_up);
        let (page, all) = (d.watched, self.small);
        for t in &self.talks {
            let seen = match Some(t.id) == all {
                true => small.is_some(),
                false => d.watched && !d.covered,
            };
            if seen {
                d.done.remove(&t.current);
            }
        }
        // the engine stays quiet about chats that are being looked at
        let looked = |t: &&Talk| match Some(t.id) == all {
            true => small.is_some(),
            false => page || small.is_none(),
        };
        let is = (
            self.front().current.clone(),
            self.talks
                .iter()
                .filter(looked)
                .map(|t| t.current.clone())
                .filter(|c| !c.is_empty())
                .collect::<Vec<_>>(),
            page || small.is_some(),
            self.shared.quiet,
        );
        if self.watch.as_ref() != Some(&is) {
            self.tell(Command::Watch {
                chat: is.0.clone(),
                chats: is.1.clone(),
                visible: is.2,
                quiet: is.3,
            });
            self.watch = Some(is)
        }
    }
}
