//! The whole window: the open chats in the middle, the list on their left, what belongs to the front one on the right. It only puts the parts together and knows what the commands do.

use argonaut_client::{
    Said, Scope, TalkId, failed,
    grid::{Seat, Side as To},
    keys::{self, Keys},
    palette::{Go, Hit},
    protocol::{Command, ExportPreview, MemoryAct, Mode, Text},
    recipe,
    words::tilde,
};
use argonaut_ui::{motion::Ease, motion::key, words, *};
use gpui::{prelude::*, *};

use crate::{
    bring::Bring,
    chats::Chats,
    column::Column,
    film::Film,
    floor::Floor,
    frame::LIGHTS,
    host::Host,
    large::Large,
    more::More,
    palette::Palette,
    pane::Pane,
    repo::Repo,
    settings::Settings,
    side::Side,
    spots::Spots,
    stage::Stage,
    talk::rows::RowKey,
    terminal::{Terminal, Whose},
    tiles::Tiles,
    usage::Usage,
    voice::Ear,
};

// ── how the room is shared, in the lengths of `u` ──
/// the panel and the gap before it
const BESIDE: f32 = 392.;
/// the list of chats. On a Mac the buttons of the window stand in its first row
pub const LIST: f32 = if LIGHTS > 0. { 272. } else { 246. };
/// the list, the line beside it, as far from it as the edge of the window on the other side, and the gap after the line
pub const LISTING: f32 = LIST + EDGE + 8.;
/// round about everything
pub const EDGE: f32 = 18.;
pub const TOP: f32 = 14.;

/// A page over all of the window, like the settings.
#[derive(Clone)]
pub enum Full {
    Tiles(Entity<Tiles>),
    Usage(Entity<Usage>),
    Repo(Entity<Repo>),
    Large(Entity<Large>),
    Bring(Entity<Bring>),
    Film(Entity<Film>),
}
impl Full {
    fn focus(&self, cx: &App) -> FocusHandle {
        match self {
            Full::Tiles(t) => t.focus_handle(cx),
            Full::Usage(u) => u.focus_handle(cx),
            Full::Repo(r) => r.focus_handle(cx),
            Full::Large(d) => d.focus_handle(cx),
            Full::Bring(b) => b.focus_handle(cx),
            Full::Film(f) => f.focus_handle(cx),
        }
    }
}
pub struct Page {
    pub host: Entity<Host>,
    pub ear: Entity<Ear>,
    pub spots: Spots,
    focus: FocusHandle,
    columns: Vec<Entity<Column>>,
    /// the terminals beside the chats, and the one that was typed in last
    shells: Vec<(u32, Entity<Terminal>)>,
    typed: Option<u32>,
    /// what is looked at beside a chat
    pub stage: Option<Entity<Stage>>,
    chats: Entity<Chats>,
    /// how far the list of chats is out, in this frame
    pub slide: f32,
    /// the chats over the talk, when there is no room beside it
    pub drawer: bool,
    /// how the chats stand, and which of them is moved
    pub floor: Floor,
    roomy: bool,
    pub pane: Option<Entity<Pane>>,
    pub(crate) more: Option<Entity<More>>,
    pub side: Option<&'static str>,
    lately: &'static str,
    beside: Entity<Side>,
    pub settings: Option<Entity<Settings>>,
    pub palette: Option<Entity<Palette>>,
    /// another page over all of the window
    pub full: Option<Full>,
    /// the same while it goes
    gone: Option<Full>,
    /// the settings while they go
    left: Option<Entity<Settings>>,
    /// files hang over the window
    drops: bool,
    pulse: Pulse,
    scope: u64,
    /// what the window was told about what is behind it
    glass: bool,
    _subs: Vec<Subscription>,
}

impl Page {
    pub fn new(host: Entity<Host>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ear = cx.new(|_| Ear::default());
        let me = cx.weak_entity();
        let here = me.clone();
        diagram::on_large(cx, move |source, w, cx| {
            here.update(cx, |p, cx| p.large(source, w, cx)).ok();
        });
        let chats = cx.new(|cx| Chats::new(host.clone(), me.clone(), window, cx));
        let beside = cx.new(|cx| Side::new(me, cx));
        let subs = vec![
            cx.observe_in(&host, window, |p, _, window, cx| {
                p.follow(window, cx);
                cx.notify()
            }),
            cx.subscribe_in(&host, window, |p, _, said, window, cx| {
                p.said(said, window, cx)
            }),
            cx.observe_window_activation(window, |p, window, cx| {
                p.watch(window, cx);
                cx.notify()
            }),
            look::follow(window, cx),
            cx.observe_window_bounds(window, |p, window, cx| {
                // the size to come back to, not the one of a screen that is filled
                if let WindowBounds::Windowed(b) = window.window_bounds() {
                    let size = (f32::from(b.size.width), f32::from(b.size.height));
                    p.host.update(cx, |h, cx| {
                        if h.prefs().size != Some(size) {
                            h.set(cx, |p| p.size = Some(size))
                        }
                    })
                }
            }),
        ];
        let mut p = Page {
            host,
            ear,
            spots: Spots::default(),
            focus: cx.focus_handle(),
            columns: vec![],
            shells: vec![],
            typed: None,
            stage: None,
            chats,
            slide: 0.,
            drawer: false,
            floor: Floor::default(),
            roomy: false,
            pane: None,
            more: None,
            side: None,
            lately: "chat",
            beside,
            settings: None,
            palette: None,
            full: None,
            gone: None,
            left: None,
            drops: false,
            pulse: Pulse::default(),
            scope: cx.entity_id().as_u64(),
            glass: look(cx).glass,
            _subs: subs,
        };
        p.follow(window, cx);
        p.watch(window, cx);
        p.home(window, cx);
        p
    }
    /// The terminals beside the chats, as many as the desk has.
    fn follow_shells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let desk = &self.host.read(cx).desk;
        let all: Vec<_> = desk.shells.iter().map(|s| (s.n, s.id.clone())).collect();
        let had = matches!(self.here(window, cx), Seat::Shell(_));
        self.shells.retain(|s| all.iter().any(|a| a.0 == s.0));
        for (n, id) in all {
            if self.shell(n, cx).is_none() {
                let (host, me) = (self.host.clone(), cx.weak_entity());
                let t = cx.new(|cx| Terminal::new(Whose::Own(n), id, host, me, window, cx));
                self.shells.push((n, t))
            }
        }
        for (_, t) in &self.shells {
            t.update(cx, |t, cx| t.follow(cx))
        }
        // the one that was typed in has ended
        if had && matches!(self.here(window, cx), Seat::Talk(_)) {
            let me = cx.weak_entity();
            window.defer(cx, move |w, cx| {
                me.update(cx, |p, cx| p.home(w, cx)).ok();
            })
        }
    }
    /// The place of the screens, as long as they stand here.
    fn follow_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.host.read(cx).desk.grid.find(Seat::Stage).is_some();
        if here == self.stage.is_some() {
            return;
        }
        if here {
            let (host, me) = (self.host.clone(), cx.weak_entity());
            self.stage = Some(cx.new(|cx| Stage::new(host, me, false, window, cx)));
            return;
        }
        let had = self.here(window, cx) == Seat::Stage;
        if self.floor.whole == Some(Seat::Stage) {
            self.floor.whole = None
        }
        self.stage = None;
        if had {
            let me = cx.weak_entity();
            window.defer(cx, move |w, cx| {
                me.update(cx, |p, cx| p.home(w, cx)).ok();
            })
        }
    }
    /// This engine has them, and they are not switched off.
    pub fn screens(&self, cx: &App) -> bool {
        let d = &self.host.read(cx).desk;
        d.screens && d.config.agent.screens.on != Some(false)
    }
    /// They come beside the chat, or go when they are there. An address is opened at once.
    fn screen(&mut self, rest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let address = rest.trim();
        let stage = &self.host.read(cx).desk.stage;
        let (whose, shown) = (stage.whose.clone(), stage.shown);
        let front = self.host.read(cx).desk.front().key();
        if address.is_empty() && shown && whose == front {
            return self.close(Seat::Stage, window, cx);
        }
        self.floor.whole = None;
        self.chat(cx, |t, d, _| match address {
            "" => d.raise_stage(t),
            at => d.show(
                t,
                argonaut_client::protocol::SceneOpen {
                    address: Some(at.into()),
                    ..Default::default()
                },
            ),
        });
        self.follow_stage(window, cx);
        self.enter(Seat::Stage, window, cx)
    }
    pub fn shell(&self, n: u32, _: &App) -> Option<Entity<Terminal>> {
        self.shells.iter().find(|s| s.0 == n).map(|s| s.1.clone())
    }
    /// Where the keyboard is: in a terminal or a screen, or else in the chat in front.
    pub fn here(&self, window: &Window, cx: &App) -> Seat {
        let looks = |s: &Entity<Stage>| s.read(cx).has_keys(window, cx);
        if self.stage.as_ref().is_some_and(looks) {
            return Seat::Stage;
        }
        let typed = |s: &&(u32, Entity<Terminal>)| s.1.read(cx).glass.is_focused(window);
        match self.shells.iter().find(typed) {
            Some(s) => Seat::Shell(s.0),
            None => Seat::Talk(self.front(cx)),
        }
    }
    pub fn enter(&mut self, seat: Seat, window: &mut Window, cx: &mut Context<Self>) {
        match seat {
            Seat::Shell(n) => {
                if let Some(t) = self.shell(n, cx) {
                    window.focus(&t.read(cx).glass.clone(), cx)
                }
            }
            Seat::Talk(id) => {
                self.face(id, cx);
                self.home(window, cx)
            }
            Seat::Stage => {
                if let Some(s) = self.stage.clone() {
                    s.update(cx, |s, cx| s.enter(window, cx))
                }
            }
            Seat::Hole => {}
        }
        cx.notify()
    }
    /// A terminal has got the keyboard.
    pub fn typed_in(&mut self, n: u32, cx: &mut Context<Self>) {
        self.typed = Some(n);
        self.drawer = false;
        self.close_pane(cx);
        cx.notify()
    }
    /// Where a new terminal has room: under the chat in front, and when one is there already on the right, one under
    /// the other.
    fn beneath(&self, window: &Window, cx: &App) -> (Seat, To) {
        let high = crate::frame::room(window).1 - TOP - EDGE;
        let grid = &self.host.read(cx).desk.grid;
        let front = Seat::Talk(self.front(cx));
        let more = |cells: usize, each: f32| high / (cells + 1) as f32 >= each;
        let shells = |p: &&argonaut_client::grid::Pile| {
            let is = |c: &argonaut_client::grid::Cell| matches!(c.seat, Seat::Shell(_));
            p.cells.iter().all(is) && more(p.cells.len(), 250.)
        };
        if let Some(c) = grid.piles.iter().find(shells).and_then(|p| p.cells.last()) {
            return (c.seat, To::Down);
        }
        let alone = grid
            .find(front)
            .is_some_and(|(i, _)| grid.piles[i].cells.len() == 1);
        let down = alone && more(1, 300.);
        (front, if down { To::Down } else { To::Right })
    }
    /// A new terminal, and one types in it.
    pub fn terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let why = self.off("terminal", cx);
        if !why.is_empty() {
            return self.hint(why, cx);
        }
        self.drawer = false;
        self.floor.whole = None;
        let (by, side) = self.beneath(window, cx);
        let n = self
            .host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.terminal(by, side)));
        self.follow_shells(window, cx);
        if let Some(n) = n {
            self.enter(Seat::Shell(n), window, cx)
        }
    }
    /// From the chat into the terminal and back. There is always one to go to.
    fn cross(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.typed.filter(|n| self.shell(*n, cx).is_some());
        let last = last.or(self.shells.first().map(|s| s.0));
        match (self.here(window, cx), last) {
            (Seat::Shell(_), _) => {
                let id = self.front(cx);
                self.enter(Seat::Talk(id), window, cx)
            }
            (_, Some(n)) => {
                if self.floor.whole != Some(Seat::Shell(n)) {
                    self.floor.whole = None
                }
                self.enter(Seat::Shell(n), window, cx)
            }
            _ => self.terminal(window, cx),
        }
    }
    pub fn close(&mut self, seat: Seat, window: &mut Window, cx: &mut Context<Self>) {
        match seat {
            Seat::Talk(id) => self.shut(id, window, cx),
            Seat::Shell(n) => {
                let was = self.here(window, cx);
                self.host
                    .update(cx, |h, cx| h.with_desk(cx, |d| d.end_shell(n)));
                self.follow_shells(window, cx);
                if was == seat {
                    self.home(window, cx)
                }
                cx.notify()
            }
            Seat::Stage => {
                let was = self.here(window, cx);
                self.host.update(cx, |h, cx| {
                    h.with_desk(cx, |d| {
                        let whose = d.stage.whose.clone();
                        d.stage.lower(&whose)
                    })
                });
                self.follow_stage(window, cx);
                if was == seat {
                    self.home(window, cx)
                }
                cx.notify()
            }
            Seat::Hole => {}
        }
    }
    /// A column for every chat that is open.
    pub fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.follow_shells(window, cx);
        self.follow_stage(window, cx);
        // another chat has come to the front: what is beside belongs to that one now
        if let Some(kind) = self.side {
            let front = self.host.read(cx).desk.front();
            if self.beside.read(cx).whose != Some((front.id, front.current.clone())) {
                let me = cx.weak_entity();
                window.defer(cx, move |w, cx| {
                    me.update(cx, |p, cx| p.fill(kind, w, cx)).ok();
                })
            }
        }
        let ids = self.host.read(cx).desk.order();
        let have: Vec<TalkId> = self.columns.iter().map(|c| c.read(cx).id).collect();
        if ids == have {
            return;
        }
        let old = std::mem::take(&mut self.columns);
        for id in ids {
            let was = old.iter().find(|c| c.read(cx).id == id).cloned();
            self.columns.push(was.unwrap_or_else(|| {
                let (host, ear, spots) = (self.host.clone(), self.ear.clone(), self.spots.clone());
                let me = cx.weak_entity();
                let c = cx.new(|cx| Column::new(id, host, me, ear, spots, window, cx));
                cx.observe(&c, |_, _, cx| cx.notify()).detach();
                c
            }))
        }
    }
    /// The engine sends no notices about a chat that is looked at.
    fn watch(&mut self, window: &Window, cx: &mut Context<Self>) {
        let on = window.is_window_active();
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.watch(on)))
    }
    fn said(&mut self, said: &Said, window: &mut Window, cx: &mut Context<Self>) {
        match said {
            Said::Summon => window.activate_window(),
            // the small one does it by itself
            Said::StepAside(id) | Said::StepBack(id) if self.host.read(cx).desk.is_small(*id) => {}
            Said::StepAside(_) => window.minimize_window(),
            Said::StepBack(_) => window.activate_window(),
            Said::PasteText(id) => {
                if let Some(c) = self.column(*id, cx) {
                    c.update(cx, |c, cx| c.foot.area.update(cx, |a, cx| a.paste(cx)))
                }
            }
            Said::Answered(id, _) => {
                if *id == self.host.read(cx).desk.front {
                    self.home(window, cx)
                }
            }
            Said::Reopened => {
                self.follow(window, cx);
                self.home(window, cx)
            }
            Said::Visit(url) => cx.open_url(url),
            Said::Copied(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()))
            }
            Said::Saved(_) | Said::Quick(_) => {}
        }
    }

    // ── which chats ──
    pub fn front(&self, cx: &App) -> TalkId {
        self.host.read(cx).desk.front
    }
    pub fn column(&self, id: TalkId, cx: &App) -> Option<Entity<Column>> {
        self.columns.iter().find(|c| c.read(cx).id == id).cloned()
    }
    pub fn front_column(&self, cx: &App) -> Option<Entity<Column>> {
        self.column(self.front(cx), cx)
    }
    pub fn face(&mut self, id: TalkId, cx: &mut Context<Self>) {
        if self.front(cx) != id {
            self.host
                .update(cx, |h, cx| h.with_desk(cx, |d| d.face(id)));
            // the panels go over to the chat that has come to the front
            self.pane = None;
            self.more = None;
        }
    }
    /// Someone writes there.
    pub fn wrote_in(&mut self, id: TalkId, cx: &mut Context<Self>) {
        self.face(id, cx);
        self.close_pane(cx);
        cx.notify()
    }
    pub fn open(&mut self, chat: &str, cx: &mut Context<Self>) {
        self.drawer = false;
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.open(chat)));
        cx.notify()
    }
    pub fn another(&self, cx: &App) -> bool {
        !self.host.read(cx).desk.full()
    }
    pub fn more(&mut self, chat: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        self.floor.whole = None;
        self.host.update(cx, |h, cx| h.beside(chat, cx));
        self.follow(window, cx);
        self.home(window, cx)
    }
    /// A new chat under this one.
    pub fn under(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        self.floor.whole = None;
        self.host.update(cx, |h, cx| {
            h.with_desk(cx, |d| d.add("", Seat::Talk(d.front), To::Down));
        });
        self.follow(window, cx);
        self.home(window, cx)
    }
    pub fn shut(&mut self, id: TalkId, window: &mut Window, cx: &mut Context<Self>) {
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.shut(id)));
        self.follow(window, cx);
        self.home(window, cx)
    }
    pub fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<_> = self.host.read(cx).desk.grid.seats().collect();
        let here = self.here(window, cx);
        let at = all.iter().position(|s| *s == here).unwrap_or(0) as isize;
        let at = (at + by).clamp(0, all.len() as isize - 1);
        self.enter(all[at as usize], window, cx)
    }
    /// To the next one, and from the last to the first.
    pub fn around(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let all: Vec<_> = self.host.read(cx).desk.grid.seats().collect();
        let here = self.here(window, cx);
        let last = all.last() == Some(&here);
        self.step(if last { -(all.len() as isize) } else { 1 }, window, cx)
    }
    pub fn hidden(&self) -> usize {
        self.floor.hidden()
    }
    pub fn place(&self, cx: &App) -> String {
        let d = &self.host.read(cx).desk;
        let at = d.grid.seats().position(|s| s == Seat::Talk(d.front));
        format!("{} / {}", at.unwrap_or(0) + 1, d.grid.len())
    }

    // ── where the keyboard is ──
    pub fn home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        if let Some(c) = self.front_column(cx) {
            c.update(cx, |c, cx| c.focus_in(window, cx))
        }
        cx.notify()
    }
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.front_column(cx);
        if let Some(c) = front.filter(|c| c.read(cx).call.is_some()) {
            return c.update(cx, |c, cx| c.hang_up(window, cx));
        }
        if self.ear.read(cx).on() {
            self.ear.update(cx, |e, cx| e.cancel(cx))
        } else if self.settings.is_some() {
            self.settings = None
        } else if self.full.is_some() {
            return self.uncover(window, cx);
        } else if self.more.as_ref().is_some_and(|m| m.read(cx).open) {
            return self.shut_more(window, cx);
        } else if self.pane.is_some() {
            self.close_pane(cx)
        } else if self.side.is_some() {
            self.side = None
        } else if self.drawer {
            self.drawer = false
        }
        self.home(window, cx)
    }
    pub fn tab(&mut self, by: i32, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.host.read(cx);
        if by > 0 && host.prefs().tab_plan && host.desk.typed {
            let id = host.desk.front;
            self.host.update(cx, |h, cx| {
                h.with_talk(id, cx, |t, d, now| t.toggle(Mode::Plan, d, now))
            });
        } else if by > 0 {
            window.focus_next(cx)
        } else {
            window.focus_prev(cx)
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (k, m) = (&*e.keystroke.key, e.keystroke.modifiers);
        // these keys get a new meaning, and not the one they have
        if window.context_stack().iter().any(|c| c.contains("Taking")) {
            return;
        }
        let keys = &self.host.read(cx).keys;
        // the palette is over everything, and only its own shortcut is heard through it
        if self.palette.as_ref().is_some_and(|p| p.read(cx).open) {
            if keys.find(&pressed(&e.keystroke, keys.mac())) == Some("palette") {
                self.shut_palette(true, window, cx);
                cx.stop_propagation()
            }
            return;
        }
        let inside = window
            .context_stack()
            .iter()
            .any(|c| c.contains("Terminal"));
        let chord = pressed(&e.keystroke, keys.mac());
        let id = match inside {
            true => within(&chord, keys),
            false => keys.find(&chord),
        };
        if let Some(id) = id.map(str::to_owned) {
            let walks = keys::named(&id).is_some_and(|a| a.walks());
            // a chat that is opened by a key that is held would be six of them
            if e.is_held && !walks || self.does(&id, k, window, cx) {
                cx.stop_propagation()
            }
            return;
        }
        // a program that runs gets every other key
        if inside {
            return;
        }
        // in the settings a key that is held walks on from field to field
        if e.is_held && once(k, m) && (k != "tab" || self.settings.is_none() && self.full.is_none())
        {
            return cx.stop_propagation();
        }
        match k {
            "escape" if self.holds() => self.let_go(cx),
            "escape" if self.drawer => self.escape(window, cx),
            _ => return,
        }
        cx.stop_propagation()
    }
    /// What a shortcut means, and the key for those that are on several. False when there is nothing to do, then the
    /// key goes on to what is written in.
    pub fn does(
        &mut self,
        id: &str,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let several = self.several(cx);
        let here = self.here(window, cx);
        // what belongs to the chats is not behind the settings
        if self.settings.is_some()
            && !matches!(id, "settings" | "list" | "close" | "stop" | "palette")
        {
            self.settings = None;
            cx.notify()
        }
        // a yes and a no are for the chosen chat there
        if let Some(Full::Tiles(t)) = self.full.clone()
            && matches!(id, "allow" | "deny")
        {
            return t.update(cx, |t, cx| t.answer(id == "allow", cx));
        }
        if self.full.is_some()
            && !matches!(
                id,
                "tiles" | "usage" | "git" | "film" | "list" | "close" | "stop" | "palette"
            )
        {
            self.uncover(window, cx)
        }
        if let Some(name) = recipe::of_key(id) {
            self.recipe(name, "", true, window, cx);
            return true;
        }
        match id {
            "tiles" => self.command("overview", "", window, cx),
            "usage" => self.command("spent", "", window, cx),
            "git" | "film" | "screen" => self.command(id, "", window, cx),
            "close" if self.full.is_some() => self.uncover(window, cx),
            "new" | "below" | "beside" | "free" | "retry" => self.command(id, "", window, cx),
            "close" if self.settings.is_some() => self.shut_settings(window, cx),
            "close" if several => self.close(here, window, cx),
            "close" if cfg!(target_os = "macos") => window.remove_window(),
            "back" => self.back(window, cx),
            "number" => {
                let n = key.parse::<usize>().unwrap_or(1);
                let all: Vec<_> = self.host.read(cx).desk.grid.seats().collect();
                // the last key is for the last one, as in a browser
                let seat = if n == 9 { all.last() } else { all.get(n - 1) };
                if let Some(seat) = seat {
                    self.enter(*seat, window, cx)
                }
            }
            "next" => self.step(1, window, cx),
            "before" => self.step(-1, window, cx),
            "zoom" if several => self.whole(here, window, cx),
            "go" | "carry" if several => {
                let side = match key {
                    "left" => To::Left,
                    "right" => To::Right,
                    "up" => To::Up,
                    _ => To::Down,
                };
                if id == "carry" {
                    self.carry(side, window, cx)
                } else {
                    self.go(side, window, cx)
                }
            }
            "write" => self.home(window, cx),
            "model" | "effort" => {
                let front = self.front(cx);
                self.flip(
                    front,
                    if id == "model" { "model" } else { "effort" },
                    window,
                    cx,
                )
            }
            "several" => self.command("several", "", window, cx),
            "small" => crate::run::quick(cx),
            "read" | "talk" => self.command(id, "", window, cx),
            "speak" => {
                if let Some(c) = self.front_column(cx) {
                    c.update(cx, |c, cx| c.speak(window, cx))
                }
            }
            "allow" | "deny" => {
                let d = &self.host.read(cx).desk;
                let t = d.front();
                // without a question it is a key like any other, and erasing a word is not a no
                let Some(step) = t
                    .waiting()
                    .filter(|_| id == "allow" || t.draft.is_empty())
                    .map(|p| p.id.clone())
                else {
                    return false;
                };
                self.chat(cx, |t, d, _| t.allow(&step, id == "allow", false, d))
            }
            "stop" => {
                let d = &self.host.read(cx).desk;
                if !d.front().busy(d) {
                    return false;
                }
                self.command("stop", "", window, cx)
            }
            "list" => self.toggle_list(window, cx),
            "palette" => self.open_palette(window, cx),
            "find" => self.find(window, cx),
            "seek" => self.command("find", "", window, cx),
            "side" => self.aside(window, cx),
            "terminal" => self.cross(window, cx),
            "diff" | "help" => {
                let kind = Side::kind(id);
                if self.side == Some(kind) {
                    self.dismiss(window, cx)
                } else {
                    self.command(id, "", window, cx)
                }
            }
            "settings" if self.settings.is_some() => self.shut_settings(window, cx),
            "settings" => self.settings("models", window, cx),
            _ => return false,
        }
        true
    }
    /// The chat that was closed last stands there again.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = &self.host.read(cx).desk;
        let why = match () {
            _ if d.full() => "there is no room for one more",
            _ if !d.may_go_back() => "nothing was closed here",
            _ => "",
        };
        if !why.is_empty() {
            return self.hint(why, cx);
        }
        self.drawer = false;
        self.floor.whole = None;
        self.host.update(cx, |h, cx| h.with_desk(cx, |d| d.back()));
        self.follow(window, cx);
        self.home(window, cx)
    }
    /// Nobody has the keyboard after a click on an answer. Who writes then means the chat in front.
    fn write(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) || self.settings.is_some() || self.full.is_some() {
            return;
        }
        let Some(c) = self.front_column(cx) else {
            return;
        };
        let Some(letters) = written(&e.keystroke) else {
            return;
        };
        c.update(cx, |c, cx| c.write(letters, window, cx));
        cx.stop_propagation()
    }
    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.roomy {
            self.host.update(cx, |h, cx| h.set(cx, |p| p.list = true))
        } else {
            self.drawer = true
        }
        self.chats.update(cx, |c, cx| c.focus_in(window, cx));
        cx.notify()
    }
    pub fn toggle_list(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.roomy {
            self.host
                .update(cx, |h, cx| h.set(cx, |p| p.list = !p.list))
        } else {
            self.drawer = !self.drawer
        }
        cx.notify()
    }

    // ── the palette ──
    pub fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pane(cx);
        self.palette = Some(Palette::new(self.host.clone(), self, window, cx));
        cx.notify()
    }
    /// `home`: one goes on where one was.
    pub fn shut_palette(&mut self, home: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &self.palette {
            p.update(cx, |p, cx| {
                p.open = false;
                cx.notify()
            })
        }
        match &self.settings {
            Some(s) if home => window.focus(&s.focus_handle(cx), cx),
            _ if home && self.full.is_some() => {
                let focus = self.full.as_ref().map(|f| f.focus(cx));
                window.focus(&focus.unwrap_or(self.focus.clone()), cx)
            }
            _ if home => self.home(window, cx),
            _ => {}
        }
        cx.notify()
    }
    /// What was picked in the palette happens, and it goes.
    pub fn picked(
        &mut self,
        hit: Hit,
        words: &str,
        beside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hit.off.is_empty() {
            return;
        }
        self.shut_palette(false, window, cx);
        if !matches!(hit.go, Go::Setting(..) | Go::Key("settings")) {
            self.settings = None
        }
        if !matches!(hit.go, Go::Key("tiles" | "usage" | "git" | "film")) {
            self.uncover(window, cx)
        }
        self.home(window, cx);
        // a chat that is not empty stays where it is
        let fresh = |p: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            let used = |t: &argonaut_client::Talk| !t.current.is_empty() || t.sent();
            match beside {
                true => p.more("", w, cx),
                false if used(p.host.read(cx).desk.front()) => p.command("new", "", w, cx),
                false => {}
            }
        };
        match hit.go {
            Go::Key(id) => {
                self.does(id, "", window, cx);
            }
            Go::Slash(name) => self.command(name, "", window, cx),
            Go::Chat(id) if beside => self.more(&id, window, cx),
            Go::Chat(id) => self.open(&id, cx),
            Go::Recipe(name) => {
                if beside {
                    self.more("", window, cx)
                }
                self.recipe(&name, "", true, window, cx)
            }
            Go::Model(id) => self.chat(cx, |t, d, now| t.pick(&id, d, now)),
            Go::Folder(path) => {
                fresh(self, window, cx);
                self.chat(cx, |t, d, now| t.work_in(&path, d, now))
            }
            Go::Setting(page, Some(row)) => self.setting(page, row, window, cx),
            Go::Setting(page, None) => self.settings(page, window, cx),
            Go::Ask => {
                fresh(self, window, cx);
                self.chat(cx, |t, d, now| {
                    t.send(words, None, d, now);
                })
            }
        }
        cx.notify()
    }
    /// It comes down a little, over everything else.
    fn over_all(
        &mut self,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let palette = self.palette.clone()?;
        let open = palette.read(cx).open;
        let rise = motion::rise(
            key((k, "palette", palette.entity_id())),
            open,
            (300., Ease::Back(1.1)),
            (150., Ease::In),
        );
        if !open && rise <= 0. {
            self.palette = None;
            return None;
        }
        let (wide, high) = crate::frame::room(window);
        let w = 640f32.min(wide - 32.);
        let size = 0.95 + 0.05 * rise;
        let top = (high * 0.12).min(110.) - 16. * (1. - rise);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("beside-palette")
                        .absolute()
                        .inset_0()
                        .when(open, |d| d.occlude())
                        .child(veil(rise.clamp(0., 1.), l))
                        .on_click(cx.listener(|p, _, w, cx| p.shut_palette(true, w, cx))),
                )
                .child(
                    div()
                        .absolute()
                        .left(u((wide - w * size) / 2.))
                        .top(u(top))
                        .w(u(w * size))
                        .opacity((rise * 1.6).clamp(0., 1.))
                        .child(scaled(size, palette)),
                )
                .into_any_element(),
        )
    }

    // ── panels: what belongs to the next question grows out of its button, the rest opens on the side ──
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        match name {
            "mode" | "context" | "model" => self.open_pane(name, window, cx),
            "effort" | "capabilities" => self.open_pane("effort", window, cx),
            "hooks" | "schedule" | "servers" => self.settings("automation", window, cx),
            "commands" => self.settings("commands", window, cx),
            _ => {
                let kind = Side::kind(name);
                self.close_pane(cx);
                self.drawer = false;
                self.side = Some(kind);
                self.lately = kind;
                self.fill(kind, window, cx)
            }
        }
        cx.notify()
    }
    /// The panel beside shows this of the chat in front.
    fn fill(&mut self, kind: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(c) = self.front_column(cx) {
            let to = c.update(cx, |c, cx| c.hands(cx));
            self.beside.update(cx, |s, cx| s.show(kind, to, window, cx))
        }
    }
    /// The panel beside goes, and one writes on.
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side = None;
        self.home(window, cx)
    }
    fn open_pane(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let kind = match name {
            "mode" => "mode",
            "effort" => "effort",
            "context" => "context",
            _ => "model",
        };
        let to = {
            let Some(c) = self.front_column(cx) else {
                return;
            };
            c.update(cx, |c, cx| c.hands(cx))
        };
        // one that is open only turns to something else
        match &self.pane {
            Some(p) if p.read(cx).open => p.update(cx, |p, cx| p.turn(kind, window, cx)),
            _ => {
                let p = cx.new(|cx| Pane::new(kind, to, window, cx));
                self.pane = Some(p)
            }
        }
    }
    pub fn close_pane(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.pane {
            p.update(cx, |p, cx| {
                p.open = false;
                cx.notify()
            })
        }
    }
    pub fn pane_kind(&self, cx: &App) -> &'static str {
        self.pane
            .as_ref()
            .map(|p| p.read(cx))
            .filter(|p| p.open)
            .map_or("", |p| p.kind)
    }
    /// A click on a button of the composer.
    pub fn flip(
        &mut self,
        id: TalkId,
        name: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.face(id, cx);
        if self.pane_kind(cx) == name {
            self.close_pane(cx);
            self.home(window, cx)
        } else {
            self.show(name, window, cx)
        }
    }
    pub fn aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.side.is_some() {
            self.side = None;
            self.home(window, cx)
        } else {
            let was = if ["handoff", "export"].contains(&self.lately) {
                "chat"
            } else {
                self.lately
            };
            self.show(was, window, cx)
        }
    }
    pub fn settings(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_pane(cx);
        let name = name.to_owned();
        match &self.settings {
            Some(s) => s.update(cx, |s, cx| s.go(&name, window, cx)),
            None => {
                let Some(c) = self.front_column(cx) else {
                    return;
                };
                let to = c.update(cx, |c, cx| c.hands(cx));
                self.settings = Some(cx.new(|cx| Settings::new(&name, to, window, cx)))
            }
        }
        cx.notify()
    }
    /// The same, and one row of the page lights up.
    pub fn setting(
        &mut self,
        name: &str,
        row: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings(name, window, cx);
        if let Some(s) = &self.settings {
            s.update(cx, |s, cx| s.aim(row, cx))
        }
    }
    /// The chats all at once, and back.
    fn overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.full, Some(Full::Tiles(_))) {
            return self.uncover(window, cx);
        }
        let (host, me) = (self.host.clone(), cx.weak_entity());
        let tiles = cx.new(|cx| Tiles::new(host, me, window, cx));
        self.cover(Full::Tiles(tiles), cx)
    }
    fn usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.full, Some(Full::Usage(_))) {
            return self.uncover(window, cx);
        }
        let (host, me) = (self.host.clone(), cx.weak_entity());
        let usage = cx.new(|cx| Usage::new(host, me, window, cx));
        self.cover(Full::Usage(usage), cx)
    }
    fn changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.full, Some(Full::Repo(_))) {
            return self.uncover(window, cx);
        }
        let (host, me) = (self.host.clone(), cx.weak_entity());
        let repo = cx.new(|cx| Repo::new(host, me, window, cx));
        self.cover(Full::Repo(repo), cx)
    }
    /// How the files of this chat have become what they are, from this answer on or from the start.
    pub fn film(&mut self, answer: Option<Text>, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.full, Some(Full::Film(_))) {
            return self.uncover(window, cx);
        }
        let (host, me) = (self.host.clone(), cx.weak_entity());
        let film = cx.new(|cx| Film::new(host, me, answer, window, cx));
        self.cover(Full::Film(film), cx)
    }
    /// The chats of other agents, to go on with them here.
    fn others(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.full, Some(Full::Bring(_))) {
            return self.uncover(window, cx);
        }
        let (host, me) = (self.host.clone(), cx.weak_entity());
        let bring = cx.new(|cx| Bring::new(host, me, window, cx));
        self.cover(Full::Bring(bring), cx)
    }
    fn large(&mut self, source: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        let large = cx.new(|cx| Large::new(source, me, window, cx));
        self.cover(Full::Large(large), cx)
    }
    /// The notes that were written there are a question, and one sees what becomes of it.
    pub fn send_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut sent = false;
        self.chat(cx, |t, d, now| sent = t.send_notes(d, now));
        if sent {
            self.uncover(window, cx)
        }
    }
    /// A question that comes from another page than the one it is asked in.
    pub fn ask_beside(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.uncover(window, cx);
        self.chat(cx, |t, d, now| {
            t.send_beside(text, vec![], d, now);
        })
    }
    fn cover(&mut self, with: Full, cx: &mut Context<Self>) {
        self.close_pane(cx);
        self.settings = None;
        self.drawer = false;
        self.full = Some(with);
        self.host.update(cx, |h, _| h.desk.covered = true);
        cx.notify()
    }
    pub fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.full.take().is_some() {
            self.host.update(cx, |h, cx| {
                h.with_desk(cx, |d| (d.covered, d.film) = (false, None));
            });
            self.home(window, cx)
        }
    }
    pub fn shut_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.home(window, cx)
    }
    pub fn jump(&mut self, k: &RowKey, window: &mut Window, cx: &mut Context<Self>) {
        if !self.docks(window, cx) {
            self.side = None
        }
        if let Some(c) = self.front_column(cx) {
            c.update(cx, |c, cx| c.jump(k, window, cx))
        }
        cx.notify()
    }
    pub fn jump_step(&mut self, step: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.docks(window, cx) {
            self.side = None
        }
        if let Some(c) = self.front_column(cx) {
            c.update(cx, |c, cx| c.jump_step(step, window, cx))
        }
        cx.notify()
    }

    // ── the commands of the composer ──
    /// Why one can not be used now, nothing when it can.
    pub fn off(&self, name: &str, cx: &App) -> &'static str {
        let d = &self.host.read(cx).desk;
        let t = d.front();
        let busy = t.busy(d);
        let is = |names: &[&str]| names.contains(&name);
        match () {
            _ if is(&["effort", "capabilities", "context", "doctor", "compact"]) && !d.engine => {
                "not in this version"
            }
            _ if is(&[
                "compact", "retry", "resume", "pause", "stop", "diff", "fork", "handoff", "export",
                "timeline", "verify",
            ]) && t.messages.is_empty()
                && t.current.is_empty() =>
            {
                "the chat is empty"
            }
            _ if is(&["compact", "retry", "resume", "fork"]) && busy => {
                "wait for the current answer"
            }
            _ if is(&["pause", "stop"]) && !busy => "nothing runs",
            _ if name == "terminal" && !d.shells_too => "not in this version",
            _ if name == "film" && !d.films => "not in this version",
            _ if name == "screen" && !d.screens => "not in this version",
            _ if name == "screen" && !self.screens(cx) => "it is switched off in the settings",
            _ if name == "film" && t.current.is_empty() => "nothing was done here yet",
            _ if name == "git" && !d.gits || name == "import" && !d.brings => "not in this version",
            _ if name == "git" && t.project.is_empty() => "this chat works in no folder",
            _ if name == "several" && !t.alone(d).is_empty() => t.alone(d),
            _ if is(&["beside", "below", "terminal", "several"]) && d.full() => {
                "there is no room for one more"
            }
            _ if is(&["find", "seek", "read"]) && t.messages.is_empty() => {
                "nothing was said here yet"
            }
            _ if name == "back" && !d.may_go_back() => "nothing was closed here",
            _ if name == "close" && d.talks.len() == 1 => "it is the only chat",
            _ if name == "zoom" && d.grid.len() == 1 => "it is the only one",
            _ if name == "free" && t.mode != Mode::Free && !t.may_be_free(d) => {
                "free mode needs a project with a fence around it"
            }
            _ if name == "resume" && !t.goes(d) => "nothing to go on with",
            _ => "",
        }
    }
    fn hint(&self, text: &str, cx: &mut Context<Self>) {
        self.host.update(cx, |h, cx| h.hint(text, cx))
    }
    fn chat(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut argonaut_client::Talk, &mut argonaut_client::Shared, std::time::Instant),
    ) {
        let id = self.front(cx);
        self.host.update(cx, |h, cx| h.with_talk(id, cx, f));
    }
    /// A question that was asked gets a name, to be asked again.
    pub fn keep(&mut self, text: &Text, window: &mut Window, cx: &mut Context<Self>) {
        self.host.update(cx, |h, _| h.keeps = Some(text.clone()));
        self.settings("commands", window, cx)
    }
    /// A question that was kept is asked in the chat in front, or in a new one when it wants that. What is written there
    /// already goes into its blanks.
    pub fn recipe(
        &mut self,
        name: &str,
        given: &str,
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.host.read(cx).desk.front();
        let (project, draft) = (t.project.clone(), t.draft.clone());
        let used = !t.current.is_empty() || t.sent();
        let all = self.host.read(cx).desk.recipes(&project);
        let Some(r) = recipe::named(all, name).cloned() else {
            return self.hint(&format!("there is no /{name} here"), cx);
        };
        let (given, send) = recipe::given(&draft, given, send);
        if r.fresh && used {
            self.chat(cx, |t, _, now| t.write("", now));
            self.command("new", "", window, cx);
            if !project.is_empty() {
                self.chat(cx, |t, d, now| t.work_in(&project, d, now))
            }
        }
        self.home(window, cx);
        if let Some(c) = self.front_column(cx) {
            c.update(cx, |c, cx| c.take_recipe(&r, &given, send, window, cx))
        }
    }
    /// A command of the user has failed in a terminal: the agent looks at it, in a chat that is about this folder.
    pub fn repair(&mut self, n: u32, window: &mut Window, cx: &mut Context<Self>) {
        let desk = &self.host.read(cx).desk;
        let Some((id, at)) = desk.shell(n).map(|s| (s.id.clone(), s.at.clone())) else {
            return;
        };
        let t = desk.front();
        let used = !t.current.is_empty() || t.sent();
        let near = at == t.project || at.starts_with(&format!("{}/", t.project));
        let elsewhere = !t.project.is_empty() && !near;
        let fresh = !used || elsewhere;
        if used && elsewhere {
            self.command("new", "", window, cx)
        }
        // home is no project
        let works = fresh && !near && tilde(&at) != "~";
        self.chat(cx, |t, d, now| {
            if works {
                t.work_in(&at, d, now)
            }
            let text = "This has failed in my terminal. Find out why, and fix it.";
            t.send(text, Some(vec![failed(&id)]), d, now);
        });
        self.home(window, cx)
    }
    pub fn command(&mut self, name: &str, rest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let off = self.off(name, cx);
        if !off.is_empty() {
            return self.hint(off, cx);
        }
        let front = self.front_column(cx);
        // the line itself is no draft
        let slash = self.host.read(cx).desk.front().draft.starts_with('/');
        if slash {
            self.chat(cx, |t, _, now| t.write("", now))
        }
        match name {
            "new" => {
                self.host.update(cx, |h, cx| h.with_desk(cx, |d| d.fresh()));
                self.home(window, cx)
            }
            "beside" => self.more("", window, cx),
            "below" => self.under(window, cx),
            "terminal" => self.terminal(window, cx),
            "screen" => self.screen(rest, window, cx),
            "zoom" => {
                let id = self.front(cx);
                self.whole(Seat::Talk(id), window, cx)
            }
            "close" => {
                let id = self.front(cx);
                self.shut(id, window, cx)
            }
            "overview" => self.overview(window, cx),
            "spent" => self.usage(window, cx),
            "git" => self.changes(window, cx),
            "film" => self.film(None, window, cx),
            "import" => self.others(window, cx),
            "find" => {
                let (c, words) = (front, rest.to_owned());
                if let Some(c) = c {
                    c.update(cx, |c, cx| c.seek(&words, window, cx))
                }
            }
            "read" => {
                if let Some(c) = front {
                    c.update(cx, |c, cx| c.read_aloud(None, window, cx))
                }
            }
            "talk" => {
                if let Some(c) = front {
                    c.update(cx, |c, cx| c.talk_aloud(window, cx))
                }
            }
            "several" => {
                self.show("model", window, cx);
                if let Some(p) = &self.pane {
                    p.update(cx, |p, cx| p.several(cx))
                }
            }
            "effort" if !rest.is_empty() => {
                let known = ["auto", "default"].contains(&rest)
                    || self
                        .host
                        .read(cx)
                        .desk
                        .front()
                        .effort
                        .as_ref()
                        .is_some_and(|e| e.record.values.iter().any(|v| &**v == rest));
                if known {
                    let rest = Text::from(rest);
                    self.chat(cx, |t, d, now| t.set_effort(Scope::Message, rest, d, now))
                } else {
                    self.hint("the server does not offer this effort for this model", cx);
                    self.show("effort", window, cx)
                }
            }
            "plan" => {
                let on = self.host.read(cx).desk.front().mode == Mode::Plan;
                if rest != "exit" || on {
                    self.chat(cx, |t, d, now| t.toggle(Mode::Plan, d, now))
                }
            }
            "free" => self.chat(cx, |t, d, now| t.toggle(Mode::Free, d, now)),
            "mode" => match Mode::read(rest) {
                Some(Mode::Free) => {
                    if self.host.read(cx).desk.front().mode != Mode::Free {
                        self.command("free", "", window, cx)
                    }
                }
                Some(m) if m != Mode::Autonomous => {
                    self.chat(cx, |t, d, now| t.set_mode(m, d, now))
                }
                _ => self.show("mode", window, cx),
            },
            "compact" => {
                let keep = rest.to_owned();
                self.chat(cx, |t, d, _| {
                    t.inspect(d);
                    t.compact(&keep, argonaut_client::Compacting::Local, d)
                });
                self.show("context", window, cx)
            }
            "retry" => {
                let last = self
                    .host
                    .read(cx)
                    .desk
                    .front()
                    .answered()
                    .map(|m| m.id.clone());
                if let (Some(c), Some(id)) = (front, last) {
                    c.update(cx, |c, cx| c.retry(&id, cx))
                }
            }
            "resume" => {
                if let Some(c) = front {
                    c.update(cx, |c, cx| c.go_on(cx))
                }
            }
            "pause" => self.chat(cx, |t, d, _| t.pause(d)),
            "stop" => self.chat(cx, |t, d, _| t.stop(d)),
            "fork" => self.chat(cx, |t, d, _| {
                if let Some(id) = t.answered().map(|m| m.id.clone()) {
                    d.tell(Command::Fork {
                        chat: t.current.clone(),
                        id,
                    })
                }
            }),
            "remember" => {
                let fact = rest.to_owned();
                if !fact.is_empty() {
                    self.chat(cx, |t, d, now| {
                        let project = !t.project.is_empty();
                        d.tell(Command::Memory {
                            chat: t.current.clone(),
                            act: MemoryAct::Save {
                                scope: if project { "project" } else { "global" }.into(),
                                text: fact,
                                id: None,
                            },
                        });
                        t.hint(
                            if project {
                                "saved for this project"
                            } else {
                                "saved for every chat"
                            },
                            now,
                        )
                    })
                }
                self.show("memory", window, cx)
            }
            "export" => {
                let words: Vec<_> = rest.split_whitespace().collect();
                let format = if words.contains(&"json") {
                    "json"
                } else {
                    "md"
                };
                let output = words.contains(&"output");
                self.chat(cx, |t, d, _| {
                    // what was asked for, the text comes later
                    t.export = Some(std::sync::Arc::new(ExportPreview {
                        format: format.into(),
                        output,
                        ..Default::default()
                    }));
                    d.tell(Command::Export {
                        chat: t.current.clone(),
                        format: format.into(),
                        output,
                        preview: true,
                        seal: None,
                        offset: None,
                    })
                });
                self.show("export", window, cx)
            }
            name => self.show(name, window, cx),
        }
    }

    // ── how it looks ──
    fn wide(&self, window: &Window) -> f32 {
        crate::frame::room(window).0 - 2. * EDGE
    }
    fn piles(&self, cx: &App) -> usize {
        self.host.read(cx).desk.grid.piles.len()
    }
    /// The least a talk needs.
    fn narrow(&self) -> f32 {
        if self.columns.len() > 1 { 430. } else { 560. }
    }
    /// There is room for the panel beside the talk.
    fn docks(&self, window: &Window, cx: &App) -> bool {
        self.wide(window) >= BESIDE + self.narrow() * self.piles(cx) as f32
    }
}

impl Focusable for Page {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        window.set_rem_size(px(16. * l.zoom));
        motion::begin(self.scope, l.speed);
        if self.glass != l.glass {
            self.glass = l.glass;
            window.set_background_appearance(crate::run::behind(l.glass))
        }
        // a field that was left gives the keyboard to nobody, and then no shortcut would work
        if window.focused(cx).is_none() {
            let to = match &self.settings {
                Some(s) => s.focus_handle(cx),
                None => self.focus.clone(),
            };
            window.focus(&to, cx)
        }
        let one = f32::from(at(1., window));
        let wide = self.wide(window);
        let high = crate::frame::room(window).1 - TOP - EDGE;
        let several = self.piles(cx);
        let narrow = self.narrow();
        let docks = self.docks(window, cx);
        let sided = self.side.is_some();
        let spare = wide - if sided && docks { BESIDE } else { 0. };
        self.roomy = spare >= LISTING + narrow * several as f32;
        let listed = self.roomy && self.host.read(cx).prefs().list;
        if self.roomy {
            self.drawer = false
        }
        let k = own(&"page".into(), window);
        self.slide = motion::turn(key((k, "list")), listed, 300., Ease::Quint);
        let inset = LISTING * self.slide;
        let part = motion::go_from(
            key((k, "side")),
            0.,
            sided as u8 as f32,
            if sided { 380. } else { 220. },
            if sided { Ease::Quint } else { Ease::In },
        );
        let floor = wide - inset - if docks { BESIDE * part } else { 0. };

        let least = spare - if listed { LISTING } else { 0. };
        let chats = self.floor(k, floor, high, least, window, cx);
        let list = (self.slide > 0.).then(|| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .w(u(inset))
                .overflow_hidden()
                .opacity(self.slide)
                .child(
                    div()
                        .absolute()
                        .left(u(inset - LISTING))
                        .w(u(LIST))
                        .h_full()
                        .child(self.chats.clone()),
                )
                .child(
                    div()
                        .absolute()
                        .right(u(8.))
                        .top_0()
                        .h_full()
                        .w(px(1.))
                        .bg(l.line),
                )
        });
        let main = div()
            .absolute()
            .left(u(inset))
            .top_0()
            .w(u(floor))
            .h_full()
            .child(chats);
        let beside = (part > 0.).then(|| self.panel(part, docks, wide, &l, window, cx));
        let pane = self.hanging(k, inset, wide, one, window, cx);
        let more = self.dropping(k, wide, high, one, cx);
        let shelf = self.shelf(k, wide, &l, cx);
        let drop = self.hole(k, &l);
        let held = self.hanging_on(k, window, cx);
        let palette = self.over_all(k, &l, window, cx);
        let open = self.settings.is_some();
        let set = motion::go_from(
            key((k, "settings")),
            0.,
            open as u8 as f32,
            if open { 300. } else { 200. },
            Ease::Out,
        );
        if open {
            self.left = self.settings.clone()
        } else if set <= 0. {
            self.left = None
        }
        let settings = self.left.clone();
        let covered = self.full.is_some();
        let over = motion::go_from(
            key((k, "full")),
            0.,
            covered as u8 as f32,
            if covered { 300. } else { 220. },
            Ease::Out,
        );
        if covered {
            self.gone = self.full.clone()
        } else if over <= 0. {
            self.gone = None
        }
        let full = self.gone.clone().map(|f| match f {
            Full::Tiles(t) => t.into_any_element(),
            Full::Usage(u) => u.into_any_element(),
            Full::Repo(r) => r.into_any_element(),
            Full::Large(d) => d.into_any_element(),
            Full::Bring(b) => b.into_any_element(),
            Full::Film(f) => f.into_any_element(),
        });
        // the page goes back a little while another one comes over it
        let under = (1. - set) * (1. - over);
        let all = div()
            .id("page")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context("Page")
            .capture_key_down(cx.listener(Self::key))
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                if words::copies(e, cx) {
                    cx.stop_propagation()
                } else if e.keystroke.key == "escape" {
                    p.escape(w, cx)
                } else {
                    p.write(e, w, cx)
                }
            }))
            .on_drag_move(cx.listener(|p, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                if !p.drops {
                    p.drops = true;
                    cx.notify()
                }
            }))
            .on_drop(cx.listener(|p, files: &ExternalPaths, w, cx| p.dropped(files, w, cx)))
            .rounded_b(u(crate::frame::corner(window)))
            .bg(l.panel)
            .text_color(l.fg)
            .font_family(l.ui.clone())
            .font_features(letters())
            .text_size(u(14.))
            .child(crate::frame::handle())
            // the settings are seen through, so what is under them goes
            .when(under > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .left(u(EDGE))
                        .right(u(EDGE))
                        .top(u(TOP))
                        .bottom(u(EDGE))
                        .opacity(under)
                        .children(list)
                        .child(main)
                        .children(pane)
                        .children(beside)
                        .children(more)
                        .children(shelf),
                )
            })
            .children(full.filter(|_| set < 1.).map(|f| {
                div()
                    .absolute()
                    .inset_0()
                    .opacity(over * (1. - set))
                    .child(f)
            }))
            .children(settings.map(|s| {
                div().absolute().inset_0().opacity(set).child(
                    div()
                        .size_full()
                        .relative()
                        .top(u(24. * (1. - set)))
                        .child(s),
                )
            }))
            .children(palette)
            .children(drop)
            .children(held)
            .child(self.pulse.end());
        crate::frame::framed(all, &l, window, cx)
    }
}

impl Page {
    /// What belongs to the chat in front, beside it or over it.
    fn panel(
        &mut self,
        part: f32,
        docks: bool,
        wide: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let over = !docks;
        let own = if over { 420. } else { BESIDE - 20. };
        let w = own.min(wide - 24.);
        let shift = (if over { w + 30. } else { 70. }) * (1. - part);
        let room = crate::frame::room(window).1 - 14. - EDGE - if over { 24. } else { 0. };
        self.beside.update(cx, |s, _| s.room = room - 48.);
        let body = div()
            .absolute()
            .right(u(if over { 12. - shift } else { -shift }))
            .top(u(if over { 12. } else { 0. }))
            .bottom(u(if over { 12. } else { 0. }))
            .w(u(w))
            .opacity((part * 1.3).min(1.))
            .when(over, |d| d.child(frost(l).absolute().inset(u(-12.))))
            .child(div().size_full().relative().child(self.beside.clone()));
        if !over {
            return body.into_any_element();
        }
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("behind")
                    .absolute()
                    .inset_0()
                    .left(u(-EDGE))
                    .right(u(-EDGE))
                    .bottom(u(-EDGE))
                    .occlude()
                    .child(veil(part, l))
                    .on_click(cx.listener(|p, _, w, cx| {
                        p.side = None;
                        p.home(w, cx)
                    })),
            )
            .child(body)
            .into_any_element()
    }
    /// The panel that grows out of its button.
    fn hanging(
        &mut self,
        k: u64,
        inset: f32,
        wide: f32,
        one: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = self.pane.clone()?;
        let open = pane.read(cx).open;
        let kind = pane.read(cx).kind;
        let rise = motion::rise(
            key((k, "pane", pane.entity_id())),
            open,
            (400., Ease::Back(1.25)),
            (170., Ease::In),
        );
        if !open && rise <= 0. {
            self.pane = None;
            return None;
        }
        let front = self.front(cx);
        let foot = self.spots.at(front, "foot")?;
        let edge = px(EDGE * one);
        let (low, high) = (
            f32::from(foot.left() - edge) / one,
            f32::from(foot.right() - edge) / one,
        );
        let top = f32::from(foot.top()) / one - 14.;
        let from = self
            .spots
            .at(front, kind)
            .or(self.spots.at(front, "model"))
            .unwrap_or(foot);
        let middle = f32::from(from.center().x - edge) / one;
        let w = (if kind == "context" { 400f32 } else { 380. }).min(high - low);
        let x = (middle - w * 0.6).max(low).min(high - w).round();
        let x = motion::go(
            key((k, "pane-x")),
            x,
            if rise > 0.9 { 300. } else { 0. },
            Ease::Quint,
        );
        pane.update(cx, |p, _| (p.room, p.up) = (top - 24., rise));
        let size = 0.8 + 0.2 * rise;
        // it grows out of the button, so that is where it stays
        let shift = (middle - x) * (1. - size);
        let full = crate::frame::room(window).1 - 14. - EDGE;
        let _ = (inset, wide);
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("beside-pane")
                        .absolute()
                        .top(u(-14.))
                        .left(u(-EDGE))
                        .right(u(-EDGE))
                        .h(u(top + 14.))
                        .when(open, |d| {
                            d.occlude().on_click(cx.listener(|p, _, w, cx| {
                                p.close_pane(cx);
                                p.home(w, cx)
                            }))
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .left(u(x + shift))
                        .bottom(u(full - top + 10. - 10. * (1. - rise) - 20. * (1. - size)))
                        .w(u(w * size))
                        .opacity((rise * 1.8).clamp(0., 1.))
                        .child(scaled(size, pane)),
                )
                .into_any_element(),
        )
    }
    /// The chats over the talk in a narrow window.
    fn shelf(&mut self, k: u64, wide: f32, l: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let on = self.drawer && !self.roomy;
        let part = motion::rise(
            key((k, "shelf")),
            on,
            (320., Ease::Quint),
            (220., Ease::Quint),
        );
        if part <= 0. {
            return None;
        }
        self.chats.update(cx, |c, _| c.bare = !self.roomy);
        let w = (wide - 40.).min(300.);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(u(50.))
                .bottom_0()
                .child(
                    div()
                        .id("beside-shelf")
                        .absolute()
                        .inset_0()
                        .left(u(-EDGE))
                        .right(u(-EDGE))
                        .bottom(u(-EDGE))
                        .occlude()
                        .child(veil(part, l))
                        .on_click(cx.listener(|p, _, w, cx| {
                            p.drawer = false;
                            p.home(w, cx)
                        })),
                )
                .child(
                    frost(l)
                        .absolute()
                        .left(u((w + 24.) * (part - 1.)))
                        .top_0()
                        .bottom_0()
                        .w(u(w))
                        .p(u(12.))
                        .opacity((part * 1.4).min(1.))
                        .child(self.chats.clone()),
                )
                .into_any_element(),
        )
    }
    /// Files can be dropped anywhere.
    fn hole(&self, k: u64, l: &Look) -> Option<AnyElement> {
        let rise = motion::go_from(
            key((k, "drop")),
            0.,
            self.drops as u8 as f32,
            260.,
            Ease::Out,
        );
        if rise <= 0. {
            return None;
        }
        let hop = if self.drops && motion::moves() {
            motion::steady();
            8. * motion::breath(840.)
        } else {
            0.
        };
        Some(
            div()
                .absolute()
                .inset(u(8. + 12. * (1. - rise)))
                .rounded(u(l.round(24.)))
                .bg(l.bg.alpha(0.78))
                .border_2()
                .border_color(l.accent)
                .opacity(rise)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(u(18.))
                .child(
                    div()
                        .relative()
                        .top(u(hop))
                        .child(icon("download", 40., l.accent)),
                )
                .child(
                    label("drop it here")
                        .text_size(u(20.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(l.accent),
                )
                .into_any_element(),
        )
    }
    /// They belong to the chat they were dropped on.
    fn dropped(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        self.drops = false;
        let at = window.mouse_position();
        // a terminal gets their names
        let term = self.shells.iter().find(|s| s.1.read(cx).under(at));
        if let Some((n, t)) = term.cloned() {
            t.update(cx, |t, cx| t.dropped(files.paths(), cx));
            return self.enter(Seat::Shell(n), window, cx);
        }
        let x = at.x;
        let under = self.columns.iter().find(|c| {
            let id = c.read(cx).id;
            self.spots
                .at(id, "foot")
                .is_some_and(|b| x >= b.left() && x <= b.right())
        });
        if let Some(c) = under.cloned().or_else(|| self.front_column(cx)) {
            let id = c.read(cx).id;
            self.face(id, cx);
            c.update(cx, |c, cx| c.add(files.paths(), cx))
        }
        self.home(window, cx)
    }
}
/// The keys as the list of shortcuts writes them.
pub fn pressed(k: &Keystroke, mac: bool) -> String {
    let m = k.modifiers;
    let held = keys::Held {
        control: m.control,
        alt: m.alt,
        shift: m.shift,
        logo: m.platform,
    };
    keys::chord(&k.key, held, mac)
}
/// The same in a terminal, where most keys are for the program that runs. On a Mac the key of the shortcuts means
/// nothing to one. Elsewhere it is ctrl, and the shortcuts need shift with it.
fn within<'a>(chord: &str, keys: &'a Keys) -> Option<&'a str> {
    let all = keys::caps(chord);
    let has = |k: &str| all[..all.len() - 1].contains(&k);
    if keys.mac() {
        return keys.find(chord).filter(|_| has("main") || has("ctrl"));
    }
    if has("main") && has("shift") {
        let bare = all.iter().filter(|k| **k != "shift").copied();
        return keys
            .find(chord)
            .or_else(|| keys.find(&bare.collect::<Vec<_>>().join("-")));
    }
    let moves = |id: &&str| matches!(*id, "go" | "carry");
    keys.find(chord)
        .filter(|id| has("ctrl") || has("super") || has("main") && has("alt") || moves(id))
}
/// The letters of a key that only writes.
fn written(k: &Keystroke) -> Option<&str> {
    let m = k.modifiers;
    // on a Mac the option key writes too
    if m.control || m.platform || m.function || m.alt && !cfg!(target_os = "macos") {
        return None;
    }
    let letters = k.key_char.as_deref()?;
    (!letters.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(letters)
}
/// Keys that do something once, however long they are held: the plan would go on and off, chats would open and
/// close. The others write, erase, scroll and walk.
fn once(k: &str, m: Modifiers) -> bool {
    match k {
        "tab" | "escape" => true,
        "enter" => !m.shift,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn letters_after_a_click_are_written_and_shortcuts_are_not() {
        let of = |keys: &'static str| {
            let k = Keystroke::parse(keys).unwrap();
            written(&k).map(str::to_owned)
        };
        for (keys, letters) in [
            ("a->a", "a"),
            ("shift-a->A", "A"),
            ("f->ф", "ф"),
            ("/->/", "/"),
        ] {
            assert_eq!(of(keys).as_deref(), Some(letters), "{keys}")
        }
        for k in [
            "ctrl-a->a",
            "cmd-a->a",
            "up",
            "f5",
            "backspace",
            "space-> ",
            "enter->\n",
        ] {
            assert_eq!(of(k), None, "{k}")
        }
    }
    #[test]
    fn a_held_key_writes_and_walks_but_does_nothing_twice() {
        let is = |keys: &'static str| {
            let k = Keystroke::parse(keys).unwrap();
            once(&k.key, k.modifiers)
        };
        for k in ["tab", "shift-tab", "enter", "escape"] {
            assert!(is(k), "{k}")
        }
        for k in ["shift-enter", "backspace", "up", "left", "n", "v", "space"] {
            assert!(!is(k), "{k}")
        }
    }
    #[test]
    fn a_program_in_a_terminal_keeps_its_keys() {
        let at = |mac: bool, chord: &str| {
            within(chord, &Keys::new(&Default::default(), mac)).map(str::to_owned)
        };
        for k in [
            "main-w",
            "main-l",
            "main-n",
            "main-enter",
            "alt-v",
            "main-1",
        ] {
            assert_eq!(at(false, k), None, "{k}")
        }
        for (k, id) in [
            ("main-shift-w", "close"),
            ("main-shift-l", "write"),
            ("main-shift-t", "back"),
            ("ctrl-tab", "next"),
            ("ctrl-`", "terminal"),
            ("alt-left", "go"),
            ("alt-shift-up", "carry"),
        ] {
            assert_eq!(at(false, k).as_deref(), Some(id), "{k}")
        }
        assert_eq!(at(true, "main-w").as_deref(), Some("close"));
        assert_eq!(at(true, "ctrl-c"), None);
    }
}
