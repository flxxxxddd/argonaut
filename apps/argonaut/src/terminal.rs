//! A real terminal: the screen of a command that runs in a chat, or a shell of the user that stands beside the chats.
//! Text is drawn as text, it can never become markup, a link or a command.
use std::{cell::Cell, collections::BTreeMap, rc::Rc, sync::Arc, time::Duration, time::Instant};

use argonaut_client::{
    Screens, TalkId, given,
    grid::Seat,
    protocol::{Command, Screen, Text},
    words::{one_line, span, tilde},
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{
    column::Stand,
    glass::{self, Glass},
    head,
    host::Host,
    page::Page,
};

/// A command in a chat has so many rows, a shell as many as there is room for.
const TALL: u64 = 24;

/// Where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    /// of a step in this chat
    Step(TalkId),
    /// of the user, beside the chats
    Own(u32),
}
/// What the mouse has picked: from one place between two letters to another, in rows of all that was printed.
#[derive(Default)]
struct Picked {
    from: (u64, usize),
    to: (u64, usize),
    /// the button is down
    held: bool,
    /// the rows that were seen meanwhile
    rows: BTreeMap<u64, String>,
}
impl Picked {
    fn span(&self) -> Option<((u64, usize), (u64, usize))> {
        (self.from != self.to).then(|| (self.from.min(self.to), self.from.max(self.to)))
    }
    fn text(&self) -> Option<String> {
        let (a, z) = self.span()?;
        let rows = self.rows.range(a.0..=z.0).map(|(n, row)| {
            let from = if *n == a.0 { a.1 } else { 0 };
            let to = if *n == z.0 { z.1 } else { usize::MAX };
            glass::part(row, from, to).trim_end().to_owned()
        });
        Some(rows.collect::<Vec<_>>().join("\n"))
    }
}

pub struct Terminal {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    whose: Whose,
    step: Text,
    /// how it stands on the page, when it is one beside the chats
    pub stand: Stand,
    pub glass: FocusHandle,
    live: Option<Arc<Screen>>,
    view: Option<Arc<Screen>>,
    heard: Instant,
    ended: bool,
    open: bool,
    /// the row of the history that is at the top, nothing follows the end
    anchor: Option<u64>,
    /// what the wheel has turned, less than a row
    turned: Pixels,
    /// so many rows were seen
    seen: u64,
    /// text of several lines waits for a second yes
    held: String,
    picked: Option<Picked>,
    /// the command that failed, and nobody wants to hear of it
    passed: u64,
    /// the letters on the screen, and how large one is
    bounds: Rc<Cell<Bounds<Pixels>>>,
    letter: Size<Pixels>,
    wide: Rc<Cell<Pixels>>,
    cols: u64,
    rows: u64,
    fit: Option<Task<()>>,
    fetch: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

/// What a key says to a program. `arrows`: it has asked for the other ones.
fn bytes(k: &Keystroke, arrows: bool) -> Option<String> {
    let m = k.modifiers;
    let mac = cfg!(target_os = "macos");
    let mut chars = k.key.chars();
    if m.control
        && let (Some(c), None) = (chars.next(), chars.next())
    {
        let c = match c {
            'a'..='z' => c as u8 - b'a' + 1,
            '[' | '3' => 27,
            '\\' | '4' => 28,
            ']' | '5' => 29,
            '^' | '6' => 30,
            '_' | '/' | '7' | '-' => 31,
            '@' | '2' => 0,
            _ => return None,
        } as char;
        return Some(if m.alt { format!("\x1b{c}") } else { c.into() });
    }
    // what an editor on a Mac does with them, in the words of a shell
    if mac && (m.platform || m.alt) {
        let c = match (&*k.key, m.platform) {
            ("left", true) => "\x01",
            ("right", true) => "\x05",
            ("backspace", true) => "\x15",
            ("left", _) => "\x1bb",
            ("right", _) => "\x1bf",
            ("backspace", _) => "\x1b\x7f",
            _ => "",
        };
        if !c.is_empty() {
            return Some(c.into());
        }
    }
    let more = 1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8;
    let walks = |c: char| match (more > 1, arrows) {
        (true, _) => format!("\x1b[1;{more}{c}"),
        (_, true) => format!("\x1bO{c}"),
        _ => format!("\x1b[{c}"),
    };
    let pages = |n: u8| match more > 1 {
        true => format!("\x1b[{n};{more}~"),
        false => format!("\x1b[{n}~"),
    };
    let first = |c: char| match more > 1 {
        true => format!("\x1b[1;{more}{c}"),
        false => format!("\x1bO{c}"),
    };
    match &*k.key {
        "up" => return Some(walks('A')),
        "down" => return Some(walks('B')),
        "right" => return Some(walks('C')),
        "left" => return Some(walks('D')),
        "home" => return Some(walks('H')),
        "end" => return Some(walks('F')),
        "insert" => return Some(pages(2)),
        "delete" => return Some(pages(3)),
        "pageup" => return Some(pages(5)),
        "pagedown" => return Some(pages(6)),
        "f1" => return Some(first('P')),
        "f2" => return Some(first('Q')),
        "f3" => return Some(first('R')),
        "f4" => return Some(first('S')),
        "f5" => return Some(pages(15)),
        "f6" => return Some(pages(17)),
        "f7" => return Some(pages(18)),
        "f8" => return Some(pages(19)),
        "f9" => return Some(pages(20)),
        "f10" => return Some(pages(21)),
        "f11" => return Some(pages(23)),
        "f12" => return Some(pages(24)),
        _ => {}
    }
    let named = match &*k.key {
        "enter" => "\r",
        "backspace" if m.control => "\x08",
        "backspace" => "\x7f",
        "tab" if m.shift => return Some("\x1b[Z".into()),
        "tab" => "\t",
        "escape" => "\x1b",
        "space" if m.control => "\0",
        "space" => " ",
        _ => "",
    };
    let text = if named.is_empty() {
        let text = k.key_char.clone().filter(|_| !m.control && !m.platform)?;
        // there this key writes letters of its own
        if mac && m.alt {
            return Some(text);
        }
        text
    } else {
        named.into()
    };
    Some(if m.alt { format!("\x1b{text}") } else { text })
}
/// A word that stands on its own in a shell.
fn quoted(path: &str) -> String {
    let plain = |c: char| c.is_alphanumeric() || "/._-+,:@%".contains(c);
    if !path.is_empty() && path.chars().all(plain) {
        path.into()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}
/// It would do more than to write a line.
fn acts(text: &str) -> bool {
    text.contains(['\r', '\n', '\x03', '\x04', '\x1b'])
}
fn plain(screen: &Screen) -> String {
    let lines = screen.lines.iter();
    let lines = lines.map(|l| {
        l.iter()
            .map(|c| &*c.t)
            .collect::<String>()
            .trim_end()
            .to_owned()
    });
    lines.collect::<Vec<_>>().join("\n")
}
impl Terminal {
    pub fn new(
        whose: Whose,
        step: Text,
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let glass = cx.focus_handle();
        let subs = vec![
            cx.on_focus(&glass, window, |t, window, cx| {
                if let Whose::Own(n) = t.whose {
                    let page = t.page.clone();
                    window.defer(cx, move |_, cx| {
                        page.update(cx, |p, cx| p.typed_in(n, cx)).ok();
                    })
                }
                cx.notify()
            }),
            cx.on_blur(&glass, window, |_, _, cx| cx.notify()),
        ];
        let me = Self {
            host,
            page,
            whose,
            step,
            stand: Stand::default(),
            glass,
            live: None,
            view: None,
            heard: Instant::now(),
            ended: false,
            open: true,
            anchor: None,
            turned: px(0.),
            seen: 0,
            held: String::new(),
            picked: None,
            passed: 0,
            bounds: Rc::default(),
            letter: Size::default(),
            wide: Rc::default(),
            cols: 0,
            rows: TALL,
            fit: None,
            fetch: None,
            _subs: subs,
        };
        // the engine shows a shell as soon as it is opened
        if !me.own() {
            me.ask(None, cx)
        }
        me
    }
    fn own(&self) -> bool {
        matches!(self.whose, Whose::Own(_))
    }
    fn screens(&self, cx: &App) -> Option<Screens> {
        let desk = &self.host.read(cx).desk;
        match self.whose {
            Whose::Step(id) => desk.talk(id)?.screens.get(&self.step).cloned(),
            Whose::Own(n) => desk.shell(n).map(|s| s.screens.clone()),
        }
    }
    fn tell(&self, f: impl FnOnce(Text, Text) -> Command, cx: &mut Context<Self>) {
        let (host, step) = (self.host.clone(), self.step.clone());
        let chat = match self.whose {
            Whose::Own(_) => "".into(),
            Whose::Step(id) => match host.read(cx).desk.talk(id) {
                Some(t) => t.current.clone(),
                None => return,
            },
        };
        let c = f(chat, step);
        // whoever has made us may be in the middle of something
        cx.defer(move |cx| host.update(cx, |h, cx| h.tell(c, cx)))
    }
    fn ask(&self, top: Option<u64>, cx: &mut Context<Self>) {
        self.tell(|chat, step| Command::Terminal { chat, step, top }, cx)
    }

    // ── what comes from it ──
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.screens(cx) else { return };
        if s.ended {
            if !self.ended {
                self.ended = true;
                self.held.clear();
                self.fetch = None;
                cx.notify()
            }
            return;
        }
        let new = |a: &Option<Arc<Screen>>, b: &Option<Arc<Screen>>| match (a, b) {
            (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
            (None, Some(_)) => true,
            _ => false,
        };
        if new(&self.live, &s.live) {
            let was = std::mem::replace(&mut self.live, s.live.clone());
            self.heard = Instant::now();
            let other = s
                .live
                .as_ref()
                .is_some_and(|s| self.cols > 0 && (s.cols, s.rows) != (self.cols, self.rows));
            if std::mem::take(&mut self.ended) || other && self.fit.is_none() {
                self.fits(cx)
            }
            self.goes_on(was, cx);
            self.looks();
            cx.notify()
        }
        // an answer to a question that nobody asks any more is left out
        if let Some(p) = s.page
            && p.requested == self.anchor
            && self.anchor.is_some()
            && !self.view.as_ref().is_some_and(|v| Arc::ptr_eq(v, &p))
        {
            self.anchor = Some(p.top);
            self.view = Some(p);
            self.looks();
            cx.notify()
        }
    }
    /// What was picked goes with the rows, and is gone when a program draws the screen anew.
    fn looks(&mut self) {
        let Some(v) = &self.view else { return };
        if self.picked.as_ref().is_some_and(|p| v.alternate && !p.held) {
            self.picked = None
        }
        if let Some(p) = &mut self.picked {
            let rows = v.lines.iter().enumerate();
            p.rows
                .extend(rows.map(|(i, l)| (v.top + i as u64, l.iter().map(|c| &*c.t).collect())))
        }
    }
    fn goes_on(&mut self, was: Option<Arc<Screen>>, cx: &mut Context<Self>) {
        let (Some(t), Some(at)) = (self.live.clone(), self.anchor) else {
            return self.go_down();
        };
        match was {
            Some(w) if w.alternate == t.alternate && t.first != t.bottom && at < t.bottom => {
                if at < t.first || w.cols != t.cols || w.rows != t.rows {
                    self.seek(at, cx)
                }
            }
            _ => self.go_down(),
        }
    }
    fn go_down(&mut self) {
        self.fetch = None;
        self.anchor = None;
        self.view = self.live.clone();
        if self.open {
            self.seen = self.end()
        }
    }
    fn first(&self) -> u64 {
        self.live.as_ref().map_or(0, |t| t.first)
    }
    fn bottom(&self) -> u64 {
        self.live.as_ref().map_or(0, |t| t.bottom)
    }
    fn end(&self) -> u64 {
        self.live.as_ref().map_or(0, |t| t.end.max(t.bottom))
    }
    fn top(&self) -> u64 {
        self.anchor.unwrap_or(self.bottom())
    }
    fn seek(&mut self, row: u64, cx: &mut Context<Self>) {
        if self.live.is_none() || self.ended {
            return;
        }
        cx.notify();
        if row >= self.bottom() || self.first() == self.bottom() {
            return self.go_down();
        }
        self.held.clear();
        self.anchor = Some(row.max(self.first()));
        // a wheel asks for many rows, one answer is enough
        if self.fetch.is_none() {
            self.fetch = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(35))
                    .await;
                this.update(cx, |t, cx| {
                    if !t.ended && t.anchor.is_some() {
                        t.ask(t.anchor, cx)
                    }
                    if let Some(task) = t.fetch.take() {
                        task.detach()
                    }
                })
                .ok();
            }))
        }
    }

    // ── what goes to it ──
    fn put(&mut self, data: impl Into<String>, cx: &mut Context<Self>) {
        if !self.ended {
            let data = data.into();
            self.tell(|chat, step| Command::TerminalInput { chat, step, data }, cx)
        }
    }
    /// Keys that were typed: what was picked is over with that.
    fn types(&mut self, data: String, cx: &mut Context<Self>) {
        self.picked = None;
        self.put(data, cx);
        cx.notify()
    }
    fn take_in(&mut self, text: String, cx: &mut Context<Self>) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        let marked = self.live.as_ref().is_some_and(|s| s.pastes);
        if text.is_empty() {
        } else if marked {
            // nothing in it can end the paste
            self.types(
                format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")),
                cx,
            )
        } else if acts(&text) {
            self.held = text;
            cx.notify()
        } else {
            self.types(text, cx)
        }
    }
    fn paste(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|c| c.text());
        self.take_in(text.unwrap_or_default(), cx)
    }
    /// Files were dropped on it.
    pub fn dropped(&mut self, files: &[std::path::PathBuf], cx: &mut Context<Self>) {
        let all: Vec<_> = files
            .iter()
            .filter_map(|p| p.to_str())
            .map(quoted)
            .collect();
        self.take_in(format!("{} ", all.join(" ")), cx)
    }
    pub fn under(&self, at: Point<Pixels>) -> bool {
        self.bounds.get().contains(&at)
    }
    /// The program is told how large it is, a moment after that has changed.
    fn fits(&mut self, cx: &mut Context<Self>) {
        let wait = if self.live.is_some() { 140 } else { 0 };
        self.fit = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
            this.update(cx, |t, cx| {
                let (cols, rows) = (t.cols, t.rows);
                if !t.ended && cols > 0 {
                    t.tell(
                        |chat, step| Command::TerminalSize {
                            chat,
                            step,
                            cols,
                            rows,
                        },
                        cx,
                    )
                }
                if let Some(task) = t.fit.take() {
                    task.detach()
                }
            })
            .ok();
        }))
    }
    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.home(w, cx)).ok();
        })
    }
    fn copy(&self, cx: &mut Context<Self>) {
        let text = self.picked.as_ref().and_then(Picked::text);
        if let Some(text) = text.or_else(|| self.view.as_ref().map(|v| plain(v))) {
            cx.write_to_clipboard(ClipboardItem::new_string(text))
        }
    }
    fn page_by(&self) -> u64 {
        self.live.as_ref().map_or(TALL, |s| s.rows.max(2) - 1)
    }

    // ── the mouse ──
    /// The place between two letters that is next to this point.
    fn spot(&self, at: Point<Pixels>) -> (u64, usize) {
        let b = self.bounds.get();
        let top = self.view.as_ref().map_or(0, |v| v.top);
        let rows = self.rows.max(1) as f32;
        let y = ((at.y - b.top()) / self.letter.height).clamp(0., rows - 1.);
        let x = ((at.x - b.left()) / self.letter.width).clamp(0., self.cols as f32);
        (top + y as u64, x.round() as usize)
    }
    fn press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.glass, cx);
        cx.notify();
        if self.letter.width <= px(0.) || self.view.is_none() {
            return;
        }
        let at = self.spot(e.position);
        let was = self.picked.take();
        let mut p = Picked {
            from: at,
            to: at,
            held: true,
            ..Default::default()
        };
        if let Some(was) = was.filter(|_| e.modifiers.shift) {
            p.from = was.from;
            p.rows = was.rows
        }
        self.picked = Some(p);
        self.looks();
        if let Some(p) = self.picked.as_mut().filter(|_| e.click_count > 1) {
            let row = p.rows.get(&at.0).cloned().unwrap_or_default();
            let (a, z) = if e.click_count == 2 {
                let b = self.bounds.get();
                glass::word(
                    &row,
                    ((e.position.x - b.left()) / self.letter.width) as usize,
                )
            } else {
                (0, glass::wide(&row))
            };
            (p.from, p.to) = ((at.0, a), (at.0, z))
        }
    }
    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let to = self.spot(at);
        if let Some(p) = self.picked.as_mut().filter(|p| p.held && p.to != to) {
            p.to = to;
            cx.notify()
        }
    }
    fn release(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.picked else { return };
        p.held = false;
        match p.text() {
            None => self.picked = None,
            #[cfg(target_os = "linux")]
            Some(text) => cx.write_to_primary(ClipboardItem::new_string(text)),
            #[cfg(not(target_os = "linux"))]
            Some(_) => {}
        }
        cx.notify()
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let k = &e.keystroke;
        let m = k.modifiers;
        let only_shift = m.shift && !m.control && !m.alt && !m.platform;
        let ours = if cfg!(target_os = "macos") {
            m.platform
        } else {
            m.control && m.shift
        };
        // a program that draws the whole screen has these for itself
        let history = only_shift && self.live.as_ref().is_none_or(|s| !s.alternate);
        match &*k.key {
            "escape" if m.shift => return self.leave(window, cx),
            "pageup" if history => {
                return self.seek(self.top().saturating_sub(self.page_by()), cx);
            }
            "pagedown" if history => return self.seek(self.top() + self.page_by(), cx),
            "home" if history => return self.seek(self.first(), cx),
            "end" if history => {
                self.go_down();
                return cx.notify();
            }
            "c" if ours => return self.copy(cx),
            "escape" if !self.held.is_empty() => {
                self.held.clear();
                return cx.notify();
            }
            "enter" if !self.held.is_empty() && !e.is_held => return self.paste_held(cx),
            _ => {}
        }
        if !self.held.is_empty() || self.ended {
            return;
        }
        if &*k.key == "v" && ours || &*k.key == "insert" && only_shift {
            self.go_down();
            return self.paste(cx);
        }
        let arrows = self.live.as_ref().is_some_and(|s| s.arrows);
        if let Some(t) = bytes(k, arrows) {
            // who types wants to see what comes of it
            if self.anchor.is_some() {
                self.go_down()
            }
            self.types(t, cx)
        }
    }
    fn paste_held(&mut self, cx: &mut Context<Self>) {
        let held = std::mem::take(&mut self.held);
        self.types(held, cx)
    }
    fn wheel(&mut self, e: &ScrollEvent, high: Pixels, cx: &mut Context<Self>) {
        // two fingers and a soft wheel say it in small pieces, and only whole rows move
        self.turned += e.delta.pixel_delta(high).y;
        let rows = (self.turned / high).trunc();
        let dy = high * rows;
        let up = self.turned > px(0.);
        // a program that draws the whole screen has no history here, it scrolls by itself
        if let Some(s) = self.live.as_ref().filter(|s| s.alternate && !self.ended) {
            cx.stop_propagation();
            let key = match (up, s.arrows) {
                (true, true) => "\x1bOA",
                (true, _) => "\x1b[A",
                (_, true) => "\x1bOB",
                _ => "\x1b[B",
            };
            if dy != px(0.) {
                self.turned -= dy;
                self.put(key.repeat(rows.abs().min(30.) as usize), cx)
            }
            return;
        }
        if self.ended || (up && self.top() <= self.first()) || (!up && self.anchor.is_none()) {
            // there is no more of it: the page around it moves
            self.turned = px(0.);
            return;
        }
        cx.stop_propagation();
        if dy == px(0.) {
            return;
        }
        self.turned -= dy;
        let rows = rows.abs() as u64;
        let to = if up {
            self.top().saturating_sub(rows)
        } else {
            self.top() + rows
        };
        self.seek(to, cx)
    }

    // ── how it looks ──
    fn keys(&self, wide: f32, turn: f32, cx: &mut Context<Self>) -> Div {
        let bare = |id: &'static str| btn(id).bare().font(12.).pad(16.);
        let unread = self.end().saturating_sub(self.seen);
        let (live, some) = (!self.ended, self.view.is_some());
        row()
            .flex_none()
            .gap(u(2.))
            .when(live && (self.anchor.is_some() || !self.open), |d| {
                d.child(
                    bare("t-live")
                        .text(if unread > 0 {
                            format!("{unread} new")
                        } else {
                            "live".into()
                        })
                        .about(format!("to the end, {unread} lines were not seen"))
                        .selected(unread > 0)
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.open = true;
                            t.go_down();
                            cx.notify()
                        })),
                )
            })
            .when(self.open && live && self.top() > self.first(), |d| {
                d.child(
                    bare("t-up")
                        .wide(32.)
                        .icon("arrow-up", 15.)
                        .about("previous page")
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.seek(t.top().saturating_sub(t.page_by()), cx)
                        })),
                )
            })
            .when(self.open && live && self.anchor.is_some(), |d| {
                d.child(
                    bare("t-down")
                        .wide(32.)
                        .icon("arrow-down", 15.)
                        .about("next page")
                        .on_click(cx.listener(|t, _, _, cx| t.seek(t.top() + t.page_by(), cx))),
                )
            })
            .when(live && wide > 420., |d| {
                d.child(
                    bare("t-c")
                        .text("ctrl c")
                        .about("interrupt")
                        .on_click(cx.listener(|t, _, _, cx| t.put("\x03", cx))),
                )
                .child(
                    bare("t-d")
                        .text("ctrl d")
                        .about("end of input")
                        .on_click(cx.listener(|t, _, _, cx| t.put("\x04", cx))),
                )
            })
            .child(
                bare("t-copy")
                    .wide(32.)
                    .icon("copy", 15.)
                    .about("copy what is on the screen")
                    .enabled(some)
                    .on_click(cx.listener(|t, _, _, cx| t.copy(cx))),
            )
            .child(
                bare("t-fold")
                    .wide(32.)
                    .icon("chevron-down", 15.)
                    .turned(180. * turn)
                    .about(if self.open { "collapse" } else { "expand" })
                    .on_click(cx.listener(|t, _, w, cx| {
                        t.open = !t.open;
                        if !t.open {
                            t.held.clear();
                            if t.glass.is_focused(w) {
                                t.leave(w, cx)
                            }
                        } else if t.anchor.is_none() {
                            t.go_down()
                        }
                        cx.notify()
                    })),
            )
    }
}
/// What both of them show of the program.
struct Seen {
    focused: bool,
    size: Pixels,
    cursor: Option<(u64, u64)>,
    view: Option<Arc<Screen>>,
}
impl Terminal {
    /// How many letters have room, and what there is to draw.
    fn measure(
        &mut self,
        wide: Pixels,
        high: Option<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Seen {
        let l = look(cx);
        let size = at(if self.own() { 13. } else { 12. }, window);
        self.letter = glass::letter(&l, size, window);
        if wide > px(0.) {
            let cols = ((wide / self.letter.width).floor() as u64).clamp(20, 400);
            let rows = high.map_or(TALL, |h| {
                ((h / self.letter.height).floor() as u64).clamp(5, 200)
            });
            if (cols, rows) != (self.cols, self.rows) {
                (self.cols, self.rows) = (cols, rows);
                self.fits(cx)
            }
        }
        let view = self.view.clone();
        let cursor = view
            .as_ref()
            .and_then(|v| v.cursor.as_ref())
            .filter(|_| self.anchor.is_none() && !self.ended)
            .and_then(|c| Some((*c.first()?, *c.get(1)?)));
        Seen {
            focused: self.glass.is_focused(window),
            size,
            cursor,
            view,
        }
    }
    fn ground(&self, l: &Look) -> Hsla {
        if self.own() { l.card } else { l.control }
    }
    /// The letters, and the mouse over them.
    /// `up` is how much of them is above the edge.
    fn pane(
        &self,
        k: u64,
        up: Pixels,
        seen: &Seen,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let high = self.letter.height;
        // it glides to where one types
        let cursor = seen.cursor.map(|(y, x)| {
            let ms = if seen.focused { 80. } else { 0. };
            let (y, x) = (
                motion::go(key((k, "y")), y as f32, ms, Ease::Out),
                motion::go(key((k, "x")), x as f32, ms, Ease::Out),
            );
            (y, x)
        });
        let shown = Glass {
            screen: seen.view.clone(),
            ground: self.ground(l),
            look: l.clone(),
            size: seen.size,
            letter: self.letter,
            cursor,
            focused: seen.focused,
            picked: self.picked.as_ref().and_then(Picked::span),
        };
        let (bounds, me) = (self.bounds.clone(), cx.weak_entity());
        let held = self.picked.as_ref().is_some_and(|p| p.held);
        let letters = canvas(
            move |b, _, _| bounds.set(b),
            move |b, _, window, cx| {
                shown.paint(b, window, cx);
                if !held {
                    return;
                }
                let t = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        t.update(cx, |t, cx| match e.pressed_button {
                            Some(MouseButton::Left) => t.drag(e.position, cx),
                            _ => t.release(cx),
                        })
                        .ok();
                    }
                });
                let t = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        t.update(cx, |t, cx| t.release(cx)).ok();
                    }
                })
            },
        );
        let d = div()
            .id("glass")
            .key_context("Terminal")
            .track_focus(&self.glass)
            .role(Role::Terminal)
            .w_full()
            .overflow_hidden()
            .bg(self.ground(l))
            .border(px(1.5))
            .border_color(if seen.focused {
                l.accent
            } else {
                transparent_black()
            })
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_scroll(cx.listener(move |t, e, _, cx| t.wheel(e, high, cx)))
            .child(
                div()
                    .size_full()
                    .p(u(8.5))
                    .child(letters.relative().top(-up).size_full()),
            );
        #[cfg(target_os = "linux")]
        let d = d.on_mouse_down(
            MouseButton::Middle,
            cx.listener(|t, _, w, cx| {
                window_focus(&t.glass, w, cx);
                let text = cx.read_from_primary().and_then(|c| c.text());
                t.take_in(text.unwrap_or_default(), cx)
            }),
        );
        d
    }
    /// A text that would do something by itself waits for a yes.
    fn asks(&self, cx: &mut Context<Self>) -> Option<Div> {
        let n = self.held.lines().count().max(self.held.split('\r').count());
        (!self.held.is_empty()).then(|| {
            row()
                .gap(u(6.))
                .child(
                    btn("t-paste")
                        .selected(true)
                        .text(if n > 1 {
                            format!("paste {n} lines")
                        } else {
                            "paste it".into()
                        })
                        .about("it does something as soon as it is pasted")
                        .on_click(cx.listener(|t, _, w, cx| {
                            t.paste_held(cx);
                            window_focus(&t.glass, w, cx)
                        })),
                )
                .child(btn("t-no").text("no").on_click(cx.listener(|t, _, w, cx| {
                    t.held.clear();
                    window_focus(&t.glass, w, cx);
                    cx.notify()
                })))
        })
    }
    /// A command has failed: the agent can look at it.
    fn failed(
        &self,
        n: u32,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let over = self.live.as_ref().filter(|_| !self.ended);
        let over = over.and_then(|s| s.over.clone());
        let over = over.filter(|o| o.bad && o.n != self.passed);
        // what it says stays while it goes
        let kept = window.use_keyed_state("failed", cx, |_, _| None);
        if over.is_some() {
            kept.update(cx, |k, _| *k = over.clone())
        }
        let rise = motion::rise(
            key((k, "failed")),
            over.is_some(),
            (360., Ease::Back(1.5)),
            (160., Ease::In),
        );
        let o = kept.read(cx).clone().filter(|_| rise > 0.)?;
        let name = match one_line(&o.command) {
            t if t.is_empty() => "the last command".into(),
            t => t,
        };
        let page = self.page.clone();
        let card = frost(l)
            .rounded(u(l.round(17.)))
            .p(u(6.))
            .pl(u(13.))
            .flex()
            .items_center()
            .gap(u(8.))
            .child(mark("sign", Kind::Fail))
            .child(
                said(name)
                    .max_w(u((self.stand.wide - 250.).clamp(60., 320.)))
                    .font_family(l.mono.clone())
                    .text_size(u(12.)),
            )
            .child(
                said(o.code.to_string())
                    .flex_none()
                    .text_size(u(12.))
                    .text_color(l.danger),
            )
            .child(
                btn("t-fix")
                    .high(34.)
                    .icon("wand", 16.)
                    .text("fix it")
                    .selected(true)
                    .about("the agent gets what it has printed, and looks for the reason")
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.passed = o.n;
                        let page = page.clone();
                        w.defer(cx, move |w, cx| {
                            page.update(cx, |p, cx| p.repair(n, w, cx)).ok();
                        });
                        cx.notify()
                    })),
            )
            .child(
                btn("t-pass")
                    .square(34.)
                    .bare()
                    .icon("x", 15.)
                    .about("leave it")
                    .on_click(cx.listener(move |t, _, w, cx| {
                        t.passed = o.n;
                        window_focus(&t.glass, w, cx);
                        cx.notify()
                    })),
            );
        Some(
            div()
                .absolute()
                .bottom(u(12. - 16. * (1. - rise)))
                .right(u(14.))
                .opacity(rise.clamp(0., 1.))
                .child(scaled(0.9 + 0.1 * rise, card)),
        )
    }
    /// One beside the chats: it has a head as they have, and the rest is the screen.
    fn beside(&mut self, n: u32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let l = look(cx);
        let k = own(&"terminal".into(), window);
        let stand = self.stand;
        let side = |edge: bool| if edge { 0. } else { 14. };
        let (left, right) = (side(stand.edges.0), side(stand.edges.1));
        let around = 2. * 8.5 + 3.;
        let (wide, high) = (
            (stand.wide - left - right - around).max(0.),
            (stand.high - 50. - around).max(0.),
        );
        let (wide, high) = (at(wide, window), at(high, window));
        let seen = self.measure(wide, Some(high), window, cx);
        let host = self.host.read(cx);
        let desk = &host.desk;
        let Some(shell) = desk.shell(n) else {
            return div().into_any_element();
        };
        let given = given(&shell.id);
        let along = desk.front().extra.contains(&given);
        let title = seen.view.as_ref().map(|v| v.title.trim().to_owned());
        let at_ = tilde(&shell.at);
        let title = title.filter(|t| !t.is_empty() && *t != at_);
        let title = title.unwrap_or("terminal".into());
        let back = self.anchor.is_some() && !self.ended;
        let unread = self.end().saturating_sub(self.seen);
        let ink = motion::dye(
            key((k, "ink")),
            if seen.focused { l.fg } else { l.muted },
            200.,
        );
        let sign = motion::dye(
            key((k, "sign")),
            if seen.focused { l.accent } else { l.muted },
            200.,
        );
        let host = self.host.clone();
        let own = row()
            .gap(u(6.))
            .when(back, |d| {
                d.child(
                    btn("t-live")
                        .high(40.)
                        .icon("arrow-down", 16.)
                        .text(if unread > 0 && stand.wide > 480. {
                            format!("{unread} new")
                        } else {
                            String::new()
                        })
                        .base(l.accent.alpha(0.16))
                        .about("to the end")
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.go_down();
                            cx.notify()
                        })),
                )
            })
            .child(
                btn("t-give")
                    .high(40.)
                    .least(40.)
                    .icon("message", 17.)
                    .text(if along && stand.wide > 560. {
                        "goes along"
                    } else {
                        ""
                    })
                    .base(if along { l.accent.alpha(0.16) } else { l.card })
                    .about(if along {
                        "the agent will see what is here, take it back"
                    } else {
                        "give what is here to the agent, with the next question"
                    })
                    .on_click(move |_, _, cx| {
                        let given = given.clone();
                        host.update(cx, |h, cx| {
                            let front = h.desk.front;
                            h.with_talk(front, cx, |t, _, now| t.flip(&given, now))
                        });
                    }),
            );
        let name = head::grip(Seat::Shell(n), stand, title.clone().into(), &self.page)
            .child(
                row()
                    .gap(u(8.))
                    .child(icon("terminal-2", 16., sign).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(swap("title", title, ink).size(15.).weight(FontWeight::BOLD)),
                    ),
            )
            .child(
                swap("note", at_, l.muted)
                    .size(12.)
                    .weight(FontWeight::MEDIUM),
            );
        let head = head::bar(
            Seat::Shell(n),
            stand,
            name,
            Some(own.into_any_element()),
            &self.page,
            cx,
        );
        // while it gets smaller the line one types in stays in sight
        let rows = seen.cursor.map_or(0, |c| c.0 + 1) as f32;
        let up = (self.letter.height * rows - high).max(px(0.));
        let asks = self.asks(cx);
        let failed = self.failed(n, k, &l, window, cx);
        let glass = self
            .pane(k, up, &seen, &l, cx)
            .aria_label("a terminal of your own")
            .size_full()
            .rounded(u(l.round(16.)));
        col()
            .size_full()
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .pt(u(8.))
                    .pl(u(left))
                    .pr(u(right))
                    .relative()
                    .child(glass)
                    .children(failed)
                    .children(asks.map(|d| {
                        d.absolute()
                            .bottom(u(12.))
                            .left(u(left + 12.))
                            .p(u(6.))
                            .rounded(u(l.round(16.)))
                            .bg(look::tint(l.bg.alpha(1.), l.card))
                    })),
            )
            .into_any_element()
    }
}
impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Whose::Own(n) = self.whose {
            return self.beside(n, window, cx);
        }
        let l = look(cx);
        let k = own(&"terminal".into(), window);
        let reveal = motion::turn(key((k, "reveal")), self.open, 240., Ease::InOut);
        let one = f32::from(at(1., window));
        let wide = f32::from(self.wide.get()) / one;
        let inside = self.wide.get() - at(20., window);
        let seen = self.measure(inside, None, window, cx);
        let seconds = self.live.as_ref().map_or(0, |t| t.elapsed) as f64
            + if self.ended {
                0.
            } else {
                self.heard.elapsed().as_secs_f64().floor()
            };
        let cwd = self.live.as_ref().map_or(String::new(), |t| tilde(&t.cwd));
        let mut about = format!(
            "{} · {}",
            if self.ended { "ended" } else { "running" },
            span(seconds)
        );
        if !cwd.is_empty() {
            about += &format!(" · {cwd}")
        }
        let rows = match &self.live {
            Some(t) if t.bottom > t.first => t.rows,
            _ => {
                let lines = seen.view.as_ref().map_or(0, |v| v.lines.len()) as u64;
                lines.max(seen.cursor.map_or(0, |c| c.0 + 1)).max(6)
            }
        };
        let tall = self.letter.height * rows as f32 + at(20., window);
        let hint = match () {
            _ if !self.open || self.ended => "",
            _ if self.anchor.is_some() => {
                "history · shift + end goes to the end, and so does typing"
            }
            _ if seen.focused && cfg!(target_os = "macos") => {
                "keys go to the command · shift + esc leaves · cmd + v pastes"
            }
            _ if seen.focused => {
                "keys go to the command · shift + esc leaves · ctrl + shift + v pastes"
            }
            _ => "click to type · scroll for history",
        };
        let width = self.wide.clone();
        let measure = canvas(
            move |b, w, _| {
                if width.replace(b.size.width) != b.size.width {
                    w.refresh()
                }
            },
            |_, _, _, _| {},
        );
        let asks = self.asks(cx);
        col()
            .w_full()
            .relative()
            .gap(u(6.))
            .child(measure.absolute().inset_0())
            .child(
                row()
                    .h(u(32.))
                    .gap(u(10.))
                    .child(mark("t-mark", if self.ended { Kind::Off } else { Kind::Run }).size(18.))
                    .child(
                        said(about)
                            .flex_1()
                            .text_size(u(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    )
                    .child(self.keys(wide, reveal, cx)),
            )
            .when(reveal > 0., |d| {
                d.child(
                    self.pane(k, px(0.), &seen, &l, cx)
                        .aria_label("terminal of this command")
                        .h((tall * reveal).round())
                        .opacity(reveal)
                        .rounded(u(l.round(14.))),
                )
            })
            .when(!hint.is_empty(), |d| d.child(quiet(hint, &l)))
            .children(asks)
            .into_any_element()
    }
}
fn window_focus(to: &FocusHandle, window: &mut Window, cx: &mut App) {
    window.focus(to, cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn key(k: &'static str) -> Option<String> {
        said(k, false)
    }
    fn said(k: &'static str, arrows: bool) -> Option<String> {
        let mut k = Keystroke::parse(k).unwrap();
        if k.key.chars().count() == 1 && !k.modifiers.control {
            k.key_char = Some(k.key.clone())
        }
        bytes(&k, arrows)
    }
    #[test]
    fn keys_are_what_a_program_expects() {
        assert_eq!(key("ctrl-c").unwrap(), "\x03");
        assert_eq!(key("enter").unwrap(), "\r");
        assert_eq!(key("shift-tab").unwrap(), "\x1b[Z");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(key("alt-b").unwrap(), "\x1bb");
        assert_eq!(key("ы").unwrap(), "ы");
        assert_eq!(key("f5").unwrap(), "\x1b[15~");
        assert_eq!(key("shift-f1").unwrap(), "\x1b[1;2P");
        assert_eq!(key("up").unwrap(), "\x1b[A");
        assert_eq!(said("up", true).unwrap(), "\x1bOA");
        assert_eq!(said("ctrl-right", true).unwrap(), "\x1b[1;5C");
        assert_eq!(key("ctrl-delete").unwrap(), "\x1b[3;5~");
        assert_eq!(key("ctrl-space").unwrap(), "\0");
    }
    #[test]
    fn what_is_picked_goes_over_rows() {
        let mut p = Picked {
            from: (7, 2),
            to: (5, 3),
            ..Default::default()
        };
        p.rows
            .extend([(5, "one two  ".into()), (6, "".into()), (7, "日本".into())]);
        assert_eq!(p.text().unwrap(), " two\n\n日");
        p.to = p.from;
        assert!(p.text().is_none());
    }
    #[test]
    fn a_dropped_file_is_one_word() {
        assert_eq!(quoted("/a/b.txt"), "/a/b.txt");
        assert_eq!(quoted("/a b/it's"), r"'/a b/it'\''s'");
    }
    #[test]
    fn a_text_that_would_run_is_asked_about() {
        assert!(acts("ls\n") && acts("\x03") && !acts("ls -la"));
    }
}
