//! The real screen of one command that runs. Text is drawn as text, it can never become markup, a link or a command.
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration, time::Instant};

use argonaut_client::{
    protocol::{Command, Letters, Screen, Text},
    words::{span, tilde},
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};
use serde_json::Value;

use crate::hands::Hands;

const TALL: u64 = 24;
const SIZE: f32 = 12.;
const DYE: [&str; 16] = [
    "#5b6078", "#e06c75", "#7fbf7f", "#d9b36c", "#6fa8dc", "#c792ea", "#62b8b8", "#c8ccd4",
    "#7a8099", "#f28b93", "#a0d8a0", "#f0cf8e", "#93c2f0", "#dcb2f5", "#8bd5d5", "#ffffff",
];

pub struct Terminal {
    step: Text,
    to: Hands,
    glass: FocusHandle,
    live: Option<Arc<Screen>>,
    view: Option<Arc<Screen>>,
    heard: Instant,
    ended: bool,
    open: bool,
    /// the row of the history that is at the top, nothing follows the end
    anchor: Option<u64>,
    /// so many rows were seen
    seen: u64,
    /// text of several lines waits for a second yes
    held: String,
    wide: Rc<Cell<Pixels>>,
    cols: u64,
    fit: Option<Task<()>>,
    fetch: Option<Task<()>>,
}

/// What a key says to a program.
fn bytes(k: &Keystroke) -> Option<String> {
    let m = k.modifiers;
    let mut chars = k.key.chars();
    if m.control
        && let (Some(c @ 'a'..='z'), None) = (chars.next(), chars.next())
    {
        return Some(((c as u8 - b'a' + 1) as char).into());
    }
    let named = match &*k.key {
        "enter" => "\r",
        "backspace" => "\x7f",
        "tab" if m.shift => "\x1b[Z",
        "tab" => "\t",
        "escape" => "\x1b",
        "up" => "\x1b[A",
        "down" => "\x1b[B",
        "right" => "\x1b[C",
        "left" => "\x1b[D",
        "home" => "\x1b[H",
        "end" => "\x1b[F",
        "pageup" => "\x1b[5~",
        "pagedown" => "\x1b[6~",
        "delete" => "\x1b[3~",
        "space" => " ",
        _ => "",
    };
    let text = if named.is_empty() {
        k.key_char.clone().filter(|_| !m.control && !m.platform)?
    } else {
        named.into()
    };
    Some(if m.alt { format!("\x1b{text}") } else { text })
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
/// A number is one of the sixteen, a text is a colour of its own.
fn ink(c: &Value, l: &Look) -> Option<Hsla> {
    let c = match c {
        Value::Number(n) => {
            let c = look::hex(DYE.get(n.as_u64()? as usize)?)?;
            // the theme decides the plain colours: on a light one the bright ones are darker
            if l.dark {
                c
            } else {
                look::lighter(c, 1. / 1.7)
            }
        }
        Value::String(s) => look::hex(s)?,
        _ => return None,
    };
    Some(c)
}

impl Terminal {
    pub fn new(step: Text, to: Hands, _: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = Self {
            step,
            to,
            glass: cx.focus_handle(),
            live: None,
            view: None,
            heard: Instant::now(),
            ended: false,
            open: true,
            anchor: None,
            seen: 0,
            held: String::new(),
            wide: Rc::default(),
            cols: 0,
            fit: None,
            fetch: None,
        };
        me.ask(None, cx);
        me
    }
    fn tell(&self, f: impl FnOnce(Text, Text) -> Command, cx: &mut Context<Self>) {
        let (to, step) = (self.to.clone(), self.step.clone());
        let Some(chat) = to.talk(cx).map(|t| t.current.clone()) else {
            return;
        };
        let c = f(chat, step);
        // whoever has made us may be in the middle of something
        cx.defer(move |cx| to.tell(c, cx))
    }
    fn ask(&self, top: Option<u64>, cx: &mut Context<Self>) {
        self.tell(|chat, step| Command::Terminal { chat, step, top }, cx)
    }

    // ── what comes from it ──
    pub fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self
            .to
            .talk(cx)
            .and_then(|t| t.screens.get(&self.step).cloned())
        else {
            return;
        };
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
            if std::mem::take(&mut self.ended) {
                self.fits(cx)
            }
            self.goes_on(was, cx);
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
            cx.notify()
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
    fn paste(&mut self, cx: &mut Context<Self>) {
        let text = cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_default();
        if acts(&text) {
            self.held = text;
            cx.notify()
        } else if !text.is_empty() {
            self.put(text, cx)
        }
    }
    /// The program is told how wide it is, a moment after that has changed.
    fn fits(&mut self, cx: &mut Context<Self>) {
        self.fit = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(160))
                .await;
            this.update(cx, |t, cx| {
                let cols = t.cols;
                if !t.ended && cols > 0 {
                    t.tell(
                        |chat, step| Command::TerminalSize {
                            chat,
                            step,
                            cols,
                            rows: TALL,
                        },
                        cx,
                    )
                }
            })
            .ok();
        }))
    }
    fn leave(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.to.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.home(w, cx)).ok();
        })
    }
    fn copy(&self, cx: &mut Context<Self>) {
        if let Some(v) = &self.view {
            cx.write_to_clipboard(ClipboardItem::new_string(plain(v)))
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let k = &e.keystroke;
        let m = k.modifiers;
        let only_shift = m.shift && !m.control && !m.alt && !m.platform;
        let ours = m.control && m.shift || m.platform;
        match &*k.key {
            "escape" if m.shift => return self.leave(window, cx),
            "pageup" if only_shift => return self.seek(self.top().saturating_sub(TALL), cx),
            "pagedown" if only_shift => return self.seek(self.top() + TALL, cx),
            "home" if only_shift => return self.seek(self.first(), cx),
            "end" if only_shift => {
                self.go_down();
                return cx.notify();
            }
            "c" if ours => return self.copy(cx),
            "escape" if !self.held.is_empty() => {
                self.held.clear();
                return cx.notify();
            }
            _ => {}
        }
        if self.anchor.is_some() || !self.held.is_empty() || self.ended {
            return;
        }
        if &*k.key == "v" && ours {
            return self.paste(cx);
        }
        if let Some(t) = bytes(k) {
            self.put(t, cx)
        }
    }
    fn wheel(&mut self, e: &ScrollEvent, high: Pixels, cx: &mut Context<Self>) {
        let dy = e.delta.pixel_delta(high).y;
        let up = dy > px(0.);
        if self.ended
            || dy == px(0.)
            || (up && self.top() <= self.first())
            || (!up && self.anchor.is_none())
        {
            return;
        }
        cx.stop_propagation();
        let rows = (dy.abs() / high).round().max(1.) as u64;
        let to = if up {
            self.top().saturating_sub(rows)
        } else {
            self.top() + rows
        };
        self.seek(to, cx)
    }

    // ── how it looks ──
    fn row(&self, line: &[Letters], high: Pixels, l: &Look) -> Div {
        let mut text = String::new();
        let mut runs = vec![];
        for c in line.iter().filter(|c| !c.t.is_empty()) {
            let (fore, back) = (ink(&c.f, l).unwrap_or(l.fg), ink(&c.b, l));
            let (fore, back) = if c.s & 4 != 0 {
                (back.unwrap_or(look::tint(l.bg, l.control)), Some(fore))
            } else {
                (fore, back)
            };
            text.push_str(&c.t);
            runs.push(TextRun {
                len: c.t.len(),
                font: Font {
                    weight: if c.s & 1 != 0 {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    },
                    ..font(l.mono.clone())
                },
                color: fore,
                background_color: back,
                underline: (c.s & 2 != 0).then(|| UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                strikethrough: None,
            })
        }
        div().h(high).when(!text.is_empty(), |d| {
            d.child(StyledText::new(text).with_runs(runs))
        })
    }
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
                        .on_click(
                            cx.listener(|t, _, _, cx| t.seek(t.top().saturating_sub(TALL), cx)),
                        ),
                )
            })
            .when(self.open && live && self.anchor.is_some(), |d| {
                d.child(
                    bare("t-down")
                        .wide(32.)
                        .icon("arrow-down", 15.)
                        .about("next page")
                        .on_click(cx.listener(|t, _, _, cx| t.seek(t.top() + TALL, cx))),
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
impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = own(&"terminal".into(), window);
        let reveal = motion::turn(key((k, "reveal")), self.open, 240., Ease::InOut);
        let size = at(SIZE, window);
        let id = window.text_system().resolve_font(&font(l.mono.clone()));
        let cell = window
            .text_system()
            .advance(id, size, 'M')
            .map_or(size * 0.6, |a| a.width);
        let high = (size * 1.35).ceil();
        let one = f32::from(at(1., window));
        let wide = f32::from(self.wide.get()) / one;
        if wide > 0. {
            let cols = ((self.wide.get() - at(20., window)) / cell).floor() as u64;
            let cols = cols.clamp(20, 200);
            if cols != self.cols {
                self.cols = cols;
                self.fits(cx)
            }
        }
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
        let focused = self.glass.is_focused(window);
        let view = self.view.clone();
        let cursor = view
            .as_ref()
            .and_then(|v| v.cursor.clone())
            .filter(|_| self.anchor.is_none() && !self.ended);
        let rows = match &self.live {
            Some(t) if t.bottom > t.first => t.rows,
            _ => {
                let lines = view.as_ref().map_or(0, |v| v.lines.len()) as u64;
                let below = cursor.as_ref().and_then(|c| c.first()).map_or(0, |r| r + 1);
                lines.max(below).max(6)
            }
        };
        let tall = high * rows as f32 + at(20., window);
        let hint = match () {
            _ if !self.open || self.ended => "",
            _ if self.anchor.is_some() => {
                "history · shift + page up / down · shift + end to type again"
            }
            _ if focused && cfg!(target_os = "macos") => {
                "keys go to the command · shift + esc leaves · cmd + v pastes"
            }
            _ if focused => "keys go to the command · shift + esc leaves · ctrl + shift + v pastes",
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
                    div()
                        .id("glass")
                        .key_context("Terminal")
                        .track_focus(&self.glass)
                        .role(Role::Terminal)
                        .aria_label("terminal of this command")
                        .w_full()
                        .h((tall * reveal).round())
                        .opacity(reveal)
                        .overflow_hidden()
                        .rounded(u(l.round(14.)))
                        .bg(l.control)
                        .border(px(1.5))
                        .border_color(if focused {
                            l.accent
                        } else {
                            transparent_black()
                        })
                        .cursor(CursorStyle::IBeam)
                        .on_key_down(cx.listener(Self::key))
                        .on_click(cx.listener(|t, _, w, cx| {
                            window_focus(&t.glass, w, cx);
                            cx.notify()
                        }))
                        .on_scroll(cx.listener(move |t, e, _, cx| t.wheel(e, high, cx)))
                        .child(
                            div()
                                .relative()
                                .m(u(8.5))
                                .text_size(size)
                                .line_height(high)
                                .whitespace_nowrap()
                                .children(
                                    view.iter()
                                        .flat_map(|v| &v.lines)
                                        .map(|line| self.row(line, high, &l)),
                                )
                                .when_some(cursor, |d, c| {
                                    let (y, x) = (
                                        c.first().copied().unwrap_or(0),
                                        c.get(1).copied().unwrap_or(0),
                                    );
                                    d.child(
                                        div()
                                            .absolute()
                                            .left(cell * x as f32)
                                            .top(high * y as f32)
                                            .w(cell)
                                            .h(high)
                                            .bg(l.accent.alpha(if focused { 0.55 } else { 0.2 })),
                                    )
                                }),
                        ),
                )
            })
            .when(!hint.is_empty(), |d| d.child(quiet(hint, &l)))
            .when(!self.held.is_empty(), |d| {
                let n = self.held.lines().count();
                d.child(
                    row()
                        .gap(u(6.))
                        .child(
                            btn("t-paste")
                                .selected(true)
                                .text(format!("paste {n} lines"))
                                .on_click(cx.listener(|t, _, w, cx| {
                                    let held = std::mem::take(&mut t.held);
                                    t.put(held, cx);
                                    window_focus(&t.glass, w, cx);
                                    cx.notify()
                                })),
                        )
                        .child(btn("t-no").text("no").on_click(cx.listener(|t, _, w, cx| {
                            t.held.clear();
                            window_focus(&t.glass, w, cx);
                            cx.notify()
                        }))),
                )
            })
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
        let mut k = Keystroke::parse(k).unwrap();
        if k.key.chars().count() == 1 && !k.modifiers.control {
            k.key_char = Some(k.key.clone())
        }
        bytes(&k)
    }
    #[test]
    fn keys_are_what_a_program_expects() {
        assert_eq!(key("ctrl-c").unwrap(), "\x03");
        assert_eq!(key("enter").unwrap(), "\r");
        assert_eq!(key("shift-tab").unwrap(), "\x1b[Z");
        assert_eq!(key("alt-b").unwrap(), "\x1bb");
        assert_eq!(key("ы").unwrap(), "ы");
        assert_eq!(key("f5"), None);
    }
    #[test]
    fn a_text_that_would_run_is_asked_about() {
        assert!(acts("ls\n") && acts("\x03") && !acts("ls -la"));
    }
}
