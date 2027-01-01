//! What the model has to know from the user. An answer here is never a permission.
use std::{
    cell::RefCell, collections::BTreeMap, collections::HashMap, rc::Rc, sync::Arc, time::Instant,
};

use argonaut_client::{
    protocol::{Choice, Given, Part, Question, Questions, ReplyDraft, Text},
    words::one_line,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    look::tint,
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::card::Card;
use crate::hands::Hands;

pub struct Ask {
    to: Hands,
    part: Arc<Part>,
    asked: Vec<Question>,
    why: Text,
    keys: FocusHandle,
    /// something else than the choices
    other: Entity<Area>,
    open: bool,
    sent: bool,
    cursor: usize,
    page: usize,
    /// when this page was turned to, and from which side
    turned: (Instant, f32),
    roll: Roll,
    places: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    pub most: f32,
    pub wide: f32,
    _hears: Subscription,
}

fn many(q: &Question) -> bool {
    &*q.kind == "multiple"
}
fn words(q: &Question) -> bool {
    &*q.kind == "text"
}
fn writes(q: &Question) -> bool {
    words(q) || q.allow_other
}
/// Enough is said for it, and not too much.
fn filled(q: &Question, a: Option<&Given>) -> bool {
    let n = a.map_or(0, |a| {
        a.selected.len() + !a.other.trim().is_empty() as usize
    }) as u64;
    match n {
        0 => !q.required,
        _ if words(q) => true,
        _ => n >= q.min.unwrap_or(0) && n <= q.max.unwrap_or(if many(q) { u64::MAX } else { 1 }),
    }
}
fn told(q: &Question, a: Option<&Given>) -> String {
    let Some(a) = a else { return String::new() };
    let mut out: Vec<&str> = q
        .options
        .iter()
        .filter(|o| a.selected.contains(&o.id))
        .map(|o| &*o.label)
        .collect();
    let other = a.other.trim();
    if !other.is_empty() {
        out.push(other)
    }
    out.join(", ")
}
/// How many may be chosen, in words.
fn bounds(q: &Question) -> String {
    if !many(q) {
        return String::new();
    }
    let max = q.max.unwrap_or(q.options.len() as u64);
    match q.min.unwrap_or(0) {
        min if min == max => format!("Choose {max}."),
        0 => format!("Choose up to {max}."),
        min => format!("Choose {min} to {max}."),
    }
}

/// Which of the choices somebody means: by its number, or by its words.
fn meant(said: &str, options: &[Choice]) -> Option<usize> {
    const NUMBERS: [&[&str]; 6] = [
        &[
            "1",
            "one",
            "first",
            "один",
            "первый",
            "первая",
            "первое",
            "первую",
        ],
        &[
            "2",
            "two",
            "second",
            "два",
            "второй",
            "вторая",
            "второе",
            "вторую",
        ],
        &[
            "3",
            "three",
            "third",
            "три",
            "третий",
            "третья",
            "третье",
            "третью",
        ],
        &[
            "4",
            "four",
            "fourth",
            "четыре",
            "четвертый",
            "четвертая",
            "четвертое",
            "четвертую",
        ],
        &[
            "5",
            "five",
            "fifth",
            "пять",
            "пятый",
            "пятая",
            "пятое",
            "пятую",
        ],
        &[
            "6",
            "six",
            "sixth",
            "шесть",
            "шестой",
            "шестая",
            "шестое",
            "шестую",
        ],
    ];
    const LITTLE: [&str; 12] = [
        "the",
        "option",
        "number",
        "a",
        "вариант",
        "номер",
        "давай",
        "пусть",
        "будет",
        "ну",
        "let's",
        "please",
    ];
    let bare = |t: &str| {
        let t = t.to_lowercase().replace('ё', "е");
        let words = t.split(|c: char| !c.is_alphanumeric() && c != '\'');
        words
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let words = bare(said);
    let labels: Vec<_> = options.iter().map(|o| bare(&o.label)).collect();
    // all the words of one of them, and not of another one that is longer
    let whole = labels
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.is_empty() && words.windows(l.len()).any(|w| w == **l))
        .max_by_key(|(_, l)| l.len())
        .map(|(i, _)| i);
    if whole.is_some() {
        return whole;
    }
    let mut rest: Vec<_> = words.iter().filter(|w| !LITTLE.contains(&&***w)).collect();
    // the third one
    if rest.len() > 1 {
        rest.retain(|w| *w != "one")
    }
    let [one] = rest[..] else {
        return None;
    };
    let number = NUMBERS.iter().position(|n| n.contains(&&**one));
    number.filter(|i| *i < options.len()).or_else(|| {
        let mut has = labels.iter().enumerate().filter(|(_, l)| l.contains(one));
        // a word that only one of them has
        has.next().filter(|_| has.next().is_none()).map(|(i, _)| i)
    })
}

impl Ask {
    pub fn new(part: Arc<Part>, to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let other = cx.new(|cx| Area::new(window, cx).line());
        let hears = cx.subscribe_in(&other, window, |c, _, e, window, cx| match e {
            AreaEvent::Changed => {
                let text = c.other.read(cx).text().to_owned();
                c.wrote(&text, cx)
            }
            AreaEvent::Submit => c.next(window, cx),
            AreaEvent::Escape if c.q().is_some_and(words) => c.shut(window, cx),
            AreaEvent::Escape => window.focus(&c.keys, cx),
            AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
            AreaEvent::Turn(_) => window.focus_prev(cx),
            _ => cx.notify(),
        });
        let mut c = Self {
            to,
            part: part.clone(),
            asked: vec![],
            why: "".into(),
            keys: cx.focus_handle(),
            other,
            open: true,
            sent: false,
            cursor: 0,
            page: 0,
            turned: (motion::now(), 0.),
            roll: Roll::default(),
            places: Rc::default(),
            most: 420.,
            wide: 700.,
            _hears: hears,
        };
        c.read(part);
        c.page = c.saved(cx).at.min(c.asked.len());
        c.fill(cx);
        c
    }
    fn read(&mut self, part: Arc<Part>) {
        let all: Questions = part.read();
        self.asked = all.questions;
        self.why = all.why;
        self.part = part
    }
    /// The engine has said something: other questions, or that the answer was not taken.
    pub fn follow(&mut self, part: Arc<Part>, window: &mut Window, cx: &mut Context<Self>) {
        if part.args != self.part.args {
            self.read(part);
            self.sent = false;
            self.fill(cx)
        }
        if self.to.talk(cx).is_some_and(|t| !t.refused.is_empty()) {
            self.sent = false
        }
        let at = self.saved(cx).at.min(self.asked.len());
        if at != self.page {
            self.turn(at, window, cx)
        }
        cx.notify()
    }

    // ── what is chosen so far ──
    fn saved(&self, cx: &App) -> ReplyDraft {
        self.to
            .talk(cx)
            .and_then(|t| t.replies.get(&self.part.id).cloned())
            .unwrap_or_default()
    }
    /// All of it once more before it goes. A single question needs none of that.
    fn review(&self) -> bool {
        self.asked.len() > 1 && self.page == self.asked.len()
    }
    fn q(&self) -> Option<&Question> {
        self.asked.get(self.page).filter(|_| !self.review())
    }
    fn mine(&self, cx: &App) -> Given {
        self.q()
            .and_then(|q| self.saved(cx).rows.get(&*q.id).cloned())
            .unwrap_or_default()
    }
    fn store(&self, at: usize, rows: BTreeMap<String, Given>, cx: &mut Context<Self>) {
        let id = self.part.id.clone();
        self.to.act(cx, |t, d, now| {
            t.reply(&id, ReplyDraft { at, rows }, d, now)
        });
    }
    fn put(&self, given: Given, cx: &mut Context<Self>) {
        let Some(q) = self.q() else { return };
        let mut rows = self.saved(cx).rows;
        rows.insert(q.id.to_string(), given);
        self.store(self.page, rows, cx)
    }
    fn wrote(&mut self, text: &str, cx: &mut Context<Self>) {
        let mut mine = self.mine(cx);
        if text == &*mine.other {
            return;
        }
        mine.other = text.chars().take(4000).collect::<String>().into();
        // one answer is one: the words take the place of the choice
        if self.q().is_some_and(|q| &*q.kind == "single") && !text.trim().is_empty() {
            mine.selected.clear()
        }
        self.put(mine, cx);
        cx.notify()
    }
    fn pick(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.cursor = i;
        cx.notify();
        let Some(q) = self.q().cloned() else { return };
        let Some(o) = q.options.get(i) else {
            let focus = self.other.focus_handle(cx);
            return window.focus(&focus, cx);
        };
        let mut mine = self.mine(cx);
        let had = mine.selected.contains(&o.id);
        if !many(&q) {
            mine.selected = if had && !q.required {
                vec![]
            } else {
                vec![o.id.clone()]
            };
            mine.other = "".into();
            self.other.update(cx, |a, cx| a.set("", cx))
        } else if had {
            mine.selected.retain(|s| *s != o.id)
        } else {
            let n = mine.selected.len() + !mine.other.trim().is_empty() as usize;
            if n as u64 >= q.max.unwrap_or(u64::MAX) {
                return;
            }
            mine.selected.push(o.id.clone())
        }
        self.put(mine, cx)
    }

    // ── from one to the next ──
    fn fill(&mut self, cx: &mut Context<Self>) {
        let mine = self.mine(cx);
        self.cursor = self.q().map_or(0, |q| {
            let at = q.options.iter().position(|o| mine.selected.contains(&o.id));
            at.unwrap_or(0)
        });
        self.other.update(cx, |a, cx| a.set(&mine.other, cx));
        self.places.borrow_mut().clear();
        self.roll.to_top()
    }
    fn turn(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let way = if at < self.page { -1. } else { 1. };
        let inside = self.keys.contains_focused(window, cx);
        self.page = at;
        self.turned = (motion::now(), way);
        self.fill(cx);
        if inside {
            self.focus_in(window, cx)
        }
    }
    fn ready(&self, cx: &App) -> bool {
        let rows = self.saved(cx).rows;
        if self.review() {
            self.asked.iter().all(|q| filled(q, rows.get(&*q.id)))
        } else {
            self.q().is_some_and(|q| filled(q, rows.get(&*q.id)))
        }
    }
    fn go(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.saved(cx).rows;
        self.store(at, rows, cx);
        self.turn(at, window, cx);
        cx.notify()
    }
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) || self.sent {
            return;
        }
        if !self.review() && self.asked.len() > 1 {
            return self.go(self.page + 1, window, cx);
        }
        self.sent = true;
        let mut rows = self.saved(cx).rows;
        rows.retain(|id, _| self.asked.iter().any(|q| &*q.id == id));
        for q in &self.asked {
            rows.entry(q.id.to_string()).or_default();
        }
        let part = self.part.clone();
        self.to.act(cx, |t, d, _| t.answer(&part, rows, false, d));
        cx.notify()
    }
    fn skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sent || self.q().is_none_or(|q| q.required) {
            return;
        }
        self.other.update(cx, |a, cx| a.set("", cx));
        self.put(Given::default(), cx);
        self.next(window, cx)
    }
    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page > 0 {
            self.go(self.page - 1, window, cx)
        }
    }
    fn refuse(&mut self, cx: &mut Context<Self>) {
        self.sent = true;
        let part = self.part.clone();
        self.to
            .act(cx, |t, d, _| t.answer(&part, BTreeMap::new(), true, d));
        cx.notify()
    }

    // ── without hands ──
    /// The question that is open, as it is read aloud, and by which name it is known.
    pub fn aloud(&self) -> Option<(Text, Vec<String>)> {
        let q = self.q().filter(|_| !self.sent)?;
        let mut all = vec![one_line(&q.title)];
        let named = |(i, o): (usize, &Choice)| format!("{}. {}", i + 1, one_line(&o.label));
        all.extend(q.options.iter().enumerate().map(named));
        Some((q.id.clone(), all))
    }
    /// What was said to it. False when it fits nothing here.
    pub fn hear(&mut self, said: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(q) = self.q().cloned() else {
            return false;
        };
        match meant(said, &q.options) {
            Some(i) => {
                // the one that is chosen stays it
                if !self.mine(cx).selected.contains(&q.options[i].id) {
                    self.pick(i, window, cx)
                }
            }
            None if writes(&q) => {
                self.other.update(cx, |a, cx| a.set(said, cx));
                self.wrote(said, cx)
            }
            None => return false,
        }
        self.next(window, cx);
        // all of it was said, and nobody looks at it once more
        if self.review() {
            self.next(window, cx)
        }
        true
    }

    // ── the keyboard ──
    pub fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        let to = if self.q().is_some_and(words) {
            self.other.focus_handle(cx)
        } else {
            self.keys.clone()
        };
        window.focus(&to, cx);
        cx.notify()
    }
    fn shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
        let page = self.to.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| p.home(w, cx)).ok();
        })
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if !self.keys.is_focused(window) || m.control || m.alt || m.platform {
            return;
        }
        let n = self.q().map_or(0, |q| q.options.len() + writes(q) as usize);
        let digit = e.keystroke.key.parse::<usize>().ok();
        match &*e.keystroke.key {
            // one that is held only walks
            k if e.is_held && !matches!(k, "up" | "down") => {}
            "escape" => self.shut(window, cx),
            "enter" => self.next(window, cx),
            "left" | "backspace" => self.back(window, cx),
            "up" if n > 0 => self.point(self.cursor + n - 1, n),
            "down" if n > 0 => self.point(self.cursor + 1, n),
            "space" if n > 0 => self.pick(self.cursor, window, cx),
            _ if digit.is_some_and(|d| (1..=n).contains(&d)) => {
                self.pick(digit.unwrap() - 1, window, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify()
    }
    fn point(&mut self, at: usize, n: usize) {
        self.cursor = at % n;
        if let Some(b) = self.places.borrow().get(&self.cursor) {
            self.roll.show(*b, px(30.))
        }
    }
    fn note(&self, i: usize) -> impl IntoElement + use<> {
        let places = self.places.clone();
        canvas(
            move |b, _, _| {
                places.borrow_mut().insert(i, b);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    // ── how it looks ──
    /// One pill for each question, the open one is long. A click goes back to it.
    fn pills(&self, k: u64, l: &Look, cx: &mut Context<Self>) -> Div {
        row().gap(u(5.)).when(self.asked.len() > 1, |d| {
            d.children((0..=self.asked.len()).map(|i| {
                let now = i == self.page;
                let w = motion::go(
                    key((k, "pill", i)),
                    if now { 24. } else { 7. },
                    340.,
                    Ease::Back(1.7),
                );
                let ink = if i <= self.page {
                    l.accent
                } else {
                    l.muted.alpha(0.35)
                };
                div()
                    .id(("pill", i))
                    .py(u(6.))
                    .child(
                        div()
                            .w(u(w))
                            .h(u(7.))
                            .rounded(u(4.))
                            .bg(motion::dye(key((k, "ink", i)), ink, 200.))
                            .opacity(if now || i > self.page { 1. } else { 0.6 }),
                    )
                    .when(i < self.page, |d| {
                        d.cursor_pointer().on_click(cx.listener(move |c, _, w, cx| {
                            cx.stop_propagation();
                            c.go(i, w, cx)
                        }))
                    })
            }))
        })
    }
    fn question(&self, q: &Question, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mine = self.mine(cx);
        let keyed = self.keys.is_focused(window);
        let come = arrive(self.turned.0).from(22.).step(45.);
        let about = [self.why.to_string(), bounds(q)]
            .into_iter()
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let other = writes(q).then(|| {
            let on = self.other.read(cx).focused(window) || keyed && self.cursor == q.options.len();
            let full = !self.other.read(cx).text().trim().is_empty();
            self.other.update(cx, |a, _| {
                a.hint(if words(q) {
                    "your answer"
                } else {
                    "something else"
                })
            });
            let edge = match (on, full) {
                (true, _) => l.accent,
                (_, true) => l.accent.alpha(0.75),
                _ => l.line,
            };
            div()
                .relative()
                .w_full()
                .child(self.note(q.options.len()))
                .child(
                    field(&self.other, "pencil", window, cx)
                        .h(u(48.))
                        .rounded(u(l.round(16.)))
                        .border(px(if on { 2. } else { 1. }))
                        .border_color(edge)
                        .bg(if full {
                            tint(l.card, l.accent.alpha(0.2))
                        } else {
                            l.card
                        }),
                )
        });
        col()
            .w_full()
            .gap(u(12.))
            .child(
                col()
                    .px(u(2.))
                    .gap(u(4.))
                    .child(
                        said(q.title.to_string())
                            .whitespace_normal()
                            .text_size(u(18.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .when(!about.is_empty(), |d| {
                        d.child(quiet(about, l).text_size(u(13.)))
                    }),
            )
            .child(
                col()
                    .w_full()
                    .gap(u(6.))
                    .children(q.options.iter().enumerate().map(|(i, o)| {
                        let how = Shown {
                            many: many(q),
                            chosen: mine.selected.contains(&o.id),
                            current: keyed && self.cursor == i,
                            slim: self.wide < 460.,
                        };
                        let row =
                            option(i, o, how, l, window)
                                .child(self.note(i))
                                .on_click(cx.listener(move |c, _, w, cx| {
                                    window_to(&c.keys, w, cx);
                                    c.pick(i, w, cx)
                                }));
                        come.clone().index(i + 2).wrap(row)
                    }))
                    .children(other.map(|o| come.clone().index(q.options.len() + 2).wrap(o))),
            )
    }
    /// Everything once more before it goes.
    fn all(&self, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let rows = self.saved(cx).rows;
        col().w_full().gap(u(6.)).children(
            self.asked
                .iter()
                .enumerate()
                .map(|(i, q)| {
                    let answer = one_line(&told(q, rows.get(&*q.id)));
                    let some = !answer.is_empty();
                    let title = one_line(&q.title);
                    let row = tile(
                        ("said", i),
                        Tile::new(l.card, l.round(16.)),
                        window,
                        cx,
                        |d, hot| {
                            d.flex()
                                .items_center()
                                .px(u(14.))
                                .gap(u(12.))
                                .child(
                                    mark(
                                        ("said-mark", i),
                                        if some { Kind::Done } else { Kind::Off },
                                    )
                                    .size(20.),
                                )
                                .child(
                                    col()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            said(title)
                                                .text_size(u(12.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(l.muted),
                                        )
                                        .child(
                                            said(if some { answer } else { "skipped".into() })
                                                .text_size(u(14.))
                                                .text_color(if some { l.fg } else { l.muted }),
                                        ),
                                )
                                .child(icon("pencil", 16., if hot { l.accent } else { l.muted }))
                        },
                    )
                    .w_full()
                    .h(u(58.))
                    .on_click(cx.listener(move |c, _, w, cx| {
                        c.go(i, w, cx);
                        c.focus_in(w, cx)
                    }));
                    arrive(self.turned.0).index(i).from(16.).wrap(row)
                })
                .collect::<Vec<_>>(),
        )
    }
    fn ends(&self, l: &Look, cx: &mut Context<Self>) -> Div {
        let refused = self
            .to
            .talk(cx)
            .map_or(String::new(), |t| t.refused.to_string());
        let (review, sent) = (self.review(), self.sent);
        let q = self.q();
        let keys = match q {
            Some(q) if !words(q) => {
                format!("1–{}, then enter", q.options.len() + writes(q) as usize)
            }
            _ => "enter".into(),
        };
        col()
            .w_full()
            .gap(u(8.))
            .when(!refused.is_empty(), |d| {
                d.child(said(refused).whitespace_normal().text_color(l.danger))
            })
            .child(
                row()
                    .w_full()
                    .h(u(38.))
                    .justify_between()
                    .child(
                        row()
                            .gap(u(6.))
                            .child(
                                btn("refuse")
                                    .high(38.)
                                    .bare()
                                    .text("do not answer")
                                    .enabled(!sent)
                                    .about("close the question without an answer")
                                    .on_click(cx.listener(|c, _, _, cx| c.refuse(cx))),
                            )
                            .when(q.is_some_and(|q| !q.required), |d| {
                                d.child(
                                    btn("skip")
                                        .high(38.)
                                        .bare()
                                        .text("skip")
                                        .enabled(!sent)
                                        .on_click(cx.listener(|c, _, w, cx| c.skip(w, cx))),
                                )
                            }),
                    )
                    .child(
                        row()
                            .gap(u(8.))
                            .when(self.wide > 560., |d| {
                                d.child(
                                    label(keys)
                                        .pr(u(4.))
                                        .text_size(u(12.))
                                        .text_color(l.muted.alpha(0.8)),
                                )
                            })
                            .when(self.page > 0, |d| {
                                d.child(
                                    btn("back")
                                        .square(38.)
                                        .icon("chevron-left", 18.)
                                        .about("back")
                                        .on_click(cx.listener(|c, _, w, cx| c.back(w, cx))),
                                )
                            })
                            .child(
                                btn("next")
                                    .high(38.)
                                    .pad(34.)
                                    .selected(true)
                                    .enabled(self.ready(cx) && !sent)
                                    .text(if review || self.asked.len() == 1 {
                                        "answer"
                                    } else {
                                        "next"
                                    })
                                    .on_click(cx.listener(|c, _, w, cx| c.next(w, cx))),
                            ),
                    ),
            )
    }
}
fn window_to(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    window.focus(focus, cx)
}

struct Shown {
    many: bool,
    chosen: bool,
    current: bool,
    slim: bool,
}
/// One answer: a card with the key that takes it. The key turns into a mark when it is chosen.
fn option(i: usize, o: &Choice, how: Shown, l: &Look, window: &mut Window) -> Stateful<Div> {
    let id = ElementId::from(("option", i));
    let k = own(&id, window);
    let full = motion::turn(key((k, "full")), how.chosen, 300., Ease::Out);
    let grows = motion::turn(key((k, "grows")), how.chosen, 420., Ease::Back(3.5));
    let turns = motion::turn(key((k, "turns")), how.chosen, 360., Ease::Back(1.7));
    let sinks = (1. - motion::squeeze(k)) / 0.07;
    let near = motion::is_hot(k) || how.current;
    let base = if near {
        tint(l.card, l.accent.alpha(0.12))
    } else {
        l.card
    };
    let back = motion::dye(key((k, "back")), base, 160.);
    let edge = if how.current {
        l.accent
    } else {
        l.accent.alpha(0.75 * full)
    };
    let tip = o.recommended.then(|| {
        row()
            .h(u(22.))
            .px(u(7.))
            .gap(u(5.))
            .flex_none()
            .rounded(u(l.round(8.)))
            .bg(l.accent.alpha(0.16))
            .child(icon("sparkles", 12., l.accent))
            .when(!how.slim, |d| {
                d.child(label("recommended").text_size(u(11.)).text_color(l.accent))
            })
    });
    lively(
        div()
            .id(id)
            .role(if how.many {
                Role::CheckBox
            } else {
                Role::RadioButton
            })
            .aria_label(o.label.to_string()),
        k,
    )
    .w_full()
    .relative()
    .cursor_pointer()
    .child(
        div()
            .absolute()
            .left(u(7. * sinks))
            .right(u(7. * sinks))
            .top(u(1.5 * sinks))
            .bottom(u(1.5 * sinks))
            .rounded(u(l.round(16.)))
            .bg(tint(back, l.accent.alpha(0.2 * full)))
            .border(px(if how.current { 2. } else { 1. }))
            .border_color(edge),
    )
    .child(
        row()
            .relative()
            .items_start()
            .p(u(12.))
            .pr(u(16.))
            .gap(u(14.))
            .child(
                div()
                    .size(u(28.))
                    .flex_none()
                    .relative()
                    .rounded(u(if how.many { l.round(10.) } else { 14. }))
                    .bg(tint(l.control, l.accent.alpha(full)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(if full < 0.5 {
                        label((i + 1).to_string())
                            .text_size(u(13. * (1. - 0.5 * full)))
                            .text_color(l.muted.alpha(1. - full))
                            .into_any_element()
                    } else {
                        icon_as(
                            "check",
                            17.,
                            l.accent_fg.alpha(full),
                            0.3 + 0.7 * grows,
                            -50. * (1. - turns),
                        )
                        .into_any_element()
                    }),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(u(3.))
                    .child(
                        row()
                            .w_full()
                            .min_h(u(if o.description.is_empty() { 28. } else { 20. }))
                            .gap(u(10.))
                            .child(
                                said(o.label.to_string())
                                    .flex_1()
                                    .whitespace_normal()
                                    .text_size(u(14.)),
                            )
                            .children(tip),
                    )
                    .when(!o.description.is_empty(), |d| {
                        d.child(quiet(o.description.to_string(), l))
                    }),
            ),
    )
}

impl Render for Ask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let k = own(&"ask".into(), window);
        let (at, way) = self.turned;
        // the pages go past like those of the hub
        let shown = if way == 0. {
            1.
        } else {
            motion::after(at, 0., 260., Ease::Out)
        };
        let past = if way == 0. {
            1.
        } else {
            motion::after(at, 0., 360., Ease::Quint)
        };
        let q = self.q().cloned();
        let rows = match &q {
            Some(q) => self.question(q, &l, window, cx),
            None => self.all(&l, window, cx),
        };
        let rows = div()
            .w_full()
            .relative()
            .left(u(48. * way * (1. - past)))
            .opacity(shown)
            .child(rows);
        let title = match () {
            _ if !self.open => one_line(&q.map_or("".into(), |q| q.title)),
            _ if self.review() => "check your answers".into(),
            _ => "a question for you".into(),
        };
        let fold = cx.listener(|c, _, w, cx| {
            if c.open {
                c.shut(w, cx)
            } else {
                c.focus_in(w, cx)
            }
        });
        let card = Card {
            icon: "message",
            title: title.into(),
            verbatim: !self.open,
            dye: l.accent,
            open: self.open,
            most: self.most,
            lit: self.keys.contains_focused(window, cx),
            roll: self.roll.clone(),
            extras: self.pills(k, &l, cx).into_any_element(),
            rows: rows.into_any_element(),
            ends: self.ends(&l, cx).into_any_element(),
            on_fold: Box::new(fold),
        };
        div()
            .id("ask")
            .w_full()
            .track_focus(&self.keys)
            .on_key_down(cx.listener(Self::key))
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    fn q(kind: &str, required: bool, min: Option<u64>, max: Option<u64>) -> Question {
        let choice = |id: &str| Choice {
            id: id.into(),
            label: id.to_uppercase().into(),
            ..Default::default()
        };
        Question {
            id: "q".into(),
            kind: kind.into(),
            required,
            min,
            max,
            options: ["a", "b", "c"].map(choice).to_vec(),
            ..Default::default()
        }
    }
    fn given(selected: &[&str], other: &str) -> Given {
        Given {
            selected: selected.iter().map(|s| (*s).into()).collect(),
            other: other.into(),
        }
    }
    #[test]
    fn a_choice_is_known_by_its_number_or_its_words() {
        let all: Vec<Choice> = ["SQLite", "Postgres in a container", "Оставить как есть"]
            .iter()
            .map(|l| Choice {
                label: (*l).into(),
                ..Default::default()
            })
            .collect();
        let m = |t: &str| meant(t, &all);
        assert_eq!(m("SQLite."), Some(0));
        assert_eq!(m("давай второй вариант"), Some(1));
        assert_eq!(m("The third one, please."), Some(2));
        assert_eq!(m("Option one"), Some(0));
        assert_eq!(m("Postgres"), Some(1));
        assert_eq!(m("Оставить как есть"), Some(2));
        assert_eq!(m("I want something else there"), None);
        assert_eq!(m("six"), None);
        assert_eq!(m(""), None);
    }
    #[test]
    fn an_answer_has_to_be_enough() {
        let one = q("single", true, None, None);
        assert!(!filled(&one, None));
        assert!(!filled(&one, Some(&given(&[], "  "))));
        assert!(filled(&one, Some(&given(&["a"], ""))));
        assert!(!filled(&one, Some(&given(&["a"], "and more"))));
        assert!(filled(&q("text", false, None, None), None));
        let two = q("multiple", true, Some(2), Some(2));
        assert!(!filled(&two, Some(&given(&["a"], ""))));
        assert!(filled(&two, Some(&given(&["a"], "mine"))));
        assert_eq!(bounds(&two), "Choose 2.");
        assert_eq!(
            bounds(&q("multiple", false, None, Some(3))),
            "Choose up to 3."
        );
        assert_eq!(
            told(&two, Some(&given(&["c", "a"], " mine "))),
            "A, C, mine"
        );
    }
}
