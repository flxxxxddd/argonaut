//! Where a question is written, with all that decides how it is answered.
pub mod add;
pub mod files;
pub mod recipe;
mod rival;
pub mod send;
pub mod slash;

use std::{cell::RefCell, rc::Rc};

use argonaut_client::{
    names,
    protocol::{Mode, Text, blank, mention},
    words::one_line,
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    light::Edge,
    look::{mix, tint},
    motion::Ease,
    motion::key,
    *,
};
use gpui::{prelude::*, *};

use crate::{
    clip::{self, Clip},
    column::Column,
    hands::Hands,
    parts::{faces, faces_wide},
    spots::Spots,
};

/// The state of the composer of one chat.
pub struct Foot {
    pub area: Entity<Area>,
    /// how far back in what was asked before, 0 for what is written now
    recalled: usize,
    original: String,
    /// what the engine's side had for it the last time
    drafted: String,
    /// the plus was clicked, it stays open
    pub kept: bool,
    pub says: SharedString,
    /// the line of the menu of commands
    pub at: usize,
    pub dismissed: bool,
    /// where the name of a file begins that is being written, and its letters so far
    pub naming: Option<(usize, String)>,
    /// what is still to be filled in a question that was kept
    pub blanks: Rc<RefCell<Vec<String>>>,
    /// when something was sent, for the arrow that flies away
    pub flown: Option<std::time::Instant>,
    /// the last way with a colour of its own
    marked: Way,
    /// one of several answers is to go, when that is said once more
    leaves: Option<Task<()>>,
    _hears: [Subscription; 2],
}
impl Foot {
    pub fn new(window: &mut Window, cx: &mut Context<Column>) -> Self {
        let blanks: Rc<RefCell<Vec<String>>> = Rc::default();
        let open = blanks.clone();
        let area = cx.new(|cx| {
            let area = Area::new(window, cx).asks().marks(named);
            area.blanks(move |text| {
                let open = open.borrow();
                let all = blank::blanks(text).into_iter();
                all.filter(|r| open.contains(&text[r.start + 1..r.end - 1].to_owned()))
                    .collect()
            })
        });
        let follows = cx.observe(&area, |c, _, cx| c.follow_name(cx));
        let hears = cx.subscribe_in(&area, window, |c, _, e, window, cx| {
            c.typed(e, window, cx);
        });
        Self {
            area,
            recalled: 0,
            original: String::new(),
            drafted: String::new(),
            kept: false,
            says: "".into(),
            at: 0,
            dismissed: false,
            naming: None,
            blanks,
            flown: None,
            marked: Way::Mode(Mode::Plan),
            leaves: None,
            _hears: [hears, follows],
        }
    }
    pub fn forget_history(&mut self) {
        self.recalled = 0
    }
}

pub fn mode_icon(m: Mode) -> &'static str {
    match m {
        Mode::Chat => "message",
        Mode::Ask => "eye",
        Mode::Plan => "list-check",
        Mode::Agent => "wand",
        Mode::Autonomous => "rocket",
        Mode::Free => "flame",
    }
}

/// What looks like the name of a file in a question. Whether it is there is known when it is sent.
fn named(text: &str) -> Vec<std::ops::Range<usize>> {
    let all = mention::mentions(text).into_iter();
    let like = |m: &mention::Mention| {
        m.path.contains(['/', '.']) || m.path.starts_with(char::is_uppercase)
    };
    all.filter(like).map(|m| m.at).collect()
}

/// What becomes of what is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Mode(Mode),
    /// a command that is run as it is
    Shell,
    /// so many models answer it, and each may have the project for itself
    Several(usize, bool),
}
impl Way {
    fn about(self) -> String {
        match self {
            Way::Several(n, false) => format!("{n} models answer"),
            Way::Several(n, true) => format!("{n} models · each in a copy of the project"),
            Way::Mode(m) => format!("{} mode", m.word()),
            Way::Shell => "terminal · it runs at once".into(),
        }
    }
    fn look(self, l: &Look) -> (&'static str, Hsla, Hsla) {
        match self {
            Way::Mode(m) => way(m, l),
            Way::Shell => ("terminal-2", l.fg, l.bg.alpha(1.)),
            Way::Several(..) => ("columns", l.accent, l.accent_fg),
        }
    }
}
/// The sign of a mode, its colour, and what is written on that colour.
pub fn way(m: Mode, l: &Look) -> (&'static str, Hsla, Hsla) {
    let (dye, ink) = match m {
        Mode::Plan => (l.amber, l.amber_ink),
        Mode::Free => (l.danger, l.danger_ink),
        _ => (l.accent, l.accent_fg),
    };
    (mode_icon(m), dye, ink)
}

impl Column {
    /// Something has happened in the text.
    fn typed(&mut self, e: &AreaEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e {
            AreaEvent::Changed => {
                let text = self.foot.area.read(cx).text().to_owned();
                self.foot.recalled = 0;
                self.foot.at = 0;
                if text.is_empty() {
                    self.foot.blanks.borrow_mut().clear()
                }
                let slash = argonaut_client::slash::typing(&text);
                if slash.is_some_and(|w| w.is_empty()) {
                    // they are files, and one may have been written just now
                    self.act(cx, |t, d, _| d.look_for_recipes(&t.current, &t.project));
                }
                let names = self.foot.naming.is_some();
                if argonaut_client::slash::typing(&text).is_none() && !names {
                    self.foot.dismissed = false
                }
                self.act(cx, |t, _, now| t.write(text, now));
            }
            AreaEvent::Submit => self.send(window, cx),
            // the small window has seen the key before
            AreaEvent::Escape if self.small => {}
            AreaEvent::Escape => self.page(window, cx, |p, w, cx| p.escape(w, cx)),
            AreaEvent::Turn(by) => {
                let by = *by;
                if self.next_blank(by, cx) || by > 0 && self.past_blanks(cx) {
                    return;
                }
                let text = self.foot.area.read(cx).text().to_owned();
                // no plan is made for a command
                if by > 0 && self.by_hand(&text, cx).is_some() {
                    return;
                }
                match by > 0 {
                    true if self.small => window.focus_next(cx),
                    false if self.small => window.focus_prev(cx),
                    _ => self.page(window, cx, move |p, w, cx| p.tab(by, w, cx)),
                }
            }
            AreaEvent::Paste => match clip::read(cx) {
                Clip::Files(files) => {
                    self.act(cx, |t, _, now| t.add(files, now));
                }
                Clip::Words(words) => self.foot.area.update(cx, |a, cx| a.insert(&words, cx)),
                _ if !self.host.read(cx).desk.up => self.foot.area.update(cx, |a, cx| a.paste(cx)),
                _ => {
                    self.act(cx, |t, d, _| t.paste(d));
                }
            },
            AreaEvent::Focus if self.small => cx.notify(),
            AreaEvent::Focus => {
                let id = self.id;
                self.page(window, cx, move |p, _, cx| p.wrote_in(id, cx))
            }
            AreaEvent::Blur => cx.notify(),
        }
    }
    /// What has just been put into the field is not in the draft yet, so that is only followed when it has changed.
    pub fn draft_moved(&self, cx: &App) -> bool {
        self.talk(cx).is_some_and(|t| t.draft != self.foot.drafted)
    }
    /// The engine has other words for it: a draft, or a question that came back.
    pub fn follow_draft(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.talk(cx).map(|t| t.draft.clone()) else {
            return;
        };
        self.foot.drafted.clone_from(&draft);
        if self.foot.area.read(cx).text() != draft {
            self.foot.area.update(cx, |a, cx| a.set(&draft, cx))
        }
    }
    pub fn focus_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match &self.call {
            Some(c) => c.focus.clone(),
            None => self.foot.area.focus_handle(cx),
        };
        window.focus(&focus, cx)
    }
    /// Letters that were meant for it while nobody had the keyboard.
    pub fn write(&mut self, letters: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_in(window, cx);
        // nobody sees them there
        if self.call.is_none() {
            self.foot.area.update(cx, |a, cx| a.insert(letters, cx))
        }
    }
    /// ↑ brings back what was asked before. False when the key means something else.
    fn recall(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let first = self.foot.area.read(cx).on_first();
        if self.foot.recalled == 0 && (by < 0 || !first) {
            return false;
        }
        let history = self.history(cx);
        if history.is_empty() {
            return false;
        }
        if self.foot.recalled == 0 {
            self.foot.original = self.foot.area.read(cx).text().into()
        }
        let at = (self.foot.recalled as isize + by).clamp(0, history.len() as isize) as usize;
        let text = match at {
            0 => std::mem::take(&mut self.foot.original),
            n => history[n - 1].clone(),
        };
        self.foot.recalled = at;
        self.foot.blanks.borrow_mut().clear();
        self.foot.area.update(cx, |a, cx| a.set(&text, cx));
        self.act(cx, |t, _, now| t.write(text, now));
        true
    }
    /// The newest first.
    fn history(&self, cx: &App) -> Vec<String> {
        let Some(t) = self.talk(cx) else {
            return vec![];
        };
        let mut out = vec![];
        let by_hand = self.host.read(cx).desk.shells_too;
        let queued = t.messages.last().map(|m| m.queued.clone());
        for m in t.messages.iter().chain(queued.iter().flatten()) {
            if m.role == argonaut_client::protocol::Role::User {
                if !m.text.is_empty() {
                    out.push(m.text.to_string())
                }
                let ran = m.parts.iter().filter(|_| by_hand);
                out.extend(ran.map(|p| format!("!{}", p.command)))
            }
            out.extend(
                m.unsent
                    .iter()
                    .filter(|m| !m.text.is_empty())
                    .map(|m| m.text.to_string()),
            )
        }
        out.reverse();
        out
    }
    /// Keys that mean something else than to write. They are looked at before the text gets them. True when one was.
    pub(crate) fn steer(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let k = &e.keystroke;
        if !self.foot.area.read(cx).focused(window) || k.modifiers.modified() {
            return false;
        }
        let done = self.slash_key(&k.key, window, cx)
            || match &*k.key {
                "up" => self.recall(1, cx),
                "down" => self.foot.recalled > 0 && self.recall(-1, cx),
                _ => false,
            };
        if done {
            cx.stop_propagation();
            cx.notify()
        }
        done
    }
    /// `shown` is the panel that is open over it, its button is lit.
    pub fn composer(
        &mut self,
        shown: &str,
        to: &Hands,
        spots: &Spots,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let l = look(cx);
        let host = to.host.clone();
        let host = host.read(cx);
        let desk = &host.desk;
        let Some(t) = desk.talk(self.id) else {
            return div().into_any_element();
        };
        let cfg = desk.config.clone();
        let (typed, weighs) = (desk.typed, desk.engine);
        let (busy, mode) = (t.busy(desk), t.mode);
        let planning = typed && mode == Mode::Plan;
        let free = typed && mode == Mode::Free;
        let text = self.foot.area.read(cx).text().to_owned();
        let shell = self.by_hand(&text, cx).is_some();
        let many: Vec<&'static str> = t
            .many()
            .iter()
            .map(|m| names::brand(cfg.target(m)))
            .collect();
        let several = !many.is_empty() && !shell;
        let marked = planning || free || shell || several;
        if marked {
            let acts = matches!(mode, Mode::Agent | Mode::Autonomous | Mode::Free);
            let copies = typed && !t.project.is_empty() && acts;
            self.foot.marked = match () {
                _ if shell => Way::Shell,
                _ if several => Way::Several(many.len(), copies),
                _ => Way::Mode(mode),
            }
        }
        let sets_off = t.sets_off();
        let focused = self.foot.area.read(cx).focused(window);
        let full = !text.trim().is_empty()
            || !t.extra.is_empty()
            || !t.files.is_empty()
            || !t.pointed.is_empty();
        let empty = t.messages.is_empty();
        let queued: Vec<String> = t
            .messages
            .last()
            .filter(|_| busy)
            .map(|m| &m.queued)
            .into_iter()
            .flatten()
            .map(|m| match one_line(&m.text) {
                t if t.is_empty() => "attachment".into(),
                t => t,
            })
            .collect();
        let files: Vec<(Text, Option<Text>)> = t.files.iter().map(|f| (f.clone(), None)).collect();
        let pointed = t.pointed.clone();
        let extra = t.extra.clone();
        let effort = match (&*t.once, &t.effort) {
            ("", Some(e)) => e.next.sent.to_string(),
            (once, _) => once.into(),
        };
        let thinks = t
            .effort
            .as_ref()
            .is_none_or(|e| &*e.record.status != "unsupported");
        let model = t.model.clone();
        let fraction = t
            .counted
            .as_ref()
            .and_then(|i| i.context.as_ref())
            .and_then(|c| {
                let usable = c.usable.filter(|u| *u > 0)?;
                Some(c.estimate? as f32 / usable as f32)
            });
        let (roomy, broad) = (wide > 470., wide > 620.);
        let k = own(&"foot".into(), window);
        let lit = Edge::lit(k, marked, focused);
        // it keeps the colour of the mode that goes until it is gone, and the next one begins with its own
        let (sign, dye, face) = self.foot.marked.look(&l);
        let mark = match lit.mark > 0. {
            true => motion::dye(key((k, "mode")), dye, 320.),
            false => dye,
        };
        let ear = self.voice_on(cx);
        let voice = motion::turn(key((k, "voice")), ear.is_some(), 260., Ease::Out);

        // ── the text ──
        let open = add::is_open(self.foot.kept, roomy, k);
        let hint: SharedString = match () {
            _ if ear == Some(true) => "one moment".into(),
            _ if ear.is_some() => "say it, then let go".into(),
            _ if !self.foot.says.is_empty() => self.foot.says.clone(),
            _ if sets_off => "one moment, the models are set off".into(),
            _ if several && broad => "ask all of them, and take the best answer".into(),
            _ if several => "ask all of them".into(),
            _ if planning => "what to look into or change, nothing is run yet".into(),
            _ if free && !busy => "what to do, nothing will be asked on the way".into(),
            _ if busy => "write the next one, it waits for its turn".into(),
            _ if empty && broad => "ask anything, @ names a file, / is a command".into(),
            _ if empty => "ask anything".into(),
            _ => "reply".into(),
        };
        let most = (crate::frame::room(window).1 * 0.32).clamp(60., 220.);
        self.foot.area.update(cx, |a, _| {
            a.types(shell);
            a.hint(hint);
            a.most(most)
        });

        // ── its buttons ──
        let lights = |name: &str| {
            if shown == name {
                l.control
            } else {
                transparent_black()
            }
        };
        let opens = |name: &'static str| {
            let id = self.id;
            to.page(move |p, w, cx| p.flip(id, name, w, cx))
        };
        let plain = mode == Mode::Agent;
        let how = (typed && (roomy || !open)).then(|| {
            spots.mark(
                self.id,
                "mode",
                btn("mode")
                    .high(38.)
                    .least(38.)
                    .pad(if broad || !plain { 22. } else { 20. })
                    .icon(mode_icon(mode), 17.)
                    .text(if broad { mode.word() } else { "" })
                    .base(if shown == "mode" {
                        l.control
                    } else if several && (planning || free) {
                        way(mode, &l).1.alpha(0.16)
                    } else if (planning || free) && !shell {
                        mark.alpha(0.16)
                    } else {
                        transparent_black()
                    })
                    .about(format!("how it works: {}", mode.word()))
                    .on_click(opens("mode")),
            )
        });
        let meter = (weighs && (roomy || !open) && (fraction.is_some() || broad)).then(|| {
            let part = fraction.unwrap_or(0.);
            let ink = if part > 0.8 { l.danger } else { l.accent };
            spots.mark(
                self.id,
                "context",
                tile(
                    "context",
                    Tile::new(lights("context"), 14.),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .child(ring("meter", part, 20.).thick(2.6).ink(ink))
                    },
                )
                .aria_label(match fraction {
                    Some(f) => format!("inspect context, estimated {}%", (100. * f).round()),
                    None => "inspect context".into(),
                })
                .size(u(38.))
                .on_click(opens("context")),
            )
        });
        // each of several thinks as hard as it does by itself
        let think = (weighs && roomy && thinks && many.is_empty()).then(|| {
            let word = if effort.is_empty() {
                "server default"
            } else {
                &effort
            };
            spots.mark(
                self.id,
                "effort",
                btn("effort")
                    .high(38.)
                    .least(38.)
                    .pad(20.)
                    .icon("bulb", 17.)
                    .text(if broad { effort.clone() } else { String::new() })
                    .base(lights("effort"))
                    .about(format!("reasoning effort · {word}"))
                    .on_click(opens("effort")),
            )
        });
        let several = many.len() > 1;
        let name = match many.len() {
            0 => names::label(&cfg, &model),
            n => format!("{n} models"),
        };
        let alias = several || model.starts_with("alias:");
        let line = swap(
            "model-name",
            if alias {
                name.to_lowercase()
            } else {
                name.clone()
            },
            l.fg,
        );
        let room =
            wide - 22. - if roomy { 290. } else { 170. } - if busy && full { 42. } else { 0. };
        let signs = if several {
            faces_wide(many.len(), 24.)
        } else {
            18.
        };
        let whole = line.width(window) + 50. + signs;
        // a name of which only dots are left says less than its sign alone
        let want = match whole.min(230.).min(room) {
            w if w < whole.min(92. + signs) => 22. + signs,
            w => w,
        };
        let wide_name = motion::go(key((k, "name")), want, 260., Ease::Out);
        let arrow = 180. * motion::turn(key((k, "arrow")), shown == "model", 280., Ease::Back(1.7));
        let brand = names::brand(cfg.target(&model));
        let brands = several.then(|| faces("faces", &many, 24., l.card, &l, window));
        let which = spots.mark(
            self.id,
            "model",
            tile(
                "model",
                Tile::new(lights("model"), 14.),
                window,
                cx,
                |d, _| {
                    d.flex()
                        .items_center()
                        .pl(u(11.))
                        .pr(u(9.))
                        .gap(u(8.))
                        .map(|d| match brands {
                            Some(brands) => d.child(brands),
                            None => d.child(icon(brand, 18., l.fg)),
                        })
                        .when(wide_name > 52. + signs, |d| {
                            d.child(div().flex_1().min_w_0().child(line)).child(icon_as(
                                "chevron-down",
                                14.,
                                l.muted,
                                1.,
                                arrow,
                            ))
                        })
                },
            )
            .aria_label(match several {
                true => name.clone(),
                false => format!("model: {name}"),
            })
            .h(u(38.))
            .w(u(wide_name))
            .on_click(opens("model")),
        );
        let dye = mix(l.accent, mark, lit.mark);
        let face = if marked { face } else { l.accent_fg };
        let (can, runs) = (full && !sets_off, busy && !sets_off);
        let go = send::send(can, runs, dye, face, self.foot.flown, to, window, cx);
        let name = self.foot.marked.about();
        let gap = 16. + measure(&name, 12., FontWeight::SEMIBOLD, window);
        let gap = motion::go(key((k, "gap")), gap, 260., Ease::Out);
        let round = l.round(24.);
        let back = tint(
            tint(l.card, l.accent.alpha(0.05 * lit.focus)),
            mark.alpha(0.07 * lit.mark),
        );
        let remove: files::Remove = {
            let to = to.clone();
            Rc::new(move |p: &Text, _: &mut Window, cx: &mut App| {
                let p = p.clone();
                to.act(cx, |t, d, now| t.remove(&p, d, now));
            })
        };
        let mic = self.mic(roomy || !full, to, window, cx);
        // a talk without hands is begun before there is a text
        let hands_free = (broad && !full && !busy && !shell).then(|| {
            btn("talk")
                .square(38.)
                .bare()
                .icon("headphones", 18.)
                .about("talk without hands: you speak, it answers aloud")
                .on_click(to.column(|c, w, cx| c.talk_aloud(w, cx)))
        });
        div()
            .id("composer")
            .w_full()
            .relative()
            .capture_key_down(cx.listener(|c, e, w, cx| {
                c.steer(e, w, cx);
            }))
            // all of it is the field, but for its buttons
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|c, _, window, cx| {
                    if !window.default_prevented() {
                        window.prevent_default();
                        c.focus_in(window, cx)
                    }
                }),
            )
            .child(div().absolute().inset_0().rounded(u(round)).bg(back))
            .child(
                edge("edge", round)
                    .mark(marked, mark, (round + 6., gap + 18.))
                    .focused(focused)
                    .busy(busy),
            )
            .when(lit.mark > 0., |d| {
                d.child(
                    row()
                        .absolute()
                        .left(u(round + 14.))
                        .top(u(-8. + 6. * (1. - lit.mark)))
                        .h(u(16.))
                        .gap(u(5.))
                        .opacity(lit.mark)
                        .child(icon(sign, 13., mark))
                        .child(label(name).text_size(u(12.)).text_color(mark)),
                )
            })
            .child(
                col()
                    .w_full()
                    .px(u(11.))
                    .pt(u(12.))
                    .pb(u(10.))
                    .gap(u(8.))
                    .when(!pointed.is_empty(), |d| {
                        let to = to.clone();
                        let out = move |i: usize, _: &mut Window, cx: &mut App| {
                            to.act(cx, |t, d, now| t.unpoint(i, d, now));
                        };
                        d.child(files::pointed(&pointed, out, &l, window, cx))
                    })
                    .when(!files.is_empty(), |d| {
                        d.child(files::tray("files", &files, Some(remove), &l, window, cx))
                    })
                    .when(!queued.is_empty(), |d| {
                        d.child(
                            row()
                                .pl(u(8.))
                                .h(u(22.))
                                .gap(u(8.))
                                .child(icon("clock", 14., l.accent))
                                .child(
                                    said(format!("next · {}", queued.join(" · ")))
                                        .text_size(u(12.))
                                        .text_color(l.accent),
                                ),
                        )
                    })
                    .child(div().px(u(8.)).child(self.foot.area.clone()))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(u(38.))
                            .child(
                                row()
                                    .size_full()
                                    .justify_between()
                                    .when(voice > 0., |d| d.opacity(1. - voice))
                                    .child(
                                        row()
                                            .gap(u(2.))
                                            .child(add::add(
                                                open,
                                                self.foot.kept,
                                                &extra,
                                                to,
                                                k,
                                                window,
                                                cx,
                                            ))
                                            .children(how),
                                    )
                                    .child(
                                        row()
                                            .gap(u(2.))
                                            .children(meter)
                                            .children(think)
                                            .child(which)
                                            .children(mic)
                                            .children(hands_free)
                                            .child(div().w(u(4.)))
                                            .when(busy && full, |d| {
                                                d.child(
                                                    btn("stop")
                                                        .square(38.)
                                                        .icon("player-stop", 16.)
                                                        .about("stop")
                                                        .on_click(to.does(|t, d, _| t.stop(d))),
                                                )
                                                .child(div().w(u(2.)))
                                            })
                                            .child(go),
                                    ),
                            )
                            .when(voice > 0., |d| d.child(self.voice(voice, &l, window, cx))),
                    ),
            )
            .into_any_element()
    }
}
