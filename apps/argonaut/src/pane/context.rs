//! What the next request takes along, how much room there is, and what this chat has used so far.
use std::collections::HashSet;

use argonaut_client::{
    Compacting,
    protocol::{Command, Cost, Inspection, Layer, Tokens, Usage, View, Weight},
    words::{count, one_line, price},
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    motion::{self, Ease, key},
    prose::prose,
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::hands::Hands;

/// What a request is made of, and how strong its part of the bar is.
const KINDS: [(&str, &str, f32); 7] = [
    ("history", "the talk", 1.),
    ("results", "results of tools", 0.75),
    ("attachments", "files", 0.58),
    ("prompt", "your message", 0.44),
    ("instructions", "instructions", 0.32),
    ("tools", "tools", 0.22),
    ("protocol", "wrapping", 0.12),
];
/// A line of numbers: what, how much, and which file can be left out.
type Fact = (String, String, Option<u64>);

pub struct Context_ {
    to: Hands,
    focus: FocusHandle,
    keep: Entity<Area>,
    limit: Entity<Area>,
    digest: Roll,
    open: HashSet<&'static str>,
    _subs: Vec<Subscription>,
}
impl Focusable for Context_ {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
fn short(n: Option<u64>) -> String {
    n.map_or("?".into(), count)
}
fn told(v: &View, what: &str) -> String {
    let by = if &*v.method == "model" {
        let cost = price(v.spent.as_ref().and_then(|s| s.cost.as_ref()));
        let cost = if cost.is_empty() {
            cost
        } else {
            format!(" for {cost}")
        };
        format!(", by {}{cost}", v.model)
    } else {
        String::new()
    };
    format!(
        "{} messages and {} results {what}{by}",
        v.covered, v.results
    )
}
/// How much of a piece the model still sees: a word for it, and the part of a full bar.
fn kept(level: u64) -> (&'static str, f32) {
    match level {
        0 => ("whole", 1.),
        1 => ("in short", 0.5),
        2 => ("one line", 0.18),
        _ => ("left out", 0.),
    }
}
/// So many pieces are shown by name. The older ones are the smallest anyway.
const PIECES: usize = 7;
/// How full it is. Nothing when nobody knows.
pub fn part(w: Option<&Weight>) -> Option<f32> {
    let w = w?;
    let (all, now) = (w.usable.filter(|n| *n > 0)?, w.estimate?);
    Some(now as f32 / all as f32)
}
fn percent(part: Option<f32>) -> String {
    match part {
        None => "–".into(),
        Some(p) if p > 0. && p < 0.01 => "<1%".into(),
        Some(p) => format!("{:.0}%", p * 100.),
    }
}
/// What this chat has read and written so far.
fn used(i: &Inspection) -> Vec<Fact> {
    let Some(u) = &i.usage else { return vec![] };
    let row = |name: &str, t: Option<&Tokens>, cost: Option<&Cost>| {
        let paid = cost
            .and_then(|c| Some(format!(", {} {}", c.amount.as_ref()?, c.currency)))
            .unwrap_or_default();
        (t.is_some() || cost.is_some()).then(|| {
            let (read, wrote) = (t.and_then(|t| t.input), t.and_then(|t| t.output));
            let text = format!("{} read, {} written{paid}", short(read), short(wrote));
            (name.to_owned(), text, None)
        })
    };
    let all = |name: &str, u: &Option<Usage>| {
        let u = u.as_ref()?;
        row(name, u.reported.as_ref(), u.cost.as_ref())
    };
    let last = u
        .run
        .as_ref()
        .and_then(|r| r.last.as_ref())
        .and_then(|l| row("last answer", l.usage.as_ref(), None));
    let mut out: Vec<Fact> = [
        last,
        all("last run", &u.run),
        all("all of the chat", &u.conversation),
        all("titles, retelling", &u.service),
        all("quick actions", &u.quick),
    ]
    .into_iter()
    .flatten()
    .collect();
    let Some(chat) = &u.conversation else {
        return out;
    };
    if let Some(hit) = chat.cache_hit_ratio {
        let saved = chat
            .cost
            .as_ref()
            .and_then(|c| Some(format!(", {} {} saved", c.savings.as_ref()?, c.currency)))
            .unwrap_or_default();
        out.push((
            "from the cache".into(),
            format!("{:.0}%{saved}", hit * 100.),
            None,
        ))
    }
    if chat.searches > 0 {
        let text = format!("{}, the server has its own price for them", chat.searches);
        out.push(("searches".into(), text, None))
    }
    if let Some(n) = chat
        .reported
        .as_ref()
        .and_then(|t| t.reasoning)
        .filter(|n| *n > 0)
    {
        out.push(("reasoning".into(), format!("{} tokens", count(n)), None))
    }
    out
}
fn along(i: &Inspection) -> Vec<Fact> {
    let from = i.sources.len().saturating_sub(40);
    i.sources[from..]
        .iter()
        .map(|s| {
            let size = s.size.map(|n| format!("{} bytes", count(n)));
            let text = [Some(s.status.to_string()), size, Some(s.reason.to_string())];
            let text: Vec<_> = text
                .into_iter()
                .flatten()
                .filter(|t| !t.is_empty())
                .collect();
            (s.name.to_string(), text.join(", "), s.index)
        })
        .collect()
}
fn itself(i: &Inspection) -> Vec<Fact> {
    let or = |t: &str, or: &str| {
        if t.is_empty() {
            or.to_owned()
        } else {
            t.to_owned()
        }
    };
    let w = i.context.as_ref();
    let model = w.map_or("?".into(), |w| format!("{}/{}", w.provider, w.model));
    let mut out = vec![
        ("model".into(), model, None),
        ("goes to".into(), or(&i.destination, "?"), None),
        ("mode".into(), or(&i.mode, "chat"), None),
        (
            "effort".into(),
            or(&i.effort.0.sent, "server default"),
            None,
        ),
    ];
    if let Some(p) = w.and_then(|w| w.pricing.as_ref()) {
        let text = format!("{} in, {} out {}", p.input, p.output, p.currency);
        out.push(("price, a million".into(), text, None))
    }
    if !i.tools.is_empty() {
        let names: Vec<_> = i.tools.iter().map(|t| &*t.name).collect();
        out.push(("tools".into(), names.join(", "), None))
    }
    if !i.guidance.is_empty() {
        out.push(("guidance".into(), i.guidance.to_string(), None))
    }
    out
}

impl Context_ {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keep = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("what must stay, if anything")
        });
        let limit = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("tokens, for example 200000")
        });
        // as long as this is open the server counts, not this computer
        to.act(cx, |t, d, _| {
            t.exact = true;
            t.inspect(d)
        });
        let owner = to
            .talk(cx)
            .and_then(|t| t.counted.as_ref()?.context.as_ref()?.owner_input);
        if let Some(n) = owner {
            limit.update(cx, |a, cx| a.set(&n.to_string(), cx))
        }
        let _subs = vec![
            cx.observe(&to.host, |_, _, cx| cx.notify()),
            cx.on_release(|c, cx| {
                c.to.act(cx, |t, _, _| t.exact = false);
            }),
            cx.subscribe_in(&keep, window, |c, _, e, window, cx| match e {
                AreaEvent::Submit => c.shorten(Compacting::Local, cx),
                AreaEvent::Escape => done(&c.to, window, cx),
                _ => cx.notify(),
            }),
            cx.subscribe_in(&limit, window, |c, _, e, window, cx| match e {
                AreaEvent::Submit => c.set_limit(cx),
                AreaEvent::Escape => done(&c.to, window, cx),
                _ => cx.notify(),
            }),
        ];
        Self {
            to,
            focus: cx.focus_handle(),
            keep,
            limit,
            digest: Roll::default(),
            open: HashSet::new(),
            _subs,
        }
    }
    fn shorten(&mut self, by: Compacting, cx: &mut Context<Self>) {
        let keep = self.keep.read(cx).text().to_owned();
        self.to.act(cx, |t, d, _| t.compact(&keep, by, d));
    }
    fn typed(&self, cx: &App) -> Option<u64> {
        let n = self.limit.read(cx).text().trim().parse().ok()?;
        (1..1_000_000_000).contains(&n).then_some(n)
    }
    fn set_limit(&mut self, cx: &mut Context<Self>) {
        if let Some(n) = self.typed(cx) {
            self.to.act(cx, |t, d, _| t.set_input_limit(Some(n), d));
        }
    }

    // ── how it looks ──
    fn head(&self, i: Option<&Inspection>, l: &Look) -> Div {
        let w = i.and_then(|i| i.context.as_ref());
        let part = part(w);
        let size = match (i, w) {
            (None, _) => "counting".into(),
            (Some(i), _) if !i.error.is_empty() => "not counted".into(),
            (_, Some(w)) if w.estimate.is_some() => format!(
                "{}{} tokens",
                if &*w.method == "counted" { "" } else { "~" },
                short(w.estimate)
            ),
            _ => "with media".into(),
        };
        let room = match (
            i,
            w.and_then(|w| w.usable.filter(|n| *n > 0).map(|n| (w, n))),
        ) {
            (Some(i), _) if !i.error.is_empty() => i.error.to_string(),
            (_, Some((w, n))) => format!(
                "of {} that fit{}",
                count(n),
                match &*w.limit_source {
                    "estimate" => ", by what is known of this model",
                    "owner" => ", as you have set it",
                    _ => "",
                }
            ),
            _ => "the server does not say how much this model can take".into(),
        };
        let cost = w.filter(|_| i.is_some_and(|i| !i.partial)).and_then(|w| {
            let currency = w.pricing.as_ref().map(|p| p.currency.to_string());
            let n = w.estimated_input_cost.as_ref()?;
            Some(format!(
                "about {n} {} to send",
                currency.unwrap_or_default()
            ))
        });
        let ink = if part.is_some_and(|p| p > 0.8) {
            l.danger
        } else {
            l.accent
        };
        row()
            .w_full()
            .h(u(92.))
            .gap(u(18.))
            .child(
                div()
                    .size(u(88.))
                    .ml(u(2.))
                    .flex_none()
                    .relative()
                    .child(ring("dial", part.unwrap_or(0.), 88.).thick(8.).ink(ink))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(u(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(percent(part)),
                    ),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(u(2.))
                    .child(swap("size", size, l.fg).size(17.).weight(FontWeight::BOLD))
                    .child(quiet(room.to_lowercase(), l).line_clamp(3))
                    .children(cost.map(|c| quiet(c, l))),
            )
    }
    /// What it is made of.
    fn made(&self, w: &Weight, l: &Look) -> Div {
        let size = |name: &str| w.breakdown_bytes.get(name).copied().unwrap_or(0) as f32;
        let all = w.breakdown_bytes.values().sum::<u64>().max(1) as f32;
        let k = key(("made", self.to.host.entity_id()));
        let bar = KINDS
            .iter()
            .filter(|k| size(k.0) > 0.)
            .map(|(name, _, force)| {
                let part = motion::go(key((k, name)), size(name) / all, 500., Ease::Quint);
                div()
                    .h(u(12.))
                    .min_w(u(3.))
                    .flex_basis(relative(part))
                    .flex_shrink_1()
                    .rounded(u(4.))
                    .bg(l.accent.alpha(*force))
            });
        let words = KINDS
            .iter()
            .filter(|k| size(k.0) / all >= 0.01)
            .map(|(name, text, force)| {
                row()
                    .gap(u(6.))
                    .pr(u(10.))
                    .child(div().size(u(9.)).rounded(u(3.)).bg(l.accent.alpha(*force)))
                    .child(
                        label(format!("{text} {:.0}%", size(name) / all * 100.))
                            .text_size(u(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    )
            });
        col()
            .w_full()
            .gap(u(9.))
            .child(row().w_full().gap(u(2.)).children(bar))
            .child(div().flex().flex_wrap().gap(u(4.)).children(words))
    }
    /// The earlier part made shorter: it is shown before it is done, and it can be taken back.
    fn shorter(
        &self,
        i: Option<&Inspection>,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let d = &self.to.host.read(cx).desk;
        let t = d.talk(self.to.id)?;
        if t.current.is_empty() {
            return None;
        }
        let (offer, view) = (t.compaction.clone(), i.and_then(|i| i.view.clone()));
        let ready = offer.clone().filter(|o| !o.id.is_empty());
        let (waits, ahead) = (i.map_or(0, |i| i.ready), t.tells_ahead(d));
        let (busy, works, teller) = (t.busy(d), t.compacting, t.teller(d));
        let (own, auto) = (t.compact_own.clone(), &*d.compact_mode != "manual");
        let by_model = &*d.compact_mode == "auto";
        let title = match (&ready, &view) {
            (Some(o), _) => format!("~{} → ~{} tokens", count(o.before), count(o.after)),
            (_, Some(v)) if !v.layers.is_empty() => "the earlier part is told in pieces".into(),
            (_, Some(_)) => "the earlier part is shortened".into(),
            _ => "shorten the earlier part".into(),
        };
        let about = match (&offer, &ready, &view) {
            (Some(o), _, _) if !o.error.is_empty() => o.error.to_string(),
            (_, Some(o), _) => told(o, "become notes"),
            (_, _, Some(v)) => {
                format!("{}. the chat keeps all of it", told(v, "went into notes"))
            }
            _ if waits == 1 => "one piece is told already and waits until room gets short".into(),
            _ if waits > 1 => {
                format!("{waits} pieces are told already and wait until room gets short")
            }
            _ => "the chat keeps all of it, and it can be taken back".into(),
        };
        let layers = view.iter().filter(|_| ready.is_none());
        let layers = layers.flat_map(|v| &v.layers).collect::<Vec<_>>();
        let layers = (!layers.is_empty()).then(|| self.pieces(&layers, l));
        let digest = offer
            .as_ref()
            .filter(|o| !o.digest.is_empty())
            .map(|o| o.digest.to_string());
        let works = works.map(|by| match by {
            Compacting::Model => format!("{teller} reads and retells"),
            Compacting::Local => "looking what can go".into(),
        });
        let free = offer.is_none() && works.is_none();
        let itself = match () {
            _ if !own.is_empty() => format!("by itself: as the profile says, {own}"),
            _ if by_model && ahead => format!("by itself: {teller} tells it ahead, in pieces"),
            _ if by_model => format!("{teller} does it by itself at 80%"),
            _ => "by itself when room gets short".into(),
        };
        let digest = digest.map(|text| {
            div()
                .w_full()
                .h(u(150.))
                .rounded(u(l.round(12.)))
                .bg(l.control)
                .p(u(10.))
                .child(scroller(
                    "digest",
                    &self.digest,
                    l.under(l.control),
                    prose("digest-text", text, false).size(12.),
                    window,
                ))
        });
        let keep = free.then(|| field(&self.keep, "", window, cx).h(u(38.)));
        let to = self.to.clone();
        let does = |f: fn(&mut argonaut_client::Talk, &mut argonaut_client::Shared)| {
            to.does(move |t, d, _| f(t, d))
        };
        let shorten = |by| cx.listener(move |c, _: &ClickEvent, _, cx| c.shorten(by, cx));
        let acts = div()
            .flex()
            .flex_wrap()
            .gap(u(6.))
            .when(ready.is_none() && works.is_none(), |d| {
                d.child(
                    btn("retell")
                        .icon("sparkles", 15.)
                        .text(format!("let {teller} retell it"))
                        .about(format!("let {teller} retell it, paid"))
                        .enabled(!busy)
                        .on_click(shorten(Compacting::Model)),
                )
                .child(
                    btn("cut")
                        .bare()
                        .text("cut it, free")
                        .enabled(!busy)
                        .on_click(shorten(Compacting::Local)),
                )
            })
            .when(ready.is_some(), |d| {
                d.child(
                    btn("apply")
                        .selected(true)
                        .text("shorten it")
                        .on_click(does(|t, d| t.apply_compact(d))),
                )
            })
            .when(offer.is_some(), |d| {
                d.child(
                    btn("leave")
                        .bare()
                        .text("leave it")
                        .on_click(does(|t, _| t.compaction = None)),
                )
            })
            .when(free && view.is_some(), |d| {
                d.child(
                    btn("undo")
                        .bare()
                        .icon("arrow-back-up", 15.)
                        .text("take it back")
                        .on_click(does(|t, d| {
                            d.tell(Command::CompactUndo {
                                chat: t.current.clone(),
                            })
                        })),
                )
            });
        let switch = {
            let to = self.to.clone();
            toggle("itself", auto)
                .enabled(own.is_empty())
                .on_flip(move |on, _, cx| {
                    let mode = if on { "auto" } else { "manual" };
                    to.tell(Command::CompactMode { mode: mode.into() }, cx)
                })
        };
        Some(
            col()
                .w_full()
                .px(u(14.))
                .py(u(12.))
                .gap(u(10.))
                .rounded(u(l.round(18.)))
                .bg(l.card)
                .child(
                    col()
                        .child(label(title).text_size(u(14.)))
                        .child(quiet(about, l)),
                )
                .children(works.map(|w| {
                    row()
                        .gap(u(9.))
                        .child(mark("works", Kind::Run))
                        .child(line().text_color(l.fg).child(shine(w, true, l.fg, cx)))
                }))
                .children(layers)
                .children(keep)
                .children(digest)
                .child(acts)
                .child(
                    row()
                        .w_full()
                        .h(u(30.))
                        .gap(u(12.))
                        .child(label(itself).flex_1().text_size(u(12.)).text_color(l.muted))
                        .child(switch),
                ),
        )
    }
    /// What the model knows of the earlier part: the older and the lighter, the less.
    fn pieces(&self, all: &[&Layer], l: &Look) -> Div {
        let older = all.len().saturating_sub(PIECES);
        let k = key(("piece", self.to.host.entity_id()));
        let rows = all[older..].iter().map(|p| {
            let (word, part) = kept(p.level);
            let part = motion::go(key((k, &*p.id)), part, 600., Ease::Quint);
            let force = [0.4, 0.7, 1.][(p.weight.clamp(1, 3) - 1) as usize];
            row()
                .w_full()
                .h(u(24.))
                .gap(u(9.))
                .child(
                    div()
                        .flex_none()
                        .w(u(26.))
                        .h(u(6.))
                        .rounded(u(3.))
                        .bg(l.control)
                        .child(
                            div()
                                .h_full()
                                .w(relative(part))
                                .rounded(u(3.))
                                .bg(l.accent.alpha(force)),
                        ),
                )
                .child(
                    said(one_line(&p.title))
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(u(12.)),
                )
                .child(
                    label(word)
                        .flex_none()
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
        });
        col()
            .w_full()
            .when(older > 0, |d| {
                d.child(quiet(format!("{older} older ones, smaller still"), l).pb(u(4.)))
            })
            .children(rows)
    }
    /// One more thing to look at: its name, and under it the numbers.
    fn more(
        &self,
        title: &'static str,
        body: impl IntoElement,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self.open.contains(title);
        let part = motion::turn(
            key(("more", title, cx.entity_id())),
            open,
            280.,
            Ease::Quint,
        );
        let head = tile(
            title,
            Tile::new(transparent_black(), l.round(11.)),
            window,
            cx,
            |d, _| {
                d.flex()
                    .items_center()
                    .pl(u(8.))
                    .pr(u(9.))
                    .child(label(title).flex_1())
                    .child(icon_as("chevron-right", 14., l.muted, 1., 90. * part))
            },
        );
        col()
            .w_full()
            .child(
                reached(head, l.round(11.), l)
                    .w_full()
                    .h(u(34.))
                    .on_click(cx.listener(move |c, _, _, cx| {
                        if !c.open.remove(title) {
                            c.open.insert(title);
                        }
                        cx.notify()
                    })),
            )
            .when(part > 0., |d| {
                d.child(unfold(
                    (title, "body".len()),
                    part,
                    div().w_full().px(u(8.)).pt(u(2.)).child(body),
                ))
            })
    }
    fn facts(&self, rows: Vec<Fact>, l: &Look) -> Div {
        col().w_full().children(
            rows.into_iter()
                .enumerate()
                .map(|(n, (what, text, index))| {
                    let to = self.to.clone();
                    div()
                        .w_full()
                        .flex()
                        .items_start()
                        .min_h(u(24.))
                        .pb(u(6.))
                        .gap(u(8.))
                        .child(
                            said(one_line(&what))
                                .text_ellipsis_middle()
                                .flex_none()
                                .w(u(108.))
                                .text_size(u(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(l.muted),
                        )
                        .child(quiet(text, l).flex_1().text_color(l.fg).line_clamp(14))
                        .children(index.map(|index| {
                            btn(("drop", n))
                                .square(24.)
                                .bare()
                                .icon("x", 14.)
                                .about("leave it out")
                                .on_click(to.does(move |t, d, now| {
                                    if let Some(path) = t.files.get(index as usize).cloned() {
                                        t.remove(&path, d, now)
                                    }
                                }))
                        }))
                }),
        )
    }
}
impl Render for Context_ {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let i = self.to.talk(cx).and_then(|t| t.counted.clone());
        let i = i.as_deref();
        let w = i.and_then(|i| i.context.as_ref());
        let mut all = col().w_full();
        let mut add = |title, rows: Vec<Fact>, window: &mut Window, cx: &mut Context<Self>| {
            if !rows.is_empty() {
                let body = self.facts(rows, &l);
                let more = self.more(title, body, &l, window, cx);
                all = std::mem::replace(&mut all, div()).child(more)
            }
        };
        if let Some(i) = i {
            add("what this chat has used", used(i), window, cx);
            add("files and results that go along", along(i), window, cx);
            add("the request itself", itself(i), window, cx)
        }
        let owned = w.and_then(|w| w.owner_input).is_some();
        let asks = i.is_some_and(|i| !i.route.is_empty())
            && w.is_some_and(|w| &*w.limit_source != "catalog");
        if asks {
            let can = self.typed(cx).is_some();
            let body = row()
                .gap(u(6.))
                .pb(u(6.))
                .child(field(&self.limit, "", window, cx).h(u(38.)).w(u(170.)))
                .child(
                    btn("set")
                        .high(38.)
                        .text("set")
                        .enabled(can)
                        .on_click(cx.listener(|c, _, _, cx| c.set_limit(cx))),
                )
                .when(owned, |d| {
                    d.child(
                        btn("forget")
                            .high(38.)
                            .bare()
                            .text("forget")
                            .on_click(self.to.does(|t, d, _| t.set_input_limit(None, d))),
                    )
                });
            let more = self.more("how much this model can take", body, &l, window, cx);
            all = all.child(more)
        }
        let shorter = self.shorter(i, &l, window, cx);
        let page = self.to.page.clone();
        let whole = btn("usage")
            .bare()
            .icon("gauge", 16.)
            .text("what all chats have used")
            .on_click(move |_, w, cx| {
                let page = page.clone();
                w.defer(cx, move |w, cx| {
                    page.update(cx, |p, cx| {
                        p.close_pane(cx);
                        p.command("spent", "", w, cx)
                    })
                    .ok();
                })
            });
        col()
            .w_full()
            .gap(u(14.))
            .track_focus(&self.focus)
            .child(self.head(i, &l))
            .children(w.map(|w| self.made(w, &l)))
            .children(shorter)
            .child(all)
            .child(row().child(whole))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_piece_gets_smaller_with_each_level() {
        let parts: Vec<_> = (0..5).map(|n| kept(n).1).collect();
        assert!(parts.windows(2).all(|w| w[0] > w[1] || w == [0., 0.]));
    }
    #[test]
    fn it_is_said_how_full_it_is() {
        let w = Weight {
            usable: Some(1000),
            estimate: Some(4),
            ..Default::default()
        };
        assert_eq!(percent(part(Some(&w))), "<1%");
        assert_eq!(percent(Some(0.424)), "42%");
        assert_eq!(percent(part(Some(&Weight::default()))), "–");
    }
}
