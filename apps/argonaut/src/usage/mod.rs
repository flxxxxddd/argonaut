//! What all answers have used: the days of a year as squares, bars, models, the hours one works at, and how many books
//! that would be.
pub(crate) mod draw;

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use argonaut_client::{
    names,
    protocol::{Command, Spending, Spent, Text},
    spent::{self, Measure, book, facts, grouped, money, number, short, times},
    words::{one_line, span},
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use crate::{host::Host, page::Page, palette::folder};
use draw::{Plot, Tip, card, hues};

const RANGES: [(&str, &str); 5] = [
    ("7", "7 days"),
    ("30", "30 days"),
    ("90", "90 days"),
    ("365", "a year"),
    ("all", "all"),
];
/// So many models have a colour of their own.
const HUES: usize = 4;

pub struct Usage {
    host: Entity<Host>,
    page: WeakEntity<Page>,
    focus: FocusHandle,
    roll: Roll,
    came: Instant,
    /// the first numbers were there
    first: Option<Instant>,
    measure: Measure,
    range: &'static str,
    /// `chats` or `projects`
    whose: &'static str,
    /// what the pointer is over: in which picture, and which part of it
    over: Option<(&'static str, usize)>,
    spots: Spots,
    limit: Entity<Area>,
    fact: usize,
    _clock: Task<()>,
    _subs: [Subscription; 2],
}
pub(crate) type Spots = Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>;

impl Focusable for Usage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Usage {
    pub fn new(
        host: Entity<Host>,
        page: WeakEntity<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let limit = cx.new(|cx| Area::new(window, cx).line().hinted("no limit"));
        let clock = cx.spawn(async move |this, cx| {
            loop {
                // what was used goes on, and so do the facts
                let next = this.update(cx, |u: &mut Self, cx| {
                    u.ask(cx);
                    u.fact += 1;
                    cx.notify()
                });
                if next.is_err() {
                    break;
                }
                let wait = Duration::from_secs(8);
                cx.background_executor().timer(wait).await;
            }
        });
        Self {
            _subs: [
                cx.observe(&host, |u, _, cx| u.follow(cx)),
                cx.subscribe(&limit, |u, _, e: &AreaEvent, cx| match e {
                    AreaEvent::Submit | AreaEvent::Blur => u.set_limit(cx),
                    _ => cx.notify(),
                }),
            ],
            host,
            page,
            focus,
            roll: Roll::default(),
            came: motion::now(),
            first: None,
            measure: Measure::default(),
            range: "all",
            whose: "projects",
            over: None,
            spots: Default::default(),
            limit,
            fact: 0,
            _clock: clock,
        }
    }
    fn back(&self) -> Option<u64> {
        self.range.parse().ok()
    }
    fn ask(&mut self, cx: &mut Context<Self>) {
        let c = Command::Spending {
            days: self.back(),
            month: None,
            stop: None,
        };
        self.host.update(cx, |h, cx| h.tell(c, cx))
    }
    fn follow(&mut self, cx: &mut Context<Self>) {
        let s = self.host.read(cx).desk.spending.clone();
        if let Some(s) = s.filter(|_| self.first.is_none()) {
            self.first = Some(motion::now());
            let text = s.limit.map_or(String::new(), |n| n.to_string());
            self.limit.update(cx, |a, cx| a.set(&text, cx))
        }
        cx.notify()
    }
    fn set_limit(&mut self, cx: &mut Context<Self>) {
        let text = self.limit.read(cx).text().replace(',', ".");
        let text = text.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
        let n = text.parse::<f64>().ok().filter(|n| *n > 0.);
        let was = self
            .host
            .read(cx)
            .desk
            .spending
            .as_ref()
            .and_then(|s| s.limit);
        if n != was && (n.is_some() || text.is_empty()) {
            let c = Command::Spending {
                days: self.back(),
                month: Some(n),
                stop: None,
            };
            self.host.update(cx, |h, cx| h.tell(c, cx))
        }
        cx.notify()
    }
    fn page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>) + 'static,
    ) {
        let page = self.page.clone();
        window.defer(cx, move |w, cx| {
            page.update(cx, |p, cx| f(p, w, cx)).ok();
        })
    }
    fn open(&self, id: &Text, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.clone();
        self.page(window, cx, move |p, w, cx| {
            p.uncover(w, cx);
            p.open(&id, cx)
        })
    }
    /// The pointer is over a part of a picture, or has left it.
    fn points(&mut self, name: &'static str, at: Option<usize>, cx: &mut Context<Self>) {
        let now = at.map(|i| (name, i));
        let mine = self.over.is_some_and(|o| o.0 == name);
        if self.over != now && (now.is_some() || mine) {
            self.over = now;
            cx.notify()
        }
    }
    fn over(&self, name: &str) -> Option<usize> {
        self.over.filter(|o| o.0 == name).map(|o| o.1)
    }
    /// A picture that is drawn by hand, and knows which part of it the pointer is over.
    fn plot(
        &self,
        name: &'static str,
        high: f32,
        part: impl Fn(Point<f32>, f32) -> Option<usize> + 'static,
        cx: &mut Context<Self>,
    ) -> Plot {
        let (spots, me) = (self.spots.clone(), cx.weak_entity());
        draw::plot(name, high, spots, move |at, cx| {
            let i = at.and_then(|(p, wide)| part(p, wide));
            me.update(cx, |u, cx| u.points(name, i, cx)).ok();
        })
    }
    /// How wide a picture was when it was drawn the last time, in the lengths of `u`.
    fn wide(&self, name: &str, or: f32, window: &Window) -> f32 {
        let one = f32::from(at(1., window));
        let b = self.spots.borrow().get(name).copied();
        b.map_or(or, |b| f32::from(b.size.width) / one)
    }

    // ── the pieces ──
    fn heroes(&self, s: &Spending, slim: bool, l: &Look) -> Div {
        let t = &s.total;
        let k = key("usage-heroes");
        let up = |name: &str, n: f64| {
            motion::go_from(key((k, name)), 0., n as f32, 900., Ease::Quint) as f64
        };
        let all = (t.input + t.output) as f64;
        let one = |icon_: &'static str, big: String, small: &'static str, more: String| {
            card(l)
                .flex_1()
                .min_w(u(if slim { 210. } else { 0. }))
                .child(
                    row()
                        .gap(u(8.))
                        .child(icon(icon_, 16., l.accent))
                        .child(label(small).text_size(u(12.)).text_color(l.muted)),
                )
                .child(
                    line()
                        .mt(u(6.))
                        .text_size(u(31.))
                        .font_weight(FontWeight::BOLD)
                        .child(big),
                )
                .child(quiet(more, l))
        };
        let paid = if s.saved > 0.005 {
            format!("the cache has saved {}", money(s.saved, &s.currency))
        } else {
            format!("{} this month", money(s.month, &s.currency))
        };
        let day = |n: u64| if n == 1 { "day" } else { "days" };
        div()
            .flex()
            .flex_wrap()
            .gap(u(12.))
            .w_full()
            .child(one(
                "sparkles",
                short(up("tokens", all)),
                "tokens",
                format!(
                    "{} read · {} written",
                    short(t.input as f64),
                    short(t.output as f64)
                ),
            ))
            .child(one(
                "database",
                money(up("money", t.cost), &s.currency),
                "money",
                paid,
            ))
            .child(one(
                "message",
                grouped(up("answers", t.answers as f64).round() as u64),
                "answers",
                format!("{} steps in them", short(t.steps as f64)),
            ))
            .child(one(
                "flame",
                format!("{} {}", s.streak, day(s.streak)),
                "in a row",
                format!(
                    "the longest was {} {}",
                    s.longest_streak,
                    day(s.longest_streak)
                ),
            ))
    }
    fn year(
        &mut self,
        s: &Spending,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let today = number(&s.today)?;
        let days: HashMap<i64, &Spent> = s
            .days
            .iter()
            .filter_map(|d| Some((number(&d.day)?, d)))
            .collect();
        let wide = self.wide("year", 900., window);
        const LEFT: f32 = 34.;
        const TOP: f32 = 20.;
        // as many weeks as there is room for, a year at most
        let weeks = (((wide - LEFT) / 15.) as i64).clamp(8, 53);
        let pitch = (wide - LEFT) / weeks as f32;
        let gap = (pitch * 0.18).clamp(2., 4.);
        let first = today - spent::weekday(today) as i64 - 7 * (weeks - 1);
        let of = |d: i64| days.get(&d).map_or(0., |x| self.measure.of(x));
        let steps = spent::steps((first..=today).map(of).collect());
        let active = (first..=today).filter(|d| of(*d) > 0.).count();
        let over = self.over("year").map(|i| first + i as i64);
        let born = self.first.unwrap_or(self.came);
        let cells: Vec<_> = (first..=today)
            .map(|d| {
                let (w, day) = ((d - first) / 7, (d - first) % 7);
                let step = spent::step(of(d), &steps);
                // the light runs over them from the corner
                let come = motion::after(
                    born,
                    w as f32 * 9. + day as f32 * 16.,
                    300.,
                    Ease::Back(1.4),
                );
                let ink = match step {
                    0 => l.fg.alpha(0.065),
                    n => l.accent.alpha([0.26, 0.48, 0.74, 1.][n - 1]),
                };
                let side = (pitch - gap) * (0.3 + 0.7 * come);
                let x = LEFT + w as f32 * pitch + (pitch - gap - side) / 2.;
                let y = TOP + day as f32 * pitch + (pitch - gap - side) / 2.;
                (x, y, side, ink.alpha(ink.a * come.min(1.)), over == Some(d))
            })
            .collect();
        let fg = l.fg;
        let high = TOP + 7. * pitch;
        let n = (today - first + 1) as usize;
        let tip = over.map(|d| {
            let (w, day) = ((d - first) / 7, (d - first) % 7);
            let used = days.get(&d).copied().cloned().unwrap_or_default();
            let name = WEEK[day as usize];
            let mut lines = vec![];
            if self.measure.of(&used) > 0. || used.answers > 0 {
                lines.push(Measure::Tokens.say(Measure::Tokens.of(&used), ""));
                lines.push(format!(
                    "{} · {}",
                    money(used.cost, &s.currency),
                    Measure::Answers.say(used.answers as f64, "")
                ))
            } else {
                lines.push("nothing on this day".into())
            }
            Tip {
                x: LEFT + (w as f32 + 0.5) * pitch,
                y: TOP + day as f32 * pitch,
                title: format!("{name}, {}", spent::told(d)),
                lines,
            }
        });
        let mut named = None;
        let months: Vec<_> = (0..weeks)
            .filter_map(|w| {
                let (_, m, _) = spent::date((first + w * 7 + 6).min(today));
                let new = named != Some(m);
                named = Some(m);
                // the first one may be at its end, and two names would touch
                (new && (w == 0 && spent::date(first + 27).1 == m || w > 0))
                    .then(|| (LEFT + w as f32 * pitch, spent::month(m)))
            })
            .collect();
        let plot = self
            .plot(
                "year",
                high,
                move |p, _| {
                    let (w, d) = ((p.x - LEFT) / pitch, (p.y - TOP) / pitch);
                    if w < 0. || d < 0. || w >= weeks as f32 || d >= 7. {
                        return None;
                    }
                    Some(w as usize * 7 + d as usize).filter(|i| *i < n)
                },
                cx,
            )
            .paint(move |pen| {
                for (x, y, side, ink, here) in cells {
                    pen.square(x, y, side, side, ink, side * 0.28);
                    if here {
                        pen.ring(x - 1.5, y - 1.5, side + 3., side + 3., fg, side * 0.34)
                    }
                }
            })
            .children(
                months
                    .into_iter()
                    .map(|(x, name)| tag(name, l).left(u(x)).top_0()),
            )
            .children([0usize, 2, 4].map(|d| {
                tag(WEEK[d], l)
                    .left_0()
                    .top(u(TOP + d as f32 * pitch + pitch / 2. - 9.))
            }))
            .tip(tip, l);
        let legend = row()
            .gap(u(4.))
            .child(label("less").text_size(u(11.)).text_color(l.muted))
            .children((0..5).map(|n| {
                div().size(u(11.)).rounded(u(3.)).bg(match n {
                    0 => l.fg.alpha(0.065),
                    n => l.accent.alpha([0.26, 0.48, 0.74, 1.][n - 1]),
                })
            }))
            .child(label("more").text_size(u(11.)).text_color(l.muted));
        let day = if active == 1 { "day" } else { "days" };
        Some(
            card(l)
                .w_full()
                .child(title(
                    format!(
                        "{active} {day} of the last {}",
                        if weeks > 50 { "year" } else { "months" }
                    ),
                    Some(legend.into_any_element()),
                ))
                .child(plot),
        )
    }
    /// How many books that is, on a shelf.
    fn shelf(
        &mut self,
        s: &Spending,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (read, written) = (s.total.input as f64, s.total.output as f64);
        let (often, name) = book(written)?;
        let wide = self.wide("shelf", 900., window);
        let count = spent::BOOKS.len();
        let words = written * spent::WORDS;
        const HIGH: f32 = 148.;
        let born = self.first.unwrap_or(self.came);
        let over = self.over("shelf");
        let k = key("usage-shelf");
        // the thicker the book, the wider its back; no two beside each other are of one size
        let big = |i: usize| (spent::BOOKS[i].1 / 17e3).log10() as f32;
        let back = |i: usize| 1. + 0.16 * big(i) + [0., 0.14, -0.06, 0.09][i % 4];
        let one = (wide - 4. * count as f32) / (0..count).map(back).sum::<f32>();
        let mut x = 2.;
        let books: Vec<(f32, f32, f32)> = (0..count)
            .map(|i| {
                let w = one * back(i);
                let from = x;
                x += w + 4.;
                (from, w, 78. + 9. * big(i) + [0., 11., -6., 6.][i % 4])
            })
            .collect();
        let mut titles = vec![];
        let spines: Vec<_> = (0..count)
            .map(|i| {
                let (x, w, tall) = books[i];
                let full = (words / spent::BOOKS[i].1).min(1.) as f32;
                let full = motion::go_from(key((k, i)), 0., full, 1300., Ease::Quint);
                let come = motion::after(born, 120. + i as f32 * 38., 460., Ease::Back(1.5));
                let up = motion::go(
                    key((k, i, "up")),
                    if over == Some(i) { 7. } else { 0. },
                    180.,
                    Ease::Out,
                );
                let high = tall * come;
                let ink = look::mix(l.accent, l.fg, [0., 0.16, 0.05, 0.24][i % 4]);
                if w > 44. {
                    let ink = look::mix(l.muted, l.accent_fg, ((full - 0.6) * 5.).clamp(0., 1.));
                    titles.push(
                        div()
                            .absolute()
                            .left(u(x + 3.))
                            .top(u(HIGH - high - up + 15.))
                            .w(u(w - 6.))
                            .opacity(come.clamp(0., 1.))
                            .text_center()
                            .text_size(u(9.5))
                            .line_height(u(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink)
                            .child(spent::BOOKS[i].0),
                    )
                }
                (x, HIGH - high - up, w, high, full, ink)
            })
            .collect();
        let (rest, board, gilt) = (l.fg.alpha(0.09), l.fg.alpha(0.22), l.accent_fg);
        let tip = over.map(|i| {
            let (name, w) = spent::BOOKS[i];
            let part = words / w;
            Tip {
                x: books[i].0 + books[i].1 / 2.,
                y: HIGH - books[i].2 - 8.,
                title: name.into(),
                lines: vec![
                    format!("{} words", short(w)),
                    if part >= 1. {
                        format!("written {}", times(part))
                    } else {
                        format!("{:.1}% of it is written", part * 100.)
                    },
                ],
            }
        });
        let places = books.clone();
        let plot = self
            .plot(
                "shelf",
                HIGH + 4.,
                move |p, _| {
                    places
                        .iter()
                        .position(|b| (b.0 - 2. ..b.0 + b.1 + 2.).contains(&p.x))
                },
                cx,
            )
            .paint(move |pen| {
                for (x, y, w, high, full, ink) in spines {
                    pen.top(x, y, w, high, rest, 4.);
                    // it fills from below, like a glass
                    let part = high * full;
                    if part > 0.5 {
                        let round = if full > 0.97 { 4. } else { 1. };
                        pen.top(x, y + high - part, w, part, ink, round);
                    }
                    let ink = if full > 0.9 { gilt.alpha(0.45) } else { board };
                    if high > 30. {
                        pen.square(x + 5., y + 8., w - 10., 1.5, ink, 0.);
                        pen.square(x + 5., y + high - 11., w - 10., 1.5, ink, 0.)
                    }
                }
                pen.square(0., HIGH, wide, 2.5, board, 1.)
            })
            .children(titles)
            .tip(tip, l);
        let big = |t: String| {
            line()
                .flex_none()
                .max_w_full()
                .text_size(u(21.))
                .font_weight(FontWeight::BOLD)
                .child(t)
        };
        let soft = |t: &'static str| label(t).text_size(u(14.)).text_color(l.muted);
        let also = book(read).map(|(often, name)| {
            row()
                .flex_wrap()
                .gap(u(7.))
                .child(soft("and it has read"))
                .child(
                    said(format!("{often} {name}"))
                        .text_size(u(14.))
                        .font_weight(FontWeight::BOLD),
                )
        });
        let lines = (s.total.added + s.total.removed) as f64;
        let all = facts(read, written, lines);
        let fact = (!all.is_empty()).then(|| all[self.fact % all.len()].clone());
        Some(
            card(l)
                .w_full()
                .child(
                    row()
                        .flex_wrap()
                        .gap(u(8.))
                        .child(soft("it has written"))
                        .child(big(format!("{often} {name}"))),
                )
                .children(also)
                .child(div().h(u(16.)))
                .child(plot)
                .children(fact.map(|f| {
                    row()
                        .mt(u(14.))
                        .gap(u(8.))
                        .child(icon("bulb", 16., l.accent))
                        .child(div().flex_1().min_w_0().child(swap("fact", f, l.muted)))
                })),
        )
    }
    /// The models in the order of all time, so a colour stays with its model whatever is looked at.
    fn ranked(s: &Spending) -> Vec<Text> {
        let mut all: HashMap<&Text, u64> = HashMap::new();
        for m in s.days.iter().flat_map(|d| &d.models) {
            *all.entry(&m.model).or_default() += m.tokens
        }
        let mut all: Vec<_> = all.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter().map(|m| m.0.clone()).collect()
    }
    fn bars(
        &mut self,
        s: &Spending,
        ranked: &[Text],
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let today = number(&s.today)?;
        let begun = number(&s.days.first()?.day)?;
        let first = match self.back() {
            Some(n) => today - n as i64 + 1,
            None => begun.min(today - 29),
        };
        let parted = matches!(self.measure, Measure::Tokens | Measure::Money);
        let top: Vec<&str> = ranked.iter().take(HUES).map(|m| &**m).collect();
        let bars = spent::bars(s, first, self.measure, if parted { &top } else { &[] });
        let most = bars.iter().map(spent::Bar::sum).fold(0., f64::max);
        let scale = draw::round_up(most);
        let wide = self.wide("bars", 560., window);
        const LEFT: f32 = 44.;
        const HIGH: f32 = 176.;
        let pitch = (wide - LEFT) / bars.len().max(1) as f32;
        let thick = (pitch - 2.).clamp(1.5, 24.);
        let inks = hues(l);
        let k = key(("usage-bars", self.range, self.measure));
        let born = self.first.unwrap_or(self.came);
        let over = self.over("bars").filter(|i| *i < bars.len());
        let wave = 260. / bars.len().max(1) as f32;
        let drawn: Vec<_> = bars
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let come = motion::after(born, 200. + i as f32 * wave, 560., Ease::Quint);
                let parts: Vec<_> = b
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(n, v)| {
                        let to = if scale > 0. {
                            (v / scale) as f32 * HIGH
                        } else {
                            0.
                        };
                        let h = motion::go_from(key((k, b.from, n)), 0., to, 480., Ease::Quint);
                        let ink = match parted {
                            true => inks[n.min(HUES)],
                            false => l.accent,
                        };
                        let ink = if over.is_some_and(|o| o != i) {
                            ink.alpha(0.5)
                        } else {
                            ink
                        };
                        (h * come, ink)
                    })
                    .collect();
                (LEFT + i as f32 * pitch + (pitch - thick) / 2., parts)
            })
            .collect();
        let (grid, lit) = (l.line, l.fg.alpha(0.05));
        let back = l.card;
        let n = bars.len();
        let plot = self
            .plot(
                "bars",
                HIGH + 24.,
                move |p, _| {
                    let i = (p.x - LEFT) / pitch;
                    (i >= 0. && (i as usize) < n).then_some(i as usize)
                },
                cx,
            )
            .paint(move |pen| {
                for part in 0..3 {
                    pen.square(LEFT, part as f32 * HIGH / 2., wide - LEFT, 1., grid, 0.)
                }
                if let Some(i) = over {
                    pen.square(LEFT + i as f32 * pitch, 0., pitch, HIGH, lit, 4.)
                }
                for (x, parts) in drawn {
                    let mut y = HIGH;
                    let last = parts.iter().rposition(|p| p.0 > 0.6);
                    for (i, (h, ink)) in parts.into_iter().enumerate() {
                        if h <= 0.6 {
                            continue;
                        }
                        y -= h;
                        // a little air between two that stand on each other
                        let air = match h {
                            h if last == Some(i) || h < 3. => 0.,
                            h if h < 9. => 1.,
                            _ => 2.,
                        };
                        if last == Some(i) {
                            pen.top(x, y, thick, h, ink, 4.)
                        } else {
                            pen.square(x, y, thick, h, ink, 0.);
                            pen.square(x, y, thick, air, back, 0.)
                        }
                    }
                }
            });
        let say = |v: f64| match self.measure {
            Measure::Money => money(v, &s.currency),
            _ => short(v),
        };
        let tags = [(0., scale), (HIGH / 2., scale / 2.)]
            .into_iter()
            .filter(|t| t.1 > 0.)
            .map(|(y, v)| tag(say(v), l).left_0().top(u((y - 9.).max(-4.))))
            .collect::<Vec<_>>();
        let each = (n as f32 / ((wide - LEFT) / 74.).max(1.)).ceil().max(1.) as usize;
        let below = bars.iter().enumerate().step_by(each).map(|(i, b)| {
            let x = LEFT + i as f32 * pitch;
            (x + 40. < wide || n == 1)
                .then(|| tag(spent::told(b.from), l).left(u(x)).top(u(HIGH + 6.)))
        });
        let tip = over.map(|i| {
            let b = &bars[i];
            let mut lines = vec![self.measure.say(b.sum(), &s.currency)];
            if parted && top.len() > 1 {
                let cfg = &self.host.read(cx).desk.config;
                let name = |n: usize| {
                    top.get(n)
                        .map_or("the others".into(), |m| names::model(cfg, m))
                };
                let parts = b.parts.iter().enumerate().filter(|p| *p.1 > 0.);
                lines.extend(parts.map(|(n, v)| format!("{}  {}", say(*v), name(n))))
            }
            Tip {
                x: LEFT + (i as f32 + 0.5) * pitch,
                y: HIGH - (b.sum() / scale.max(1e-9)) as f32 * HIGH,
                title: b.told(),
                lines,
            }
        });
        let plot = plot
            .children(tags)
            .children(below.flatten().collect::<Vec<_>>())
            .tip(tip, l);
        let what = match bars.first().map(|b| b.to - b.from) {
            Some(0) | None => "day by day",
            _ if n < 70 && bars.get(1).is_some_and(|b| b.to - b.from < 7) => "week by week",
            _ => "month by month",
        };
        Some(card(l).child(title(what, None)).child(plot))
    }
    fn models(&self, s: &Spending, ranked: &[Text], l: &Look, cx: &Context<Self>) -> Div {
        let cfg = &self.host.read(cx).desk.config;
        let mut all: Vec<_> = s.models.iter().collect();
        all.sort_by(|a, b| self.measure.of(b).total_cmp(&self.measure.of(a)));
        let sum: f64 = all.iter().map(|m| self.measure.of(m)).sum();
        let most = all.first().map_or(0., |m| self.measure.of(m));
        let inks = hues(l);
        let k = key("usage-models");
        let more = all.len().saturating_sub(7);
        let rows = all.into_iter().take(7).map(|m| {
            let n = self.measure.of(m);
            let at = ranked.iter().position(|r| *r == m.id).unwrap_or(HUES);
            let part = motion::go_from(
                key((k, &m.id)),
                0.,
                if most > 0. { (n / most) as f32 } else { 0. },
                700.,
                Ease::Quint,
            );
            let name = match &*m.id {
                "other" => "others".into(),
                id => names::model(cfg, id),
            };
            col()
                .w_full()
                .gap(u(5.))
                .child(
                    row()
                        .w_full()
                        .gap(u(8.))
                        .child(
                            div()
                                .flex_none()
                                .size(u(9.))
                                .rounded_full()
                                .bg(inks[at.min(HUES)]),
                        )
                        .child(said(name).flex_1().text_size(u(13.)))
                        .child(
                            said(self.measure.say(n, &s.currency))
                                .flex_none()
                                .text_size(u(12.))
                                .text_color(l.muted),
                        )
                        .child(
                            said(format!(
                                "{:.0}%",
                                if sum > 0. { n / sum * 100. } else { 0. }
                            ))
                            .flex_none()
                            .min_w(u(34.))
                            .text_right()
                            .text_size(u(12.)),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(u(5.))
                        .rounded_full()
                        .bg(l.fg.alpha(0.07))
                        .child(
                            div()
                                .h_full()
                                .w(relative(part.clamp(0.004, 1.)))
                                .rounded_full()
                                .bg(inks[at.min(HUES)]),
                        ),
                )
        });
        card(l)
            .child(title("the models", None))
            .child(
                col()
                    .w_full()
                    .gap(u(13.))
                    .children(rows.collect::<Vec<_>>()),
            )
            .when(more > 0, |d| {
                d.child(div().mt(u(10.)).child(quiet(format!("and {more} more"), l)))
            })
    }
    fn hours(
        &mut self,
        s: &Spending,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        const LEFT: f32 = 34.;
        const LINE: f32 = 21.;
        let wide = self.wide("hours", 500., window);
        let pitch = (wide - LEFT) / 24.;
        let n = |d: usize, h: usize| s.hours.get(d).and_then(|x| x.get(h)).copied().unwrap_or(0);
        let most = s.hours.iter().flatten().copied().max().unwrap_or(0).max(1) as f32;
        let over = self.over("hours");
        let born = self.first.unwrap_or(self.came);
        let size = pitch.min(LINE) - 2.;
        let dots: Vec<_> = (0..7 * 24)
            .map(|i| {
                let (d, h) = (i / 24, i % 24);
                let part = (n(d, h) as f32 / most).sqrt();
                let come = motion::after(
                    born,
                    300. + h as f32 * 14. + d as f32 * 24.,
                    380.,
                    Ease::Back(1.6),
                );
                let side = match part {
                    0. => 3.,
                    p => (4. + (size - 4.) * p) * come,
                };
                let ink = match part {
                    0. => l.fg.alpha(0.1),
                    p => l.accent.alpha(0.45 + 0.55 * p),
                };
                let (x, y) = (LEFT + (h as f32 + 0.5) * pitch, (d as f32 + 0.5) * LINE);
                (x - side / 2., y - side / 2., side, ink, over == Some(i))
            })
            .collect();
        let fg = l.fg;
        let tip = over.map(|i| {
            let (d, h) = (i / 24, i % 24);
            Tip {
                x: LEFT + (h as f32 + 0.5) * pitch,
                y: d as f32 * LINE,
                title: format!("{}, {h}:00 – {}:00", WEEK[d], (h + 1) % 24),
                lines: vec![Measure::Answers.say(n(d, h) as f64, "")],
            }
        });
        let by_hour: Vec<u64> = (0..24).map(|h| (0..7).map(|d| n(d, h)).sum()).collect();
        let all: u64 = by_hour.iter().sum();
        let part =
            |r: std::ops::Range<usize>| by_hour[r].iter().sum::<u64>() as f32 / all.max(1) as f32;
        let (night, morning) = (part(0..6), part(6..12));
        let (day, evening) = (part(12..18), part(18..24));
        let top = night.max(morning).max(day).max(evening);
        let who = match () {
            _ if all < 5 => "when you work",
            _ if top == night => "you work at night",
            _ if top == morning => "you work in the morning",
            _ if top == day => "you work in the afternoon",
            _ => "you work in the evening",
        };
        let plot = self
            .plot(
                "hours",
                7. * LINE + 20.,
                move |p, _| {
                    let (h, d) = ((p.x - LEFT) / pitch, p.y / LINE);
                    ((0. ..24.).contains(&h) && (0. ..7.).contains(&d))
                        .then_some(d as usize * 24 + h as usize)
                },
                cx,
            )
            .paint(move |pen| {
                for (x, y, side, ink, here) in dots {
                    pen.square(x, y, side, side, ink, side / 2.);
                    if here {
                        pen.ring(x - 2., y - 2., side + 4., side + 4., fg, side / 2. + 2.)
                    }
                }
            })
            .children((0..7).map(|d| tag(WEEK[d], l).left_0().top(u(d as f32 * LINE + 1.))))
            .children([0, 6, 12, 18].map(|h| {
                tag(format!("{h}:00"), l)
                    .left(u(LEFT + h as f32 * pitch))
                    .top(u(7. * LINE + 4.))
            }))
            .tip(tip, l);
        card(l).child(title(who, None)).child(plot)
    }
    fn places(&self, s: &Spending, l: &Look, cx: &mut Context<Self>) -> Div {
        let desk = &self.host.read(cx).desk;
        let chats = self.whose == "chats";
        let mut all: Vec<&Spent> = if chats { &s.chats } else { &s.projects }.iter().collect();
        all.sort_by(|a, b| self.measure.of(b).total_cmp(&self.measure.of(a)));
        let most = all.first().map_or(0., |x| self.measure.of(x)).max(1e-9);
        let k = key(("usage-places", self.whose));
        let rows: Vec<_> = all
            .into_iter()
            .take(6)
            .enumerate()
            .map(|(i, x)| {
                let n = self.measure.of(x);
                let name = if chats {
                    let row = desk.chats.iter().find(|c| c.id == x.chat);
                    row.map(|c| one_line(&c.title))
                        .filter(|t| !t.is_empty())
                        .unwrap_or("new chat".into())
                } else if x.path.is_empty() {
                    "without a folder".into()
                } else {
                    folder(&x.path).to_owned()
                };
                let part = motion::go_from(key((k, i)), 0., (n / most) as f32, 600., Ease::Quint);
                let id = x.chat.clone();
                div()
                    .id(("place", i))
                    .w_full()
                    .h(u(30.))
                    .relative()
                    .rounded(u(9.))
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .h_full()
                            .w(relative(part.clamp(0.01, 1.)))
                            .rounded(u(9.))
                            .bg(l.accent.alpha(0.17)),
                    )
                    .child(
                        row()
                            .absolute()
                            .inset_0()
                            .px(u(11.))
                            .gap(u(10.))
                            .child(said(name).flex_1().text_size(u(13.)))
                            .child(
                                said(self.measure.say(n, &s.currency))
                                    .flex_none()
                                    .text_size(u(12.))
                                    .text_color(l.muted),
                            ),
                    )
                    .when(chats, |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(l.fg.alpha(0.05)))
                            .on_click(cx.listener(move |u, _, w, cx| u.open(&id, w, cx)))
                    })
            })
            .collect();
        let empty = rows.is_empty();
        let which = seg(
            "whose",
            [("projects", "folders"), ("chats", "chats")],
            self.whose,
        )
        .on_pick({
            let me = cx.weak_entity();
            move |v, _, cx| {
                me.update(cx, |u, cx| {
                    u.whose = v;
                    cx.notify()
                })
                .ok();
            }
        });
        card(l)
            .child(title("where it went", Some(which.into_any_element())))
            .child(col().w_full().gap(u(6.)).children(rows))
            .when(empty, |d| d.child(quiet("nothing yet", l)))
    }
    fn purse(&self, s: &Spending, l: &Look, window: &Window, cx: &mut Context<Self>) -> Div {
        let part = s.limit.map_or(0., |n| s.month / n) as f32;
        let shown = motion::go_from(key("usage-month"), 0., part.min(1.), 800., Ease::Quint);
        let (ink, sign, word) = match part {
            p if p >= 1. => (l.danger, "alert-triangle", "· it is reached"),
            p if p >= 0.8 => (l.amber, "bell", "· it comes close"),
            _ => (l.accent, "gauge", "of it is used"),
        };
        let me = cx.weak_entity();
        let back = self.back();
        let stop = toggle("stop", s.limit.is_none() || s.stop)
            .enabled(s.limit.is_some())
            .on_flip(move |on, _, cx| {
                me.update(cx, |u, cx| {
                    let c = Command::Spending {
                        days: back,
                        month: None,
                        stop: Some(on),
                    };
                    u.host.update(cx, |h, cx| h.tell(c, cx))
                })
                .ok();
            });
        card(l)
            .w_full()
            .child(title("a limit for a month", None))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(18.))
                    .child(
                        col()
                            .flex_1()
                            .min_w(u(240.))
                            .gap(u(8.))
                            .child(row().gap(u(8.)).child(icon(sign, 16., ink)).child(said(
                                match s.limit {
                                    Some(n) => format!(
                                        "{} of {} · {:.0}% {word}",
                                        money(s.month, &s.currency),
                                        money(n, &s.currency),
                                        part * 100.
                                    ),
                                    None => format!("{} this month", money(s.month, &s.currency)),
                                },
                            )))
                            .child(
                                div()
                                    .w_full()
                                    .h(u(9.))
                                    .rounded_full()
                                    .bg(ink.alpha(0.16))
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(shown.clamp(0., 1.)))
                                            .rounded_full()
                                            .bg(ink),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w(u(150.))
                            .child(field(&self.limit, "", window, cx).h(u(40.))),
                    )
                    .child(
                        row()
                            .gap(u(9.))
                            .child(stop)
                            .child(label("nothing new begins after it").text_size(u(12.))),
                    ),
            )
    }
    /// What is special among the numbers.
    fn records(&self, s: &Spending, l: &Look, cx: &mut Context<Self>) -> Div {
        let mut all: Vec<(&'static str, String, Option<Text>)> = vec![];
        let best = s
            .days
            .iter()
            .max_by(|a, b| self.measure.of(a).total_cmp(&self.measure.of(b)))
            .filter(|d| self.measure.of(d) > 0.);
        if let Some(d) = best {
            let day = number(&d.day).map_or(String::new(), spent::told);
            let n = self.measure.say(self.measure.of(d), &s.currency);
            all.push(("star", format!("the busiest day, {day}: {n}"), None))
        }
        if s.longest > 60. {
            let chat = Some(s.longest_chat.clone()).filter(|c| !c.is_empty());
            all.push((
                "clock",
                format!("the longest answer: {}", span(s.longest)),
                chat,
            ))
        }
        if s.total.added + s.total.removed > 0 {
            let t = format!(
                "+{} −{} lines",
                grouped(s.total.added),
                grouped(s.total.removed)
            );
            all.push(("pencil", t, None))
        }
        if s.total.input > 0 {
            let part = s.total.cached as f64 / s.total.input as f64 * 100.;
            all.push(("bolt", format!("{part:.0}% came out of the cache"), None))
        }
        let there = |id: &Text| self.host.read(cx).desk.chats.iter().any(|c| c.id == *id);
        let all: Vec<_> = all
            .into_iter()
            .map(|(i, t, c)| (i, t, c.filter(there)))
            .collect();
        div()
            .flex()
            .flex_wrap()
            .gap(u(8.))
            .w_full()
            .children(all.into_iter().enumerate().map(|(i, (sign, text, chat))| {
                row()
                    .id(("record", i))
                    .h(u(34.))
                    .px(u(13.))
                    .gap(u(8.))
                    .rounded_full()
                    .bg(l.card)
                    .child(icon(sign, 15., l.accent))
                    .child(said(text).text_size(u(12.)))
                    .when_some(chat, |d, chat| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(l.control))
                            .on_click(cx.listener(move |u, _, w, cx| u.open(&chat, w, cx)))
                    })
            }))
    }
    fn notes(s: &Spending, l: &Look) -> Option<Div> {
        let mut all = vec![];
        if s.guessed > 0 {
            all.push(format!(
                "{} are counted by the public price of the model, because the server does not say its own.",
                Measure::Answers.say(s.guessed as f64, "")
            ))
        }
        if s.unpriced > 0 {
            all.push(format!(
                "{} have no price that is known.",
                Measure::Answers.say(s.unpriced as f64, "")
            ))
        }
        (!all.is_empty()).then(|| div().w_full().px(u(6.)).child(quiet(all.join(" "), l)))
    }
}
const WEEK: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A small word in a picture.
fn tag(text: impl Into<SharedString>, l: &Look) -> Div {
    said(text)
        .absolute()
        .whitespace_nowrap()
        .text_size(u(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(l.muted)
}
fn title(text: impl Into<SharedString>, end: Option<AnyElement>) -> Div {
    row()
        .w_full()
        .min_h(u(34.))
        .mb(u(10.))
        .gap(u(10.))
        .child(
            label(text)
                .flex_1()
                .min_w_0()
                .text_size(u(15.))
                .font_weight(FontWeight::BOLD),
        )
        .children(end)
}

impl Render for Usage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let s = self.host.read(cx).desk.spending.clone();
        let room = crate::frame::room(window).0 - 48.;
        let wide = room.min(1240.);
        let slim = wide < 820.;
        let born = self.first.unwrap_or(self.came);
        let shows = |i: usize, d: Div| arrive(born).index(i).from(22.).wrap(d).into_any_element();
        let mut body = vec![];
        let mut since = String::new();
        match &s {
            Some(s) if s.total.answers > 0 || !s.days.is_empty() => {
                let ranked = Self::ranked(s);
                if let Some(d) = s.days.first().and_then(|d| number(&d.day)) {
                    let (y, _, _) = spent::date(d);
                    since = format!("since {} {y}", spent::told(d))
                }
                body.push(shows(0, self.heroes(s, slim, &l)));
                body.extend(self.year(s, &l, window, cx).map(|d| shows(1, d)));
                body.extend(self.shelf(s, &l, window, cx).map(|d| shows(2, d)));
                let pair = |a: Option<Div>, b: Div| {
                    let both = div()
                        .flex()
                        .gap(u(12.))
                        .w_full()
                        .when(slim, |d| d.flex_col());
                    let half = |d: Div, part: f32| match slim {
                        true => d.w_full(),
                        false => d
                            .flex_grow(part)
                            .flex_shrink(1.)
                            .flex_basis(px(0.))
                            .min_w_0(),
                    };
                    both.children(a.map(|a| half(a, 1.6))).child(half(b, 1.))
                };
                let bars = self.bars(s, &ranked, &l, window, cx);
                body.push(shows(3, pair(bars, self.models(s, &ranked, &l, cx))));
                let hours = self.hours(s, &l, window, cx);
                body.push(shows(4, pair(Some(hours), self.places(s, &l, cx))));
                body.push(shows(5, self.records(s, &l, cx)));
                body.push(shows(6, self.purse(s, &l, window, cx)));
                body.extend(Self::notes(s, &l).map(|d| shows(7, d)))
            }
            Some(_) => body.push(
                col()
                    .w_full()
                    .pt(u(120.))
                    .items_center()
                    .gap(u(12.))
                    .child(icon("gauge", 40., l.accent))
                    .child(label("nothing was asked yet").text_size(u(16.)))
                    .into_any_element(),
            ),
            None => {}
        }
        let me = cx.weak_entity();
        let range = seg("range", RANGES, self.range).on_pick(move |v, _, cx| {
            me.update(cx, |u, cx| {
                u.range = v;
                u.over = None;
                u.ask(cx);
                cx.notify()
            })
            .ok();
        });
        let me = cx.weak_entity();
        let by = seg("measure", Measure::ALL, self.measure.name()).on_pick(move |v, _, cx| {
            me.update(cx, |u, cx| {
                u.measure = Measure::named(v);
                cx.notify()
            })
            .ok();
        });
        let picks = row().flex_wrap().gap(u(12.)).child(by).child(range);
        let (beside, below) = match slim {
            true => (None, Some(picks.w(u(wide)).flex_none().mb(u(14.)))),
            false => (Some(picks.flex_none()), None),
        };
        let top = if crate::frame::LIGHTS > 0. { 30. } else { 0. };
        div()
            .size_full()
            .relative()
            .occlude()
            .track_focus(&self.focus)
            .key_context("Usage")
            .child(crate::frame::handle())
            .child(
                col()
                    .size_full()
                    .items_center()
                    .px(u(24.))
                    .pt(u(20. + top))
                    .child(
                        row()
                            .w(u(wide))
                            .flex_none()
                            .mb(u(14.))
                            .gap(u(12.))
                            .child(
                                col()
                                    .flex_1()
                                    .min_w_0()
                                    .pl(u(4.))
                                    .child(
                                        label("what was used")
                                            .text_size(u(27.))
                                            .font_weight(FontWeight::BOLD),
                                    )
                                    .child(
                                        swap("since", since, l.muted)
                                            .size(13.)
                                            .weight(FontWeight::SEMIBOLD),
                                    ),
                            )
                            .children(beside)
                            .child(
                                btn("shut")
                                    .square(42.)
                                    .base(l.card)
                                    .icon("x", 20.)
                                    .turns(90.)
                                    .about("back to the chat")
                                    .on_click(cx.listener(|u, _, w, cx| {
                                        u.page(w, cx, |p, w, cx| p.uncover(w, cx))
                                    })),
                            ),
                    )
                    .children(below)
                    .child(
                        div().flex_1().min_h_0().w_full().child(scroller(
                            "usage",
                            &self.roll,
                            l.under(l.panel),
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .child(col().w(u(wide)).pb(u(28.)).gap(u(12.)).children(body)),
                            window,
                        )),
                    ),
            )
    }
}
