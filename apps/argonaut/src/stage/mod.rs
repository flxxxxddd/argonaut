//! What is looked at beside a chat: a page, a phone or a program, the same one that the agent sees and uses. It has a
//! place like a chat, with a head to move it by, or a window of its own.
mod after;
mod frames;
mod free;
pub mod gets;
mod glass;
mod log;
mod menu;
pub mod split;
mod start;

use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, Instant},
};

use argonaut_client::{
    Desk, TalkId,
    grid::Seat,
    protocol::{Scene, SceneAct, SceneOpen, Text},
    stage::Shown,
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

pub use frames::Frames;
pub use free::Free;

use crate::{column::Stand, head, host::Host, page::Page, run};
use glass::{Fit, Hand};
use log::Log;

/// The line with the buttons of a screen.
const BAR: f32 = 36.;
/// What is between two lines of it.
const GAP: f32 = 8.;
/// As long as a hand pulls at an edge the pictures keep their size.
const RESTS: Duration = Duration::from_millis(180);

/// A picture of how it should look, over how it does.
pub struct Design {
    path: PathBuf,
}
pub struct Stage {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    pub stand: Stand,
    /// it has a window for itself
    pub free: bool,
    /// the keyboard is in the screen
    pub glass: FocusHandle,
    hand: Hand,
    address: Entity<Area>,
    program: Entity<Area>,
    /// one more is looked for, while others are open
    seeks: bool,
    /// one points at something, and it goes along with the next question
    picks: bool,
    log: Log,
    menu: Option<Instant>,
    /// what has come of something and was put away again
    past: HashSet<usize>,
    design: Option<Design>,
    /// how large the page was told to be that fills its place, and whether it has been so
    told: Option<(Text, u32, u32, bool)>,
    /// whose pictures come, and how large they may be
    eye: Option<(Text, u32, u32)>,
    fit: Option<Task<()>>,
    /// since when the last word of the engine stands there
    noted: Option<(usize, Instant)>,
    roll: Roll,
    menu_roll: Roll,
    born: Instant,
    _subs: Vec<Subscription>,
}

/// What kind of thing it is, as a sign.
pub fn sign(kind: &str) -> &'static str {
    match kind {
        "phone" => "device-mobile",
        "app" => "app-window",
        _ => "world",
    }
}
/// What it is called in few words.
pub fn title(s: &Scene) -> String {
    let plain = |t: &str| {
        let t = t.split_once("://").map_or(t, |t| t.1);
        t.trim_end_matches('/').to_owned()
    };
    let all = [s.title.to_string(), plain(&s.place), plain(&s.what)];
    let found = all.into_iter().find(|t| !t.trim().is_empty());
    one_line(&found.unwrap_or("opens".into()))
}
/// The size that a page has, by its name.
fn sized(s: &Scene) -> &'static str {
    match (s.size.hand, s.size.w as u32, s.size.h as u32) {
        (true, w, h) if w.min(h) < 600 => "phone",
        (true, ..) => "tablet",
        (_, 1280, 800) => "computer",
        _ => "here",
    }
}
/// The chat that has this key.
fn of_key(desk: &Desk, key: &str) -> Option<TalkId> {
    let mut all = desk.talks.iter();
    all.find(|t| &*t.key() == key).map(|t| t.id)
}

impl Stage {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        free: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .size(13.)
                .hinted("an address, or a file of the project")
        });
        let program = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .size(14.)
                .hinted("a program with a window, like ./my-app")
        });
        let frames = host.read(cx).frames.clone();
        let subs = vec![
            cx.subscribe_in(&address, window, Self::addressed),
            cx.subscribe_in(&program, window, Self::programmed),
            cx.observe(&frames, |s, _, cx| {
                s.found(cx);
                cx.notify()
            }),
            cx.observe(&host, |_, _, cx| cx.notify()),
            cx.on_release(|s, cx| s.rests(cx)),
        ];
        Self {
            host,
            page,
            stand: Stand::default(),
            free,
            glass: cx.focus_handle(),
            hand: Hand::default(),
            address,
            program,
            seeks: false,
            picks: false,
            log: Log::default(),
            menu: None,
            past: HashSet::new(),
            design: None,
            told: None,
            eye: None,
            fit: None,
            noted: None,
            roll: Roll::default(),
            menu_roll: Roll::default(),
            born: motion::now(),
            _subs: subs,
        }
    }
    /// The one that is looked at, nothing while another one is looked for.
    fn front(&self, cx: &App) -> Option<Shown> {
        let desk = &self.host.read(cx).desk;
        desk.stage.front().filter(|_| !self.seeks).cloned()
    }
    fn act(&self, act: SceneAct, cx: &mut Context<Self>) {
        self.host.update(cx, |h, _| h.scene(act))
    }
    /// The same as what a click does.
    fn acts(
        &self,
        f: impl Fn() -> SceneAct + 'static,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |s, _, _, cx| s.act(f(), cx))
    }
    /// Something with the page, which is in another window when this one stands alone.
    fn with_page(
        &self,
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        if self.free {
            return run::there(cx, f);
        }
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }
    /// The keyboard is in one of its fields, or in the screen.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.glass.is_focused(window)
            || self.address.read(cx).focused(window)
            || self.program.read(cx).focused(window)
    }
    /// One goes on here: in the screen, or with an address when there is none.
    pub fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let to = match self.front(cx) {
            Some(_) => self.glass.clone(),
            None => self.address.focus_handle(cx),
        };
        window.focus(&to, cx)
    }
    /// Back to the chat, with the keyboard.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_page(window, cx, |p, w, cx| p.home(w, cx))
    }
    fn turn(&mut self, id: &str, cx: &mut Context<Self>) {
        self.seeks = false;
        self.menu = None;
        self.design = None;
        self.point_at(false, cx);
        let id = id.to_owned();
        self.host
            .update(cx, |h, cx| h.with_desk(cx, |d| d.stage.turn(&id)))
    }
    /// The page where one chooses what to open.
    pub fn seek_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seeks = true;
        self.menu = None;
        self.born = motion::now();
        self.point_at(false, cx);
        self.address.update(cx, |a, cx| a.set("", cx));
        window.focus(&self.address.focus_handle(cx), cx);
        cx.notify()
    }
    /// From there to what is open.
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.seeks = false;
        window.focus(&self.glass, cx);
        cx.notify()
    }
    /// Opens something for the chat that this belongs to.
    pub fn show(&mut self, what: SceneOpen, cx: &mut Context<Self>) {
        self.seeks = false;
        self.host.update(cx, |h, cx| {
            let id = of_key(&h.desk, &h.desk.stage.whose).unwrap_or(h.desk.front);
            h.with_talk(id, cx, |t, d, _| d.show(t, what));
        })
    }
    /// A question in the chat that this belongs to.
    fn asks(&mut self, text: String, files: Vec<Text>, cx: &mut Context<Self>) {
        self.host.update(cx, |h, cx| {
            let id = of_key(&h.desk, &h.desk.stage.whose).unwrap_or(h.desk.front);
            h.with_talk(id, cx, |t, d, now| t.send_with(&text, files, d, now));
        })
    }
    fn addressed(
        &mut self,
        _: &Entity<Area>,
        e: &AreaEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            AreaEvent::Submit => {
                let address = self.address.read(cx).text().trim().to_owned();
                if address.is_empty() {
                    return;
                }
                let front = self.front(cx).filter(|s| &*s.scene.kind == "page");
                match front {
                    Some(s) => {
                        let id = s.scene.id.clone();
                        self.act(SceneAct::Go { id, address }, cx)
                    }
                    None => self.show(
                        SceneOpen {
                            address: Some(address.into()),
                            ..Default::default()
                        },
                        cx,
                    ),
                }
                window.focus(&self.glass, cx)
            }
            AreaEvent::Escape if self.seeks => {
                self.seeks = false;
                window.focus(&self.glass, cx)
            }
            AreaEvent::Escape => self.leave(window, cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => {}
        }
        cx.notify()
    }
    fn programmed(
        &mut self,
        _: &Entity<Area>,
        e: &AreaEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match e {
            AreaEvent::Submit => {
                let line = self.program.read(cx).text().trim().to_owned();
                if !line.is_empty() {
                    self.show(
                        SceneOpen {
                            program: Some(line.into()),
                            ..Default::default()
                        },
                        cx,
                    );
                    window.focus(&self.glass, cx)
                }
            }
            AreaEvent::Escape => self.leave(window, cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => {}
        }
        cx.notify()
    }

    /// For pictures: what a click on one of its buttons does.
    pub fn pretend(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "more" => {
                let was = self.menu.take();
                self.menu = was.is_none().then(motion::now)
            }
            "point" => self.point_at(true, cx),
            "one-more" => self.seek_one(window, cx),
            _ => self.log.flip("console"),
        }
        cx.notify()
    }

    // ── whose pictures come ──
    /// Nobody looks any more.
    pub fn rests(&mut self, cx: &mut App) {
        if let Some((id, ..)) = self.eye.take() {
            self.host
                .update(cx, |h, _| h.scene(SceneAct::Unwatch { id }))
        }
    }
    /// Its pictures are as large as it stands here, and not larger.
    fn eyes(&mut self, s: &Scene, to: Fit, window: &mut Window, cx: &mut Context<Self>) {
        let dots = f32::from(at(1., window)) * window.scale_factor();
        // a little more is asked for, so that it does not change with every step of an edge
        let near = |n: f32| ((n * dots / 80.).ceil() * 80.) as u32;
        let want = (s.id.clone(), near(to.wide), near(to.high));
        if self.eye.as_ref() == Some(&want) || self.fit.is_some() {
            return;
        }
        let same = self.eye.as_ref().is_some_and(|e| e.0 == want.0);
        let wait = if same { RESTS } else { Duration::ZERO };
        self.fit = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |s, cx| {
                if let Some(t) = s.fit.take() {
                    t.detach()
                }
                // what it is by now is looked at in the next frame
                let still = s.front(cx).is_some_and(|f| f.scene.id == want.0);
                if still {
                    if !same {
                        s.rests(cx)
                    }
                    let (id, wide, high) = want.clone();
                    s.act(SceneAct::Watch { id, wide, high }, cx);
                    s.eye = Some(want)
                }
                cx.notify()
            })
            .ok();
        }))
    }
    /// A page that is as large as its place goes along with it.
    fn fills(&mut self, s: &Scene, room: (f32, f32), cx: &mut Context<Self>) {
        if !self.host.read(cx).desk.stage.fills.contains(&s.id) {
            return;
        }
        let is = (s.size.w as u32, s.size.h as u32);
        let (w, h) = ((room.0 as u32).max(200), (room.1 as u32).max(200));
        if let Some(t) = self.told.as_mut().filter(|t| t.0 == s.id) {
            match is == (t.1, t.2) {
                true => t.3 = true,
                // the agent wants another size, and it is the one that counts
                false if t.3 => {
                    let id = s.id.clone();
                    self.told = None;
                    return self.fill(&id, false, cx);
                }
                false => {}
            }
            if (t.1, t.2) == (w, h) {
                return;
            }
        }
        if self.fit.is_some() {
            return;
        }
        let id = s.id.clone();
        self.fit = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(RESTS).await;
            this.update(cx, |s, cx| {
                if let Some(t) = s.fit.take() {
                    t.detach()
                }
                let size = format!("{w}x{h}").into();
                s.told = Some((id.clone(), w, h, false));
                s.act(SceneAct::Size { id, size }, cx);
                cx.notify()
            })
            .ok();
        }))
    }
    /// Both windows know it, so that it stays so when it goes into one of its own.
    fn fill(&self, id: &Text, on: bool, cx: &mut Context<Self>) {
        let id = id.clone();
        let host = self.host.clone();
        cx.defer(move |cx| {
            host.update(cx, |h, cx| {
                h.with_desk(cx, |d| match on {
                    true => d.stage.fills.insert(id),
                    false => d.stage.fills.remove(&id),
                });
            })
        })
    }
    fn size(&mut self, id: &Text, name: &'static str, cx: &mut Context<Self>) {
        let id = id.clone();
        self.told = None;
        self.fill(&id, name == "here", cx);
        match name {
            "here" => {}
            name => {
                let size = name.into();
                self.act(SceneAct::Size { id, size }, cx)
            }
        }
        cx.notify()
    }

    // ── how it looks ──
    /// Every one that is open, and one more.
    fn tabs(&mut self, k: u64, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let desk = &self.host.read(cx).desk;
        let whose = desk.stage.whose.clone();
        let all: Vec<Shown> = desk.stage.of(&whose).cloned().collect();
        let front = self.front(cx).map(|f| f.scene.id.clone());
        let (many, opens) = (all.len(), desk.stage.opens);
        let tabs: Vec<_> = all
            .into_iter()
            .map(|s| {
                let id = s.scene.id.clone();
                let on = front.as_ref() == Some(&id);
                let (this, that) = (id.clone(), id.clone());
                let name = title(&s.scene);
                let busy = s.scene.loading || !s.scene.wait.is_empty();
                let ink = motion::dye(key((k, "ink", &id)), if on { l.fg } else { l.muted }, 160.);
                let back = if on { l.card } else { transparent_black() };
                let sign = sign(&s.scene.kind);
                let red = s.scene.film;
                tile(
                    SharedString::from(format!("tab-{id}")),
                    Tile::new(back, l.round(13.)),
                    window,
                    cx,
                    |d, hot| {
                        d.flex()
                            .items_center()
                            .h(u(36.))
                            .max_w(u(if many > 1 { 190. } else { 300. }))
                            .min_w(u(54.))
                            .pl(u(11.))
                            .pr(u(5.))
                            .gap(u(8.))
                            .child(if red {
                                icon("player-record", 15., l.danger).into_any_element()
                            } else if busy {
                                mark(("busy", key(&that)), Kind::Run)
                                    .size(15.)
                                    .into_any_element()
                            } else {
                                icon(sign, 16., if on { l.accent } else { l.muted })
                                    .flex_none()
                                    .into_any_element()
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(said(name).text_size(u(13.)).text_color(ink)),
                            )
                            .when(s.bad > 0, |d| {
                                d.child(
                                    label(s.bad.min(99).to_string())
                                        .flex_none()
                                        .px(u(6.))
                                        .rounded_full()
                                        .bg(l.danger.alpha(0.2))
                                        .text_size(u(11.))
                                        .text_color(l.danger),
                                )
                            })
                            .child(
                                btn(SharedString::from(format!("shut-{that}")))
                                    .square(24.)
                                    .bare()
                                    .icon("x", 12.)
                                    .face(if on || hot {
                                        l.muted
                                    } else {
                                        l.muted.alpha(0.)
                                    })
                                    .about("close it")
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        cx.stop_propagation();
                                        let id = that.clone();
                                        s.act(SceneAct::Close { id }, cx)
                                    })),
                            )
                    },
                )
                .flex_initial()
                .min_w_0()
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.turn(&this, cx);
                    w.focus(&s.glass, cx)
                }))
            })
            .collect();
        row()
            .w_full()
            .h_full()
            .gap(u(4.))
            .children(tabs)
            .when(many == 0, |d| {
                d.pl(u(4.))
                    .gap(u(9.))
                    .child(icon("devices", 17., l.accent).flex_none())
                    .child(
                        said("something to look at")
                            .text_size(u(15.))
                            .font_weight(FontWeight::BOLD),
                    )
            })
            .when(many > 0, |d| {
                d.child(
                    btn("one-more")
                        .square(32.)
                        .icon("plus", 15.)
                        .bare()
                        .selected(self.seeks)
                        .turns(90.)
                        .about("a page, a phone or a program more")
                        .on_click(cx.listener(|s, _, w, cx| match s.seeks {
                            true => s.back(w, cx),
                            false => s.seek_one(w, cx),
                        })),
                )
            })
            // on the page where one chooses it is said in words
            .when(opens && many > 0 && !self.seeks, |d| {
                d.child(
                    row()
                        .flex_none()
                        .gap(u(8.))
                        .child(mark("opens", Kind::Run).size(16.))
                        .child(label("it opens").text_size(u(12.)).text_color(l.muted)),
                )
            })
    }
    fn head(&mut self, k: u64, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tabs = self.tabs(k, l, window, cx);
        let name = self.front(cx).map_or("screens".into(), |s| title(&s.scene));
        let grip = head::grip(Seat::Stage, self.stand, name.into(), &self.page)
            .h_full()
            .child(tabs);
        let own = btn("free")
            .square(40.)
            .icon("external-link", 17.)
            .base(l.card)
            .about("a window of its own for it")
            .on_click(cx.listener(|s, _, w, cx| {
                s.rests(cx);
                let host = s.host.clone();
                let page = s.page.clone();
                w.defer(cx, move |_, cx| run::set_free(host, page, cx))
            }));
        head::bar(
            Seat::Stage,
            self.stand,
            grip,
            Some(own.into_any_element()),
            &self.page,
            cx,
        )
    }
    /// What is under the head: the one in front with its buttons, or what can be opened.
    fn body(
        &mut self,
        room: (f32, f32),
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(s) = self.front(cx) else {
            self.rests(cx);
            return self.start(room, k, l, window, cx).into_any_element();
        };
        let low = self.log.high(&s, k);
        let rest = (room.0, (room.1 - BAR - 2. * GAP - low).max(60.));
        let fills = self.host.read(cx).desk.stage.fills.contains(&s.scene.id);
        let air = if fills { 0. } else { 12. };
        let inner = ((rest.0 - 2. * air).max(40.), (rest.1 - 2. * air).max(40.));
        self.fills(&s.scene, inner, cx);
        let bar = self.bar(&s, room.0, k, l, window, cx);
        let glass = self.glass(&s, inner, k, l, window, cx);
        let over = self.over(&s, inner, k, l, window, cx);
        let menu = self.menu(&s, rest.1, k, l, window, cx);
        let log = self.console(&s, room.0, k, l, window, cx);
        col()
            .size_full()
            .gap(u(GAP))
            .child(bar)
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .rounded(u(l.round(16.)))
                    .bg(l.card)
                    .child(div().size_full().p(u(air)).child(glass))
                    .children(over)
                    .children(menu),
            )
            .child(log)
            .into_any_element()
    }
    /// The buttons of the one in front.
    fn bar(
        &mut self,
        s: &Shown,
        wide: f32,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scene = s.scene.clone();
        let (page, phone) = (&*scene.kind == "page", &*scene.kind == "phone");
        let small = |id: &'static str, sign: &'static str, about: &'static str| {
            btn(id)
                .square(BAR)
                .icon(sign, 17.)
                .base(l.card)
                .about(about)
        };
        let id = scene.id.clone();
        let button = |name: &'static str| {
            let id = id.clone();
            move || SceneAct::Button {
                id: id.clone(),
                button: name.into(),
            }
        };
        let to = |f: fn(Text) -> SceneAct| {
            let id = id.clone();
            move || f(id.clone())
        };
        let lead = row().flex_none().gap(u(4.));
        let lead = if page {
            lead.child(
                small("back", "arrow-left", "back")
                    .enabled(scene.back)
                    .on_click(self.acts(to(|id| SceneAct::Back { id }), cx)),
            )
            .child(
                small("forward", "arrow-right", "forward")
                    .enabled(scene.forward)
                    .on_click(self.acts(to(|id| SceneAct::Forward { id }), cx)),
            )
            .child(
                small("reload", "refresh", "load it anew")
                    .turns(180.)
                    .on_click(self.acts(to(|id| SceneAct::Reload { id }), cx)),
            )
        } else if phone {
            let android = &*scene.phone == "android";
            lead.child(
                small("home", "home", "its home screen").on_click(self.acts(button("home"), cx)),
            )
            .when(android, |d| {
                d.child(
                    small("phone-back", "arrow-left", "back")
                        .on_click(self.acts(button("back"), cx)),
                )
            })
            .child(
                small("turn", "rotate", "turn it round")
                    .turns(90.)
                    .on_click(self.acts(button("right"), cx)),
            )
            .child(small("lock", "lock", "lock it").on_click(self.acts(button("lock"), cx)))
        } else {
            lead
        };
        let middle = match page {
            true => self.address(&scene, k, l, window, cx).into_any_element(),
            false => {
                let name = match scene.place.is_empty() {
                    true => scene.what.to_string(),
                    false => scene.place.to_string(),
                };
                div()
                    .flex_1()
                    .min_w_0()
                    .px(u(8.))
                    .child(
                        swap("place", one_line(&name), l.muted)
                            .size(13.)
                            .weight(FontWeight::MEDIUM),
                    )
                    .into_any_element()
            }
        };
        let now = match self.host.read(cx).desk.stage.fills.contains(&id) {
            true => "here",
            false => sized(&scene),
        };
        let sizes = (page && wide > 600.).then(|| {
            let all = [
                ("phone", "device-mobile", "as large as a phone"),
                ("tablet", "device-tablet", "as large as a tablet"),
                ("computer", "device-laptop", "as large as on a computer"),
                ("here", "aspect-ratio", "as large as this place"),
            ];
            let ids = ["size-phone", "size-tablet", "size-computer", "size-here"];
            row()
                .flex_none()
                .h(u(BAR))
                .p(u(3.))
                .rounded(u(13.))
                .bg(l.card)
                .children(all.into_iter().zip(ids).map(|((name, sign, about), b)| {
                    let id = id.clone();
                    btn(b)
                        .square(30.)
                        .icon(sign, 16.)
                        .bare()
                        .selected(now == name)
                        .about(about)
                        .on_click(cx.listener(move |s, _, _, cx| s.size(&id, name, cx)))
                }))
        });
        let dark = scene.dark;
        let night = (page || phone).then(|| {
            let id = id.clone();
            small(
                "dark",
                if dark { "sun" } else { "moon" },
                if dark { "in the light" } else { "in the dark" },
            )
            .turns(40.)
            .on_click(self.acts(
                move || SceneAct::Dark {
                    id: id.clone(),
                    on: !dark,
                },
                cx,
            ))
        });
        let picks = self.picks;
        let point = small(
            "point",
            "pointer",
            "point at something on it: it goes along with your question",
        )
        .selected(picks)
        .on_click(cx.listener(move |s, _, w, cx| {
            s.point_at(!picks, cx);
            w.focus(&s.glass, cx)
        }));
        let more = small("more", "dots", "everything else")
            .selected(self.menu.is_some())
            .on_click(cx.listener(|s, _, _, cx| {
                s.menu = match s.menu {
                    Some(_) => None,
                    None => Some(motion::now()),
                };
                cx.notify()
            }));
        row()
            .w_full()
            .h(u(BAR))
            .flex_none()
            .gap(u(6.))
            .child(lead)
            .child(middle)
            .children(sizes)
            .children(night)
            .child(point)
            .child(more)
    }
    fn address(
        &mut self,
        s: &Scene,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let writes = self.address.read(cx).focused(window);
        if !writes && self.address.read(cx).text() != &*s.place {
            let place = s.place.clone();
            self.address.update(cx, |a, cx| a.set(&place, cx))
        }
        let focus = self.address.focus_handle(cx);
        let line = if writes {
            l.accent
        } else {
            l.outline.alpha(0.5)
        };
        // how far it is nobody knows, so it only goes on
        let loads = motion::turn(key((k, "loads")), s.loading, 200., Ease::Linear);
        let run = if loads > 0. { motion::round(1100.) } else { 0. };
        row()
            .flex_1()
            .min_w(u(60.))
            .h(u(BAR))
            .relative()
            .overflow_hidden()
            .px(u(12.))
            .gap(u(9.))
            .rounded(u(13.))
            .bg(l.field)
            .border_1()
            .border_color(motion::dye(key((k, "line")), line, 140.))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Left, {
                let area = self.address.clone();
                move |_, w, cx| {
                    if !area.read(cx).focused(w) {
                        w.focus(&focus, cx);
                        area.update(cx, |a, cx| a.pick_all(cx));
                        w.prevent_default();
                        cx.stop_propagation()
                    }
                }
            })
            .child(icon("world", 15., l.muted).flex_none())
            .child(div().flex_1().min_w_0().child(self.address.clone()))
            .when(loads > 0., |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left(relative(run * 1.3 - 0.3))
                        .w(relative(0.3))
                        .h(u(2.))
                        .bg(l.accent.alpha(loads)),
                )
            })
    }
}
impl Render for Stage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = own(&"stage".into(), window);
        let stand = self.stand;
        let side = |edge: bool| if edge || self.free { 0. } else { 14. };
        let (left, right) = (side(stand.edges.0), side(stand.edges.1));
        let head = match self.free {
            true => self.alone(k, &l, window, cx),
            false => self.head(k, &l, window, cx),
        };
        let room = (
            (stand.wide - left - right).max(0.),
            (stand.high - 42. - GAP).max(0.),
        );
        let body = self.body(room, k, &l, window, cx);
        col().size_full().child(head).child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .pt(u(GAP))
                .pl(u(left))
                .pr(u(right))
                .child(body),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn a_screen_has_a_short_name() {
        let mut s = Scene {
            what: "http://localhost:5173/".into(),
            ..Default::default()
        };
        assert_eq!(title(&s), "localhost:5173");
        s.title = "Shop".into();
        assert_eq!(title(&s), "Shop");
        assert_eq!(title(&Scene::default()), "opens");
    }
    #[test]
    fn a_size_is_known_by_its_numbers() {
        let mut s = Scene::default();
        (s.size.w, s.size.h, s.size.hand) = (390., 844., true);
        assert_eq!(sized(&s), "phone");
        (s.size.w, s.size.h) = (1180., 820.);
        assert_eq!(sized(&s), "tablet");
        (s.size.w, s.size.h, s.size.hand) = (1280., 800., false);
        assert_eq!(sized(&s), "computer");
        s.size.w = 900.;
        assert_eq!(sized(&s), "here");
    }
}
