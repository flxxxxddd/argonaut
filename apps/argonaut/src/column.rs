//! One chat of the page: its name, the talk, what waits for the user, the composer. Several may stand beside and under
//! each other. What is not about this chat alone goes on to the page.
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use argonaut_client::{
    Shared, Talk, TalkId,
    protocol::{Command, Role, Text},
};
use argonaut_ui::{area::Area, area::AreaEvent, motion::Ease, motion::key, prose::prose, *};
use gpui::{prelude::*, *};

use crate::{
    composer::{Foot, slash::Offer},
    dock::Dock,
    hands::Hands,
    host::Host,
    page::Page,
    spots::Spots,
    talk::{
        self,
        helpers::Opened,
        lag::{Lag, MOST, lagging},
        rows::{Is, Row, RowKey},
        seek::{Glide, Seek},
    },
    terminal::{Terminal, Whose},
    voice::{self, Call, Ear},
};

pub struct Column {
    pub id: TalkId,
    pub host: Entity<Host>,
    page: WeakEntity<Page>,
    /// it is the one of the small window, and there is no page
    pub small: bool,
    pub foot: Foot,
    pub dock: Dock,
    pub ear: Entity<Ear>,
    pub(crate) offered: Vec<Offer>,

    // ── the talk ──
    pub list: ListState,
    pub rows: Vec<Row>,
    version: Option<u64>,
    /// whose lines they are
    whose: Text,
    lag: Lag,
    entered: Instant,
    /// lines that have come while one looks
    fresh: HashMap<RowKey, Instant>,
    /// steps, thoughts and bills that were opened by hand
    opened: HashSet<(RowKey, &'static str)>,
    crews: HashMap<RowKey, Opened>,
    /// steps whose output was asked for
    asked: HashSet<Text>,
    terminals: HashMap<Text, Entity<Terminal>>,
    /// where one was before a jump
    pub(crate) origin: Option<RowKey>,
    pub(crate) seek: Option<Seek>,
    pub(crate) glide: Option<Glide>,
    flash: Option<(RowKey, Instant)>,
    editing: Option<(Text, Entity<Area>, Subscription)>,
    clock: Option<Task<()>>,
    _subs: Vec<Subscription>,

    // ── what is read aloud ──
    /// the talk without hands
    pub call: Option<Call>,
    /// the newest answer that was seen, and when it was written
    pub(crate) newest: Option<(Text, u64)>,
    /// the sentence that was drawn last, and where, in the small window
    pub(crate) voice_at: Option<usize>,
    pub(crate) spot: Option<Bounds<Pixels>>,
    pub(crate) reads: bool,
    /// how far the one who holds it is out, over the end of the talk
    pub(crate) over: f32,

    // ── what the page has decided ──
    pub stand: Stand,
    /// the panel that is open over it
    pub shown: &'static str,
    pub(crate) spots: Spots,
}

/// How a column stands on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stand {
    pub wide: f32,
    pub high: f32,
    /// the panels and the shortcuts are for this one
    pub front: bool,
    pub alone: bool,
    /// it has all of the room, the others are under it
    pub whole: bool,
    /// the buttons of the page stand in the heads of the outer ones
    pub first: bool,
    pub last: bool,
    /// nobody is on its left, and on its right
    pub edges: (bool, bool),
}

impl Column {
    pub fn new(
        id: TalkId,
        host: Entity<Host>,
        page: WeakEntity<Page>,
        ear: Entity<Ear>,
        spots: Spots,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mouth = host.read(cx).mouth.clone();
        let subs = vec![
            cx.observe_in(&host, window, |c, _, window, cx| {
                c.follow(window, cx);
                cx.notify()
            }),
            cx.observe(&ear, |c, _, cx| {
                c.follow_call(cx);
                cx.notify()
            }),
            cx.subscribe_in(&ear, window, |c, _, e, window, cx| c.heard(e, window, cx)),
            cx.observe(&mouth, |c, _, cx| {
                c.voice_moved(cx);
                c.follow_call(cx)
            }),
            cx.subscribe(&mouth, |c, _, e, cx| c.read(e, cx)),
            cx.on_release(move |c, cx| voice::hush(c.id, c.call.is_some(), &c.ear, &mouth, cx)),
        ];
        let list = ListState::new(0, ListAlignment::Bottom, px(400.));
        let me = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            me.update(cx, |c, cx| c.wheeled(cx)).ok();
        });
        list.set_follow_mode(FollowMode::Tail);
        let mut c = Self {
            id,
            host,
            page,
            small: false,
            foot: Foot::new(window, cx),
            dock: Dock::default(),
            ear,
            offered: vec![],
            list,
            rows: vec![],
            version: None,
            whose: "".into(),
            lag: Lag::default(),
            entered: motion::now(),
            fresh: HashMap::new(),
            opened: HashSet::new(),
            crews: HashMap::new(),
            asked: HashSet::new(),
            terminals: HashMap::new(),
            origin: None,
            seek: None,
            glide: None,
            flash: None,
            editing: None,
            clock: None,
            _subs: subs,
            call: None,
            newest: None,
            voice_at: None,
            spot: None,
            reads: false,
            over: 0.,
            stand: Stand::default(),
            shown: "",
            spots,
        };
        c.follow(window, cx);
        c
    }
    pub fn talk<'a>(&self, cx: &'a App) -> Option<&'a Talk> {
        self.host.read(cx).desk.talk(self.id)
    }
    pub fn act<R>(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Talk, &mut Shared, Instant) -> R,
    ) -> Option<R> {
        self.host.update(cx, |h, cx| h.with_talk(self.id, cx, f))
    }
    /// The page is told after this has ended: it may want to read us. From the small window the chat goes over to the
    /// large one for it.
    pub fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        if self.small {
            return crate::run::over(cx, f);
        }
        let page = self.page.clone();
        window.defer(cx, move |window, cx| {
            page.update(cx, |p, cx| f(p, window, cx)).ok();
        })
    }

    // ── what the engine has said ──
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_moved(cx) {
            self.follow_draft(cx)
        }
        let was = (self.version, self.talk(cx).map_or(0, |t| t.details.len()));
        self.follow_rows(cx);
        let now = (self.version, self.talk(cx).map_or(0, |t| t.details.len()));
        self.follow_seek(was != now, cx);
        self.follow_dock(window, cx);
        self.follow_terminals(window, cx);
        self.follow_voice(cx);
        self.follow_call(cx);
        self.tick(cx)
    }
    fn follow_rows(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.talk(cx) else { return };
        if self.version == Some(t.version) && self.whose == t.current {
            return;
        }
        let (version, whose) = (t.version, t.current.clone());
        let new = talk::rows::rows(t);
        // a chat gets its name with the first answer: that is the same one
        let same = self.whose == whose || self.whose.is_empty() && self.rows.len() <= 1;
        if !same {
            self.leave(cx)
        }
        let c = talk::rows::change(&self.rows, &new);
        if same && self.version.is_some() {
            let now = motion::now();
            for r in &new[c.from..c.from + c.new] {
                self.fresh.insert(r.key(), now);
            }
            self.fresh
                .retain(|_, at| now.duration_since(*at) < Duration::from_millis(900));
            self.list.splice(c.from..c.from + c.old, c.new);
            for i in c.again {
                self.list.remeasure_items(i..i + 1)
            }
        } else {
            self.fresh.clear();
            self.list.reset(new.len());
            self.list.set_follow_mode(FollowMode::Tail);
            if !new.is_empty() {
                self.entered = motion::now();
                self.lag.enter()
            }
        }
        self.rows = new;
        self.version = Some(version);
        self.whose = whose;
        // a step that is open wants all of its output
        let want: Vec<_> = self
            .rows
            .iter()
            .filter(|r| r.is == Is::Step && self.opens(r))
            .map(Row::key)
            .collect();
        for k in want {
            self.want(&k, cx)
        }
    }
    /// Another chat stands here now: nothing of the last one stays open.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.opened.clear();
        self.crews.clear();
        self.asked.clear();
        self.terminals.clear();
        self.origin = None;
        self.seek = None;
        self.glide = None;
        self.flash = None;
        self.editing = None;
        self.foot.forget_history();
        self.newest = None;
        self.silence(cx)
    }
    fn follow_terminals(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.talk(cx) else { return };
        // what the user has started themselves may run on further up
        let live: Vec<_> = t
            .messages
            .iter()
            .rev()
            .enumerate()
            .filter(|(i, m)| *i < 2 || m.role == Role::User)
            .flat_map(|(_, m)| &m.parts)
            .filter(|p| p.terminal && p.state == argonaut_client::protocol::State::Running)
            .map(|p| p.id.clone())
            .collect();
        self.terminals.retain(|id, _| live.contains(id));
        for id in live {
            if !self.terminals.contains_key(&id) {
                let (whose, host) = (Whose::Step(self.id), self.host.clone());
                let (step, page) = (id.clone(), self.page.clone());
                let term = cx.new(|cx| Terminal::new(whose, step, host, page, window, cx));
                self.terminals.insert(id, term);
            }
        }
        for t in self.terminals.values() {
            t.update(cx, |t, cx| t.follow(cx))
        }
    }
    /// While something runs, the seconds go on.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let host = self.host.read(cx);
        let busy = host.desk.talk(self.id).is_some_and(|t| t.busy(&host.desk));
        if !busy && self.terminals.is_empty() {
            self.clock = None
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }))
        }
    }

    // ── what can be done with the talk ──
    pub fn hands(&self, cx: &Context<Self>) -> Hands {
        Hands {
            host: self.host.clone(),
            id: self.id,
            page: self.page.clone(),
            small: self.small,
            column: cx.weak_entity(),
        }
    }
    pub fn stick(&mut self) {
        self.origin = None;
        self.list.set_follow_mode(FollowMode::Tail)
    }
    /// What is read stays where it is while something below it grows.
    pub fn hold(&mut self) {
        self.list.pause_following_tail()
    }
    pub fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.foot.area.read(cx).text().to_owned();
        if let Some((c, rest)) = argonaut_client::slash::parsed(&text) {
            let name = c.name;
            return self.page(window, cx, move |p, w, cx| p.command(name, &rest, w, cx));
        }
        let kept = self.talk(cx).and_then(|t| {
            let all = self.host.read(cx).desk.recipes(&t.project);
            argonaut_client::recipe::parsed(all, &text)
        });
        if let Some((name, rest)) = kept {
            return self.call_recipe(&name, &rest, true, window, cx);
        }
        // a question with a blank in it is not finished
        if self.next_blank(1, cx) {
            self.act(cx, |t, _, now| {
                t.hint("something is still to be filled in", now)
            });
            return;
        }
        if let Some(command) = self.by_hand(&text, cx) {
            if self.act(cx, |t, d, now| t.by_hand(&command, d, now)) == Some(true) {
                self.foot.forget_history();
                self.foot.flown = Some(motion::now());
                self.follow_draft(cx);
                self.stick()
            }
            return cx.notify();
        }
        // two of them are one that is meant
        let words = if text.starts_with("//") {
            text[1..].to_owned()
        } else {
            text
        };
        self.ask(&words, cx)
    }
    /// These words are the question.
    pub fn ask(&mut self, words: &str, cx: &mut Context<Self>) {
        if self.act(cx, |t, d, now| t.send(words, None, d, now)) == Some(true) {
            self.foot.forget_history();
            self.foot.flown = Some(motion::now());
            self.follow_draft(cx);
            self.stick()
        }
        cx.notify()
    }
    /// A line that is run as it is: an exclamation mark, and the command.
    pub fn by_hand(&self, text: &str, cx: &App) -> Option<String> {
        let desk = &self.host.read(cx).desk;
        let command = text.strip_prefix('!').filter(|_| desk.shells_too)?;
        Some(command.trim().to_owned())
    }
    pub fn retry(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.stick();
        self.act(cx, |t, d, _| t.retry(id, d));
    }
    pub fn go_on(&mut self, cx: &mut Context<Self>) {
        self.stick();
        self.act(cx, |t, d, _| t.resume(d));
    }
    pub fn edit(&mut self, id: Text, window: &mut Window, cx: &mut Context<Self>) {
        let Some(m) = self
            .talk(cx)
            .and_then(|t| t.messages.iter().find(|m| m.id == id))
        else {
            return;
        };
        let text = m.text.to_string();
        let area = cx.new(|cx| Area::new(window, cx).with(&text));
        area.update(cx, |a, _| a.most(260.));
        let hears = cx.subscribe_in(&area, window, |c, _, e, window, cx| match e {
            AreaEvent::Submit => c.rewrite(window, cx),
            AreaEvent::Escape => c.unedit(window, cx),
            _ => cx.notify(),
        });
        let focus = area.focus_handle(cx);
        window.focus(&focus, cx);
        self.editing = Some((id, area, hears));
        self.hold();
        cx.notify()
    }
    pub fn unedit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.focus_in(window, cx);
        cx.notify()
    }
    pub fn rewrite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, area, _)) = &self.editing else {
            return;
        };
        let (id, text) = (id.clone(), area.read(cx).text().to_owned());
        if text.trim().is_empty() {
            return;
        }
        self.foot.forget_history();
        self.stick();
        self.act(cx, |t, d, _| t.edit(&id, &text, d));
        self.unedit(window, cx)
    }
    /// Files from the dialog of the system.
    pub fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            this.update_in(cx, |c, window, cx| {
                c.add(&paths, cx);
                c.focus_in(window, cx)
            })
            .ok();
        })
        .detach()
    }
    pub fn add(&mut self, paths: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let paths: Vec<Text> = paths
            .iter()
            .filter_map(|p| p.to_str())
            .map(Text::from)
            .collect();
        self.act(cx, |t, _, now| t.add(paths, now));
    }

    // ── what is open in it ──
    pub fn flip(&mut self, k: &RowKey, what: &'static str, cx: &mut Context<Self>) {
        self.turn((k.clone(), what));
        self.hold();
        if what == "step" {
            self.want(k, cx)
        }
        cx.notify()
    }
    /// What the user has run is there to be read, what the agent does is not.
    fn opens(&self, r: &Row) -> bool {
        self.opened.contains(&(r.key(), "step")) != r.mine()
    }
    pub(crate) fn is_open(&self, r: &Row, what: &'static str) -> bool {
        match what {
            "step" => self.opens(r),
            _ => self.opened.contains(&(r.key(), what)),
        }
    }
    /// From open to shut, or back.
    pub(crate) fn turn(&mut self, k: (RowKey, &'static str)) {
        if !self.opened.remove(&k) {
            self.opened.insert(k);
        }
    }
    pub(crate) fn want(&mut self, k: &RowKey, cx: &mut Context<Self>) {
        let Some(p) = self
            .rows
            .iter()
            .find(|r| r.key() == *k)
            .and_then(|r| r.part.clone())
        else {
            return;
        };
        if !p.lazy || !self.asked.insert(p.id.clone()) {
            return;
        }
        let message = k.0.clone();
        self.act(cx, |t, d, _| {
            d.tell(Command::ToolDetail {
                chat: t.current.clone(),
                message,
                step: p.id.clone(),
            })
        });
    }
    pub fn helper(&mut self, k: &RowKey, i: usize, cx: &mut Context<Self>) {
        let o = self.crews.entry(k.clone()).or_default();
        o.at = (o.at != Some(i)).then_some(i);
        self.hold();
        cx.notify()
    }
    /// The first click asks, the second one is meant.
    pub fn drop_helper(&mut self, k: &RowKey, i: usize, cx: &mut Context<Self>) {
        let o = self.crews.entry(k.clone()).or_default();
        o.dropping = (o.dropping != Some(i)).then_some(i);
        cx.notify();
        let k = k.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            this.update(cx, |c, cx| {
                if let Some(o) = c.crews.get_mut(&k) {
                    o.dropping = None
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }

    // ── places in the talk ──
    /// The line at the top, or the last one while the end is followed.
    pub(crate) fn place(&self) -> RowKey {
        let top = self.list.logical_scroll_top().item_ix;
        let row = match self.list.is_following_tail() {
            true => self.rows.last(),
            false => self.rows.get(top).or(self.rows.last()),
        };
        row.map(Row::key).unwrap_or_default()
    }
    pub(crate) fn flash(&mut self, k: &RowKey) {
        self.flash = Some((k.clone(), motion::now()))
    }
    /// To a part of the talk, and back to where one was.
    pub fn jump(&mut self, k: &RowKey, window: &Window, cx: &mut Context<Self>) {
        let Some(i) = self.rows.iter().position(|r| r.key() == *k) else {
            return;
        };
        let was = self.place();
        self.list.scroll_to(ListOffset {
            item_ix: i,
            offset_in_item: px(0.),
        });
        // the head of it stands a third below the top; the list begins above what is seen
        let room = self.list.viewport_bounds().size.height;
        self.list
            .scroll_by(-(room - at(MOST, window)) * 0.3 - at(MOST, window));
        self.origin = Some(was);
        self.flash(k);
        cx.notify()
    }
    pub fn jump_step(&mut self, step: &str, window: &Window, cx: &mut Context<Self>) {
        let k = self
            .rows
            .iter()
            .find(|r| r.part.as_ref().is_some_and(|p| &*p.id == step))
            .map(Row::key);
        if let Some(k) = k {
            self.jump(&k, window, cx)
        }
    }

    // ── how it looks ──
    pub(crate) fn row(
        &mut self,
        i: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(r) = self.rows.get(i).cloned() else {
            return div().into_any_element();
        };
        let id = SharedString::from(format!("row-{}-{}", r.message.id, r.index));
        // what moves in it is known by the names around it, and those have to be there already
        window.with_id(id.clone(), |window| self.line(id, i, r, window, cx))
    }
    fn line(
        &mut self,
        id: SharedString,
        i: usize,
        r: Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let to = self.hands(cx);
        let host = self.host.read(cx);
        let Some(t) = host.desk.talk(self.id) else {
            return div().into_any_element();
        };
        let (busy, goes) = (t.busy(&host.desk), t.goes(&host.desk));
        let k = r.key();
        let is_open = |what| self.opened.contains(&(k.clone(), what));
        let flip = |what: &'static str| {
            let k = k.clone();
            to.column(move |c, _, cx| c.flip(&k, what, cx))
        };
        // it is written right now
        let live = r.last && r.tail && busy && r.message.took.is_none();
        let gap = 4.
            + if r.tail {
                14.
            } else if r.is == Is::Text {
                8.
            } else if r.threaded || r.is == Is::Nothing {
                0.
            } else {
                4.
            };
        let voiced = self.voiced(&r, cx);
        let inside = match r.is {
            Is::Nothing => None,
            Is::Text => {
                let text = r.part.as_ref().map_or("".into(), |p| p.text.to_string());
                Some(
                    prose(SharedString::from(format!("{}/{}", k.0, k.1)), text, live)
                        .into_any_element(),
                )
            }
            Is::Ask => {
                let editing = self
                    .editing
                    .as_ref()
                    .filter(|e| e.0 == k.0)
                    .map(|e| e.1.clone());
                let fixed = busy || t.race.is_some();
                let e = talk::ask::ask(&r.message, editing.as_ref(), fixed, &to, window, cx);
                Some(e.into_any_element())
            }
            Is::Thought => {
                let (open, flip) = (is_open("thought"), flip("thought"));
                Some(talk::thought::thought(&r, live, open, flip, window, cx).into_any_element())
            }
            Is::Receipt => {
                let (open, flip) = (is_open("receipt"), flip("receipt"));
                Some(talk::receipt::receipt(&r, open, flip, cx).into_any_element())
            }
            Is::Step => {
                let id = r.part.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                let v = talk::step::StepView {
                    opened: self.opens(&r),
                    whole: t.details.get(&id).cloned(),
                    terminal: self.terminals.get(&id).cloned(),
                    rests: r.last && !busy,
                };
                let flip = flip("step");
                Some(talk::step::step(&r, v, &to, flip, window, cx).into_any_element())
            }
            Is::Helpers => {
                let id = r.part.as_ref().map(|p| p.id.clone()).unwrap_or_default();
                // the agent may have joined them since
                let clash: HashMap<_, _> = t
                    .helped
                    .iter()
                    .filter(|((step, _), _)| *step == id && !busy)
                    .map(|((_, i), h)| (*i, h.clone()))
                    .collect();
                let opened = self.crews.get(&k).cloned().unwrap_or_default();
                let clash = |i| clash.get(&i).cloned();
                Some(talk::helpers::helpers(&r, opened, clash, &to, cx))
            }
        };
        let end = (r.tail && !r.mine()).then(|| {
            let e = talk::answer::End {
                busy,
                goes: r.last && goes,
                details: self.opened.contains(&(k.clone(), "bill")),
            };
            talk::answer::answer(&r, e, &to, window, cx).into_any_element()
        });
        // the list begins above what is seen, and nothing may hide there
        let above = if self.small { 0. } else { MOST + 6. };
        let body = col().w_full().gap(u(8.)).children(inside).children(end);
        let body = match self.fresh.get(&k) {
            Some(at) if r.mine() => arrive(*at).from(60.).small(0.94).wrap(body),
            Some(at) => arrive(*at).from(16.).wrap(body),
            None => body.into_any_element(),
        };
        let lit = self
            .flash
            .as_ref()
            .filter(|f| f.0 == k)
            .map_or(0., |f| flash(f.1));
        div()
            .id(id)
            .w_full()
            .relative()
            .px(u(8.))
            .pb(u(gap))
            // what lies over the end of the talk may not hide its last line
            .when(i + 1 == self.rows.len(), |d| d.pb(u(gap + 50. * self.over)))
            .when(i == 0, |d| d.pt(u(above)))
            .when(lit > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(u(if i == 0 { above } else { 0. }))
                        .bottom(u(gap))
                        .rounded(u(l.round(18.)))
                        .bg(l.accent.alpha(lit)),
                )
            })
            .child(words::lit(self.lights(i, cx), voiced, body))
            .into_any_element()
    }

    fn talks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let host = self.host.read(cx);
        let busy = host.desk.talk(self.id).is_some_and(|t| t.busy(&host.desk));
        let last = self
            .rows
            .last()
            .filter(|r| r.is == Is::Text && busy && self.list.is_following_tail())
            .map(|r| key(r.key()));
        let last = last.map(|k| {
            let i = self.rows.len() - 1;
            (k, self.row(i, window, cx))
        });
        let list = list(self.list.clone(), cx.processor(Self::row));
        let shown = motion::after(self.entered, 0., 260., Ease::Out);
        div()
            .size_full()
            .relative()
            .opacity(shown)
            .child(lagging(self.lag.clone(), last, list))
            .into_any_element()
    }
    /// It thins out where there is more of it.
    fn shade(&self, window: &mut Window, cx: &App) -> Div {
        let l = look(cx);
        // the list begins above what is seen, and its first line knows that
        let above = match self.list.bounds_for_item(0) {
            Some(first) => first.top() + at(6., window) < self.list.viewport_bounds().top(),
            None => self.list.logical_scroll_top().item_ix > 0,
        };
        let end = self.list.is_scrolled_to_end().unwrap_or(true);
        let k = own(&"fade".into(), window);
        let top = motion::turn(key((k, "top")), above, 160., Ease::Linear);
        let low = motion::turn(key((k, "low")), !end, 160., Ease::Linear);
        fade(26. * top, 26. * low, l.under(l.panel))
    }
    /// Where one writes, what one of several answers has come to, or a talk without hands. From one to the other it
    /// grows.
    fn foot_of(
        &mut self,
        to: &Hands,
        spots: &Spots,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let races = self.talk(cx).is_some_and(|t| t.race.is_some());
        let k = own(&"foot-of".into(), window);
        let kind = (races, self.call.is_some());
        let since = motion::since(key((k, "kind")), kind).filter(|t| *t < 420.);
        let foot = match kind {
            (true, _) => self.rival(to, wide, window, cx),
            (_, true) => self.called(to, wide, window, cx),
            _ => self.composer(self.shown, to, spots, wide, window, cx),
        };
        let (high, foot) = crate::parts::tall("foot-high", foot, window, cx);
        let ms = if since.is_some() { 380. } else { 0. };
        let now = motion::go(key((k, "high")), high, ms, Ease::Back(1.1));
        let Some(t) = since else {
            return foot.into_any_element();
        };
        let shown = motion::part(t, 60., 260., Ease::Out);
        div()
            .w_full()
            .h(u(now))
            .relative()
            .child(
                foot.absolute()
                    .left_0()
                    .bottom(u(-14. * (1. - shown)))
                    .opacity(shown),
            )
            .into_any_element()
    }
    fn floats(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let player = self.player(window, cx);
        let l = look(cx);
        let some = !self.rows.is_empty();
        let end = self.list.is_following_tail() || self.list.is_scrolled_to_end().unwrap_or(true);
        let k = own(&"floats".into(), window);
        let float = |name: &'static str, on: bool, b: Btn| {
            let rise = motion::rise(
                key((k, name)),
                on,
                (340., Ease::Back(1.6)),
                (160., Ease::Out),
            );
            (rise > 0.).then(|| {
                div()
                    .relative()
                    .top(u(18. * (1. - rise)))
                    .opacity(rise.min(1.))
                    .child(
                        b.high(38.)
                            .round(19.)
                            .base(look::tint(l.bg, l.fg.alpha(0.12))),
                    )
            })
        };
        let back = btn("back")
            .icon("arrow-back-up", 17.)
            .text("back")
            .about("back to where it was")
            .on_click(cx.listener(|c, _, w, cx| {
                if let Some(k) = c.origin.take() {
                    if c.rows.last().is_some_and(|r| r.key() == k) {
                        c.stick()
                    } else {
                        c.jump(&k, w, cx);
                        c.origin = None
                    }
                    cx.notify()
                }
            }));
        let down = btn("down")
            .wide(38.)
            .icon("arrow-down", 17.)
            .about("to the latest")
            .on_click(cx.listener(|c, _, _, cx| {
                c.stick();
                cx.notify()
            }));
        row()
            .absolute()
            .bottom(u(8.))
            .left_0()
            .right_0()
            .justify_center()
            // the buttons go over the one who holds the voice, where they have no room beside it
            .flex_wrap_reverse()
            .gap(u(8.))
            .children(player)
            .children(float("back", some && !end && self.origin.is_some(), back))
            .children(float("down", some && !end, down))
    }
}

/// Two soft flashes: here it is.
fn flash(at: Instant) -> f32 {
    let mut out = 0.;
    for n in 0..2 {
        let from = n as f32 * 740.;
        let up = motion::after(at, from, 220., Ease::Linear);
        let down = motion::after(at, from + 220., 520., Ease::Linear);
        out = f32::max(out, up - down)
    }
    0.2 * out
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (stand, spots) = (self.stand, self.spots.clone());
        let to = self.hands(cx);
        let wide = (stand.wide - if stand.alone { 0. } else { 28. }).clamp(0., 780.);
        let empty = self.talk(cx).is_none_or(|t| t.messages.is_empty());
        let k = own(&"column".into(), window);
        // a chat that is on its way is no new one, and is not greeted
        let comes = self.talk(cx).is_some_and(Talk::comes);
        let begun = motion::turn(key((k, "begun")), !empty || comes, 420., Ease::Out);
        let head = crate::head::head(self, stand, &to, window, cx).into_any_element();
        self.glides();
        let seek = self.seek_bar(wide.max(stand.wide.min(400.)), window, cx);
        let start = (begun < 1.)
            .then(|| crate::start::start(self, wide, stand.high, begun, &to, window, cx));
        let talks = (!empty).then(|| self.talks(window, cx));
        let shade = (!empty).then(|| self.shade(window, cx));
        let floats = self.floats(window, cx);
        let foot_high = spots.at(self.id, "foot").map_or(110., |b| {
            f32::from(b.size.height) / f32::from(at(1., window))
        });
        let most = (stand.high - foot_high - 150.).max(160.);
        let dock = self.docked(most, wide, &to, window, cx);
        let races = self.talk(cx).is_some_and(|t| t.race.is_some());
        let menu = match races || self.call.is_some() {
            false => self.slash_menu(&to, window, cx),
            true => None,
        };
        let foot = self.foot_of(&to, &spots, wide, window, cx);
        let id = self.id;
        col()
            .size_full()
            .relative()
            // A press anywhere in it brings it to the front, and still works on what it has hit.
            .capture_any_mouse_down(cx.listener(move |c, _, window, cx| {
                c.page(window, cx, move |p, _, cx| p.face(id, cx))
            }))
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .children(start)
                    .child(
                        div()
                            .absolute()
                            .top(u(12.))
                            .bottom(u(10.))
                            .left_0()
                            .right_0()
                            .flex()
                            .justify_center()
                            .child(div().w(u(wide)).h_full().children(talks)),
                    )
                    .children(shade.map(|s| s.top(u(12.)).bottom(u(10.))))
                    .child(floats)
                    .children(seek),
            )
            .child(
                col()
                    .w_full()
                    .flex_none()
                    .items_center()
                    .child(div().w(u(wide)).children(dock))
                    .child(
                        div()
                            .w(u(wide))
                            .relative()
                            .child(foot)
                            .child(spots.note(id, "foot"))
                            .children(menu),
                    ),
            )
    }
}
