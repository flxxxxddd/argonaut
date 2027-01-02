//! A text to write in. It grows with what is written up to a limit; with `line` it is a field of one line
use std::time::Duration;
use std::{ops::Range, rc::Rc};

use gpui::prelude::*;
use gpui::*;
use unicode_segmentation::UnicodeSegmentation;

use crate::kit::{at, u};
use crate::look::Look;

#[derive(Clone, Debug, PartialEq)]
pub enum AreaEvent {
    Changed,
    /// enter without shift
    Submit,
    Escape,
    /// tab goes on to the next thing, shift and tab back
    Turn(i32),
    /// what is in the clipboard is wanted; only when it `asks`
    Paste,
    Focus,
    Blur,
}

struct Row {
    at: usize,
    line: WrappedLine,
    top: Pixels,
}

pub struct Area {
    pub focus: FocusHandle,
    text: String,
    hint: SharedString,
    sel: Range<usize>,
    back: bool,
    marked: Option<Range<usize>>,
    goal: Option<Pixels>,
    rows: Vec<Row>,
    high: Pixels,
    bounds: Option<Bounds<Pixels>>,
    undo: Vec<(String, Range<usize>)>,
    redo: Vec<(String, Range<usize>)>,
    typed: bool,
    drag: bool,
    blink: bool,
    show: bool,
    most: f32,
    size: f32,
    line: bool,
    secret: bool,
    mono: bool,
    asks: bool,
    /// enter begins a new line, and is the end only with the key of the shortcuts
    long: bool,
    /// parts of the text that stand out
    marks: Option<Marks>,
    /// and those that are to be filled
    blanks: Option<Marks>,
    scroll: ScrollHandle,
    _beat: Task<()>,
    _subs: Vec<Subscription>,
}
pub type Marks = Rc<dyn Fn(&str) -> Vec<Range<usize>>>;
impl EventEmitter<AreaEvent> for Area {}

const DOT: char = '•';

impl Area {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Area {
        let focus = cx.focus_handle().tab_stop(true);
        let subs = vec![
            cx.on_blur(&focus, window, |s, _, cx| {
                s.drag = false;
                cx.emit(AreaEvent::Blur);
                cx.notify()
            }),
            cx.on_focus(&focus, window, |s, _, cx| {
                s.blink = true;
                cx.emit(AreaEvent::Focus);
                cx.notify()
            }),
        ];
        let beat = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(560))
                    .await;
                let gone = this.update_in(cx, |s, w, cx| {
                    if s.focus.is_focused(w) && w.is_window_active() {
                        s.blink = !s.blink;
                        cx.notify()
                    }
                });
                if gone.is_err() {
                    break;
                }
            }
        });
        Area {
            focus,
            text: String::new(),
            hint: "".into(),
            sel: 0..0,
            back: false,
            marked: None,
            goal: None,
            rows: vec![],
            high: px(20.),
            bounds: None,
            undo: vec![],
            redo: vec![],
            typed: false,
            drag: false,
            blink: true,
            show: false,
            most: 170.,
            size: 14.,
            line: false,
            secret: false,
            mono: false,
            asks: false,
            long: false,
            marks: None,
            blanks: None,
            scroll: ScrollHandle::new(),
            _beat: beat,
            _subs: subs,
        }
    }
    /// a field of one line
    pub fn line(mut self) -> Self {
        self.line = true;
        self
    }
    /// what is written is not shown
    pub fn secret(mut self) -> Self {
        (self.line, self.secret) = (true, true);
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn size(mut self, n: f32) -> Self {
        self.size = n;
        self
    }
    /// it takes more than text: it asks for the clipboard instead of pasting
    pub fn asks(mut self) -> Self {
        self.asks = true;
        self
    }
    /// It is for a text of several lines: enter begins a new one.
    pub fn long(mut self) -> Self {
        self.long = true;
        self
    }
    /// What it finds in the text gets the colour of the accent.
    pub fn marks(mut self, f: impl Fn(&str) -> Vec<Range<usize>> + 'static) -> Self {
        self.marks = Some(Rc::new(f));
        self
    }
    /// What it finds stands there like a place to be filled.
    pub fn blanks(mut self, f: impl Fn(&str) -> Vec<Range<usize>> + 'static) -> Self {
        self.blanks = Some(Rc::new(f));
        self
    }
    pub fn hinted(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = hint.into();
        self
    }
    pub fn with(mut self, text: &str) -> Self {
        self.text = text.into();
        self.sel = text.len()..text.len();
        self
    }

    pub fn text(&self) -> &str {
        &self.text
    }
    /// It is written as in a terminal from now on.
    pub fn types(&mut self, mono: bool) {
        self.mono = mono
    }
    pub fn hint(&mut self, hint: impl Into<SharedString>) {
        self.hint = hint.into()
    }
    /// how large the letters are
    pub fn sized(&mut self, n: f32) {
        self.size = n
    }
    /// how tall it may get
    pub fn most(&mut self, n: f32) {
        self.most = n
    }
    /// another text; one writes on at its end
    pub fn set(&mut self, t: &str, cx: &mut Context<Self>) {
        if t == self.text {
            return;
        }
        self.text = t.into();
        self.sel = t.len()..t.len();
        (self.back, self.marked, self.show, self.typed) = (false, None, true, false);
        self.undo.clear();
        self.redo.clear();
        cx.notify()
    }
    /// all of it is picked, to be written over
    pub fn pick_all(&mut self, cx: &mut Context<Self>) {
        self.sel = 0..self.text.len();
        self.back = false;
        cx.notify()
    }
    /// A part of it is picked, and what is written takes its place.
    pub fn pick(&mut self, r: Range<usize>, cx: &mut Context<Self>) {
        if self.text.get(r.clone()).is_some() {
            self.go(r.start, false, cx);
            self.go(r.end, true, cx)
        }
    }
    /// over what is picked, or where one writes
    pub fn insert(&mut self, t: &str, cx: &mut Context<Self>) {
        self.put(self.sel.clone(), t, cx)
    }
    /// A part of it becomes something else, and one writes on behind it.
    pub fn swap(&mut self, r: Range<usize>, t: &str, cx: &mut Context<Self>) {
        if self.text.get(r.clone()).is_some() {
            self.put(r, t, cx)
        }
    }
    /// words that were said: with a space before them when there is none
    pub fn append(&mut self, t: &str, cx: &mut Context<Self>) {
        let at = self.cursor();
        let gap = self.text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        self.put(
            self.sel.clone(),
            &format!("{}{t}", if gap { " " } else { "" }),
            cx,
        )
    }
    /// where what is picked begins and ends
    pub fn span(&self) -> Range<usize> {
        self.sel.clone()
    }
    pub fn picked(&self) -> &str {
        &self.text[self.sel.clone()]
    }
    /// letters that are still being put together
    pub fn composes(&self) -> bool {
        self.marked.is_some()
    }
    pub fn focused(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }
    /// one writes in the first line of what is seen
    pub fn on_first(&self) -> bool {
        self.place(self.cursor()).is_none_or(|p| p.y < px(2.))
    }
    pub fn cursor(&self) -> usize {
        if self.back {
            self.sel.start
        } else {
            self.sel.end
        }
    }
    pub fn end(&mut self, cx: &mut Context<Self>) {
        self.go(self.text.len(), false, cx)
    }

    // ── what is shown is not what is written when it is a secret ──
    fn shown(&self) -> String {
        if self.secret {
            DOT.to_string().repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }
    fn to_shown(&self, i: usize) -> usize {
        if self.secret {
            self.text[..i].chars().count() * DOT.len_utf8()
        } else {
            i
        }
    }
    fn held_at(&self, i: usize) -> usize {
        if self.secret {
            let n = i / DOT.len_utf8();
            self.text
                .char_indices()
                .nth(n)
                .map_or(self.text.len(), |c| c.0)
        } else {
            i
        }
    }

    fn go(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        (self.blink, self.show, self.typed) = (true, true, false);
        if select {
            // there is one thing that is marked, and it is the last one
            crate::words::unselect(cx);
            let a = if self.back {
                self.sel.end
            } else {
                self.sel.start
            };
            self.back = to < a;
            self.sel = to.min(a)..to.max(a)
        } else {
            self.sel = to..to;
            self.back = false
        }
        cx.notify();
    }
    fn prev(&self, i: usize) -> usize {
        self.text[..i]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |g| g.0)
    }
    fn next(&self, i: usize) -> usize {
        self.text[i..]
            .graphemes(true)
            .next()
            .map_or(i, |g| i + g.len())
    }
    fn word_prev(&self, i: usize) -> usize {
        self.text[..i]
            .split_word_bound_indices()
            .rev()
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(0, |x| x.0)
    }
    fn word_next(&self, i: usize) -> usize {
        self.text[i..]
            .split_word_bound_indices()
            .find(|(_, w)| w.chars().any(char::is_alphanumeric))
            .map_or(self.text.len(), |(k, w)| i + k + w.len())
    }
    fn whole(&self, i: usize) -> Range<usize> {
        self.text[..i].rfind('\n').map_or(0, |a| a + 1)
            ..self.text[i..].find('\n').map_or(self.text.len(), |z| i + z)
    }

    fn put(&mut self, r: Range<usize>, t: &str, cx: &mut Context<Self>) {
        let flat;
        let t = if self.line && t.contains(['\n', '\r']) {
            flat = t.split_whitespace().collect::<Vec<_>>().join(" ");
            &flat
        } else {
            t
        };
        // letters one after another are taken back together
        let small = r.is_empty() && t.chars().count() == 1 && t != "\n" && t != " ";
        if !(small && self.typed) {
            self.undo.push((self.text.clone(), self.sel.clone()));
            if self.undo.len() > 300 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.text.replace_range(r.clone(), t);
        let to = r.start + t.len();
        self.sel = to..to;
        (self.back, self.marked, self.blink, self.show, self.goal) =
            (false, None, true, true, None);
        self.typed = small;
        cx.emit(AreaEvent::Changed);
        cx.notify();
    }
    fn again(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (from, to) = if forward {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some((text, sel)) = from.pop() else {
            return;
        };
        to.push((
            std::mem::replace(&mut self.text, text),
            std::mem::replace(&mut self.sel, sel),
        ));
        (self.typed, self.show, self.back, self.marked) = (false, true, false, None);
        cx.emit(AreaEvent::Changed);
        cx.notify()
    }

    /// where a byte of the text stands
    fn place(&self, i: usize) -> Option<Point<Pixels>> {
        let i = self.to_shown(i);
        let n = self.rows.partition_point(|r| r.at <= i);
        let r = self.rows.get(n.checked_sub(1)?)?;
        let p = r
            .line
            .position_for_index((i - r.at).min(r.line.len()), self.high)?;
        Some(point(p.x, p.y + r.top))
    }
    /// the byte under a point of the text
    fn byte(&self, p: Point<Pixels>) -> usize {
        let Some(r) = self
            .rows
            .iter()
            .rev()
            .find(|r| r.top <= p.y)
            .or(self.rows.first())
        else {
            return 0;
        };
        let y = (p.y - r.top)
            .max(px(0.))
            .min(r.line.size(self.high).height - px(1.));
        let i = r.at
            + r.line
                .closest_index_for_position(point(p.x.max(px(0.)), y), self.high)
                .unwrap_or_else(|e| e)
                .min(r.line.len());
        self.held_at(i)
    }
    fn under(&self, p: Point<Pixels>) -> usize {
        self.bounds.map_or(0, |b| self.byte(p - b.origin))
    }

    fn walk(&mut self, down: bool, select: bool, cx: &mut Context<Self>) {
        let Some(p) = self.place(self.cursor()) else {
            return;
        };
        let x = self.goal.unwrap_or(p.x);
        let end = self
            .rows
            .last()
            .map_or(px(0.), |r| r.top + r.line.size(self.high).height);
        let to = if down {
            let y = p.y + self.high + px(2.);
            if y >= end {
                self.text.len()
            } else {
                self.byte(point(x, y))
            }
        } else if p.y < px(2.) {
            0
        } else {
            self.byte(point(x, p.y - px(4.)))
        };
        self.go(to, select, cx);
        self.goal = Some(x);
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        // the letters that are put together have the keys
        if self.marked.is_some() {
            return;
        }
        let m = e.keystroke.modifiers;
        let mac = cfg!(target_os = "macos");
        // the key of the shortcuts, the key of whole words, and the one that goes to the ends of a line
        let (main, word, shift) = (
            m.secondary(cx),
            if mac { m.alt } else { m.control },
            m.shift,
        );
        let ends = mac && m.platform;
        let c = self.cursor();
        let k = e.keystroke.key.as_str();
        if !matches!(k, "up" | "down") {
            self.goal = None
        }
        match k {
            "enter" if !self.line && (shift || self.long && !main) => {
                self.put(self.sel.clone(), "\n", cx)
            }
            "enter" => cx.emit(AreaEvent::Submit),
            "escape" => cx.emit(AreaEvent::Escape),
            "tab" => cx.emit(AreaEvent::Turn(if shift { -1 } else { 1 })),
            "up" if ends => self.go(0, shift, cx),
            "down" if ends => self.go(self.text.len(), shift, cx),
            "up" => self.walk(false, shift, cx),
            "down" => self.walk(true, shift, cx),
            "left" => {
                let to = if ends {
                    self.whole(c).start
                } else if word {
                    self.word_prev(c)
                } else if !shift && !self.sel.is_empty() {
                    self.sel.start
                } else {
                    self.prev(c)
                };
                self.go(to, shift, cx)
            }
            "right" => {
                let to = if ends {
                    self.whole(c).end
                } else if word {
                    self.word_next(c)
                } else if !shift && !self.sel.is_empty() {
                    self.sel.end
                } else {
                    self.next(c)
                };
                self.go(to, shift, cx)
            }
            "home" => {
                let to = if main { 0 } else { self.whole(c).start };
                self.go(to, shift, cx)
            }
            "end" => {
                let to = if main {
                    self.text.len()
                } else {
                    self.whole(c).end
                };
                self.go(to, shift, cx)
            }
            "backspace" | "delete" => {
                let r = if !self.sel.is_empty() {
                    self.sel.clone()
                } else {
                    match (k == "backspace", ends, word) {
                        (true, true, _) => self.whole(c).start..c,
                        (true, _, true) => self.word_prev(c)..c,
                        (true, ..) => self.prev(c)..c,
                        (false, true, _) => c..self.whole(c).end,
                        (false, _, true) => c..self.word_next(c),
                        (false, ..) => c..self.next(c),
                    }
                };
                if !r.is_empty() {
                    self.put(r, "", cx)
                }
            }
            "c" | "insert" if crate::words::copies(e, cx) => {}
            "a" if main => {
                crate::words::unselect(cx);
                (self.sel, self.back) = (0..self.text.len(), false);
                cx.notify()
            }
            "c" | "x" if main => {
                // nothing is picked here: it may be somewhere in the page
                if self.sel.is_empty() {
                    return;
                }
                if !self.secret {
                    cx.write_to_clipboard(ClipboardItem::new_string(self.picked().into()));
                    if k == "x" {
                        self.put(self.sel.clone(), "", cx)
                    }
                }
            }
            // as it was before there was a ctrl+V
            "insert" if shift && self.asks => cx.emit(AreaEvent::Paste),
            "insert" if shift => self.paste(cx),
            "insert" if main && !self.sel.is_empty() && !self.secret => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.picked().into()))
            }
            "v" if main && self.asks => cx.emit(AreaEvent::Paste),
            "v" if main => self.paste(cx),
            "z" if main => self.again(shift, cx),
            "y" if main => self.again(true, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
    /// The mouse lets go of it: what is marked now is there for the middle button.
    fn picks(&mut self, _cx: &mut Context<Self>) {
        let drew = std::mem::take(&mut self.drag);
        #[cfg(target_os = "linux")]
        if drew && !self.sel.is_empty() && !self.secret {
            _cx.write_to_primary(ClipboardItem::new_string(self.picked().into()))
        }
        let _ = drew;
    }
    /// the text of the clipboard
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.put(self.sel.clone(), &t.replace("\r\n", "\n"), cx)
        }
    }

    fn to16(&self, i: usize) -> usize {
        self.text[..i].encode_utf16().count()
    }
    fn from16(&self, n: usize) -> usize {
        let mut k = 0;
        for (i, c) in self.text.char_indices() {
            if k >= n {
                return i;
            }
            k += c.len_utf16()
        }
        self.text.len()
    }
    fn target(&self, r: Option<Range<usize>>) -> Range<usize> {
        r.map(|r| self.from16(r.start)..self.from16(r.end))
            .or(self.marked.clone())
            .unwrap_or(self.sel.clone())
    }
}

impl Focusable for Area {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EntityInputHandler for Area {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        a: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = self.from16(r.start)..self.from16(r.end);
        a.replace(self.to16(r.start)..self.to16(r.end));
        Some(self.text[r].into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.to16(self.sel.start)..self.to16(self.sel.end),
            reversed: self.back,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked
            .as_ref()
            .map(|r| self.to16(r.start)..self.to16(r.end))
    }
    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        t: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.target(r);
        self.put(r, t, cx)
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        t: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let r = self.target(r);
        let a = r.start;
        self.put(r, t, cx);
        self.marked = (!t.is_empty()).then(|| a..a + t.len());
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let p = self.place(self.from16(r.start))?;
        Some(Bounds::new(b.origin + p, size(px(2.), self.high)))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to16(self.under(p)))
    }
}

struct Body(Entity<Area>);

impl Body {
    /// the lines as they are drawn, and how tall one is
    fn shape(&self, wide: Option<Pixels>, w: &mut Window, cx: &App) -> (Vec<Row>, Pixels) {
        let s = self.0.read(cx);
        let l = cx.global::<Look>();
        let (text, font_size) = (s.shown(), at(s.size, w));
        let high = (font_size * 1.4).round();
        let mut font = w.text_style().font();
        font.weight = FontWeight::SEMIBOLD;
        if s.mono {
            font = gpui::font(l.mono.clone())
        }
        let found = |f: &Option<Marks>| match f.as_ref().filter(|_| !s.secret && !s.mono) {
            Some(f) => f(&text),
            None => vec![],
        };
        let (marks, blanks) = (found(&s.marks), found(&s.blanks));
        let (mut rows, mut from, mut top) = (vec![], 0, px(0.));
        for line in text.split('\n') {
            // what is being put together has a line under it
            let marked = s.marked.as_ref().and_then(|m| {
                let (a, z) = (m.start.max(from), m.end.min(from + line.len()));
                (a < z && !s.secret).then(|| a - from..z - from)
            });
            // the text is cut where something begins or ends
            let here = |r: &Range<usize>| {
                let (a, z) = (r.start.max(from), r.end.min(from + line.len()));
                (a < z).then(|| a - from..z - from)
            };
            let marks: Vec<_> = marks.iter().filter_map(here).collect();
            let blanks: Vec<_> = blanks.iter().filter_map(here).collect();
            let mut cuts = vec![0, line.len()];
            cuts.extend(
                marks
                    .iter()
                    .chain(&blanks)
                    .chain(&marked)
                    .flat_map(|r| [r.start, r.end]),
            );
            cuts.sort_unstable();
            cuts.dedup();
            let runs = cuts.windows(2).map(|w| {
                let within = |r: &Range<usize>| r.start <= w[0] && w[1] <= r.end;
                TextRun {
                    len: w[1] - w[0],
                    font: font.clone(),
                    color: if marks.iter().chain(&blanks).any(within) {
                        l.accent
                    } else {
                        l.fg
                    },
                    background_color: blanks.iter().any(within).then(|| l.accent.alpha(0.16)),
                    underline: marked.as_ref().is_some_and(within).then(|| UnderlineStyle {
                        color: Some(l.accent),
                        thickness: px(1.),
                        wavy: false,
                    }),
                    strikethrough: None,
                }
            });
            let runs: Vec<_> = runs.collect();
            if let Ok(x) =
                w.text_system()
                    .shape_text(line.to_string().into(), font_size, &runs, wide, None)
                && let Some(done) = x.into_iter().next()
            {
                let tall = done.size(high).height;
                rows.push(Row {
                    at: from,
                    line: done,
                    top,
                });
                top += tall;
            }
            from += line.len() + 1;
        }
        (rows, high)
    }
}

impl Element for Body {
    type RequestLayoutState = ();
    type PrepaintState = Vec<Row>;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let s = self.0.clone();
        let line = s.read(cx).line;
        let mut st = Style::default();
        st.size.width = relative(1.).into();
        if line {
            // as long as it has to be: it is the field that scrolls
            st.size.width = Length::Auto;
            st.min_size.width = relative(1.).into();
            st.flex_shrink = 0.;
        }
        (
            w.request_measured_layout(st, move |known, room, w, cx| {
                let wide = known.width.unwrap_or(match room.width {
                    AvailableSpace::Definite(x) => x,
                    _ => px(600.),
                });
                let (rows, high) = Body(s.clone()).shape((!line).then_some(wide), w, cx);
                let long = rows
                    .iter()
                    .map(|r| r.line.size(high).width)
                    .fold(px(0.), Pixels::max);
                let tall = rows
                    .last()
                    .map_or(high, |r| r.top + r.line.size(high).height);
                size(if line { long + px(3.) } else { wide }, tall)
            }),
            (),
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) -> Vec<Row> {
        let line = self.0.read(cx).line;
        let (rows, high) = self.shape((!line).then_some(b.size.width), w, cx);
        self.0.update(cx, |s, _| s.high = high);
        rows
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        b: Bounds<Pixels>,
        _: &mut (),
        rows: &mut Vec<Row>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let l = cx.global::<Look>().clone();
        let f = self.0.read(cx).focus.clone();
        w.handle_input(&f, ElementInputHandler::new(b, self.0.clone()), cx);
        let rows = std::mem::take(rows);
        self.0.update(cx, |s, _| {
            s.rows = rows;
            s.bounds = Some(b)
        });
        let s = self.0.read(cx);
        let (mask, high) = (w.content_mask().bounds, s.high);
        let on = f.is_focused(w);
        let mut quads = vec![];
        if !s.sel.is_empty() {
            let sel = s.to_shown(s.sel.start)..s.to_shown(s.sel.end);
            for r in &s.rows {
                let end = r.at + r.line.len();
                let (a, z) = (sel.start.max(r.at), sel.end.min(end));
                if a > z || sel.end <= r.at || sel.start > end {
                    continue;
                }
                let (Some(p), Some(q)) = (
                    r.line.position_for_index(a - r.at, high),
                    r.line.position_for_index(z - r.at, high),
                ) else {
                    continue;
                };
                let mut y = p.y;
                while y <= q.y {
                    let x0 = if y == p.y { p.x } else { px(0.) };
                    let x1 = if y == q.y {
                        q.x.max(x0 + px(5.))
                    } else {
                        b.size.width
                    };
                    quads.push(
                        fill(
                            Bounds::from_corners(
                                b.origin + point(x0, y + r.top),
                                b.origin + point(x1, y + r.top + high),
                            ),
                            l.accent.alpha(if on { 0.32 } else { 0.16 }),
                        )
                        .corner_radii(px(3.)),
                    );
                    y += high
                }
            }
        }
        let caret = (on && s.sel.is_empty() && s.blink && w.is_window_active())
            .then(|| s.place(s.cursor()))
            .flatten()
            .map(|p| {
                fill(
                    Bounds::new(
                        b.origin + p + point(px(0.), high * 0.1),
                        size(px(1.75), high * 0.8),
                    ),
                    l.accent,
                )
                .corner_radii(px(1.))
            });
        for q in quads {
            w.paint_quad(q)
        }
        // lines can't be copied: they are lent out while they are painted
        let rows = self.0.update(cx, |s, _| std::mem::take(&mut s.rows));
        for r in rows.iter().filter(|r| {
            b.origin.y + r.top < mask.bottom()
                && b.origin.y + r.top + r.line.size(high).height > mask.top()
        }) {
            r.line
                .paint(
                    b.origin + point(px(0.), r.top),
                    high,
                    TextAlign::Left,
                    None,
                    w,
                    cx,
                )
                .ok();
        }
        self.0.update(cx, |s, _| s.rows = rows);
        if let Some(c) = caret {
            w.paint_quad(c)
        }
        // the place of writing stays in sight
        self.0.update(cx, |s, cx| {
            if !std::mem::take(&mut s.show) {
                return;
            }
            let Some(p) = s.place(s.cursor()) else { return };
            let (o, seen) = (s.scroll.offset(), s.scroll.bounds());
            let (x, y) = (b.origin.x + p.x, b.origin.y + p.y);
            let dy = if y < seen.top() + px(4.) {
                seen.top() + px(4.) - y
            } else if y + high > seen.bottom() - px(4.) {
                seen.bottom() - px(4.) - y - high
            } else {
                px(0.)
            };
            let dx = if !s.line {
                px(0.)
            } else if x < seen.left() {
                seen.left() - x
            } else if x > seen.right() - px(3.) {
                seen.right() - px(3.) - x
            } else {
                px(0.)
            };
            if dx != px(0.) || dy != px(0.) {
                s.scroll
                    .set_offset(point((o.x + dx).min(px(0.)), (o.y + dy).min(px(0.))));
                cx.notify()
            }
        });
    }
}

impl Render for Area {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = cx.global::<Look>();
        let (muted, font_size) = (l.muted, self.size);
        let hint = self.text.is_empty().then(|| self.hint.clone());
        let high = (at(font_size, window) * 1.4).round();
        div()
            .id("area")
            .w_full()
            .relative()
            .when(!self.line, |d| {
                d.max_h(u(self.most)).py(u(4.)).overflow_y_scroll()
            })
            .when(self.line, |d| d.flex().overflow_x_scroll())
            .track_scroll(&self.scroll)
            .track_focus(&self.focus)
            .role(Role::TextInput)
            .aria_label(self.hint.clone())
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus, cx);
                    crate::words::unselect(cx);
                    let i = s.under(e.position);
                    s.goal = None;
                    match e.click_count {
                        1 => {
                            s.drag = true;
                            s.go(i, e.modifiers.shift, cx)
                        }
                        2 if !s.secret => {
                            let z = s.word_next(i);
                            let a = s.word_prev(z);
                            s.sel = a.min(i)..z.max(i);
                            s.back = false;
                            cx.notify()
                        }
                        _ => {
                            s.sel = s.whole(i);
                            s.back = false;
                            cx.notify()
                        }
                    }
                }),
            )
            .map(|d| middle(d, cx))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.drag {
                    if e.pressed_button.is_none() {
                        s.drag = false
                    } else {
                        let i = s.under(e.position);
                        s.go(i, true, cx)
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, cx| s.picks(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _, _, cx| s.picks(cx)))
            .child(Body(cx.entity()))
            .when_some(hint, |d, hint| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(if self.line { u(0.) } else { u(4.) })
                        .w_full()
                        .h(high)
                        .line_height(high)
                        .text_size(u(font_size))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(hint),
                )
            })
    }
}

/// The middle button puts in what was marked last, wherever that is.
#[cfg(target_os = "linux")]
fn middle(d: Stateful<Div>, cx: &mut Context<Area>) -> Stateful<Div> {
    d.on_mouse_down(
        MouseButton::Middle,
        cx.listener(|s, e: &MouseDownEvent, w, cx| {
            let Some(t) = cx.read_from_primary().and_then(|c| c.text()) else {
                return;
            };
            w.focus(&s.focus, cx);
            let i = s.under(e.position);
            s.put(i..i, &t.replace("\r\n", "\n"), cx)
        }),
    )
}
#[cfg(not(target_os = "linux"))]
fn middle(d: Stateful<Div>, _: &mut Context<Area>) -> Stateful<Div> {
    d
}

/// a field of one line in its frame
pub fn field(area: &Entity<Area>, icon: &str, window: &Window, cx: &App) -> Div {
    let l = cx.global::<Look>();
    let on = area.read(cx).focused(window);
    let focus = area.read(cx).focus.clone();
    div()
        .h(u(44.))
        .w_full()
        .min_w_0()
        .px(u(15.))
        .gap(u(12.))
        .rounded(u(15.))
        .bg(l.field)
        .border_1()
        .border_color(if on { l.accent } else { l.outline.alpha(0.6) })
        .flex()
        .items_center()
        .cursor(CursorStyle::IBeam)
        .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
        .when(!icon.is_empty(), |d| {
            d.child(crate::icon(icon, 19., l.muted))
        })
        .child(div().flex_1().min_w_0().child(area.clone()))
}
