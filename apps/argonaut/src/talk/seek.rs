//! Words in the talk: a field over it, a light on every place that has them, and from one to the next. What the steps
//! have printed is looked through as well, though most of it is not here until a step is opened.
use std::{
    cell::RefCell,
    collections::HashMap,
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use argonaut_client::protocol::{Command, Part, Sought, Text, seek::places};
use argonaut_ui::{
    area::{Area, AreaEvent},
    motion::{Ease, key},
    prose::plain,
    words::{self, Places, Spot},
    *,
};
use gpui::{prelude::*, *};
use serde_json::Value;

use crate::{
    column::Column,
    talk::{
        lag::MOST,
        rows::{Is, Row, RowKey},
        step,
    },
};

/// What one line of the talk says.
#[derive(Clone, Default)]
struct Texts {
    /// what its own line says. All of it is one place, because nothing in there can be lit
    head: Vec<Text>,
    /// texts that are lit, in the order they are drawn
    body: Vec<Text>,
    /// the step whose output is not here
    far: Option<Text>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hit {
    row: usize,
    /// which one of the lit places of this line; nothing when it is the line itself
    n: Option<usize>,
    /// where it stands in the line, to find the next one when the words change
    at: (usize, usize),
}
pub struct Seek {
    area: Entity<Area>,
    _hears: Subscription,
    open: bool,
    /// how much of it is there, 0 to 1
    shown: f32,
    words: String,
    /// by the line, and for which version of it
    texts: HashMap<RowKey, ((usize, usize), Texts)>,
    hits: Vec<Hit>,
    at: usize,
    since: Instant,
    places: Places,
    /// the place is being brought into view, and since when it is seen
    brings: Option<Option<Instant>>,
    /// what was opened only to show a place in it
    opened: Option<(RowKey, &'static str)>,
    /// the engine was asked for these words, when so many steps were not here
    asked: (String, usize),
    ask: Option<Task<()>>,
    said: Option<Arc<Sought>>,
}
/// The talk moves up or down by this much.
pub struct Glide {
    at: Instant,
    by: f32,
    gone: f32,
}
impl Glide {
    pub fn by(by: Pixels) -> Self {
        Self {
            at: motion::now(),
            by: by.into(),
            gone: 0.,
        }
    }
}

fn strings(v: &Value, out: &mut Vec<Text>) {
    match v {
        Value::String(s) => out.push(s.as_str().into()),
        Value::Array(a) => a.iter().for_each(|v| strings(v, out)),
        Value::Object(o) => o.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}
fn texts(r: &Row, whole: Option<&Arc<Part>>) -> Texts {
    let mut t = Texts::default();
    let all = |p: &Part| p.text.clone();
    match (&r.part, r.is) {
        (_, Is::Ask) if r.message.auto => {}
        (_, Is::Ask) => t.body.push(r.message.text.clone()),
        (Some(p), Is::Text) => t.body = plain(&all(p)).into_iter().map(Into::into).collect(),
        (Some(p), Is::Thought) => t.body.push(all(p).trim().into()),
        (Some(p), Is::Step) => {
            (t.head, t.body) = step::texts(p, whole, r.mine());
            t.far = (p.lazy && whole.is_none()).then(|| p.id.clone())
        }
        (Some(p), Is::Receipt | Is::Helpers) => {
            strings(&p.args, &mut t.head);
            t.head.push(p.output.clone())
        }
        _ => {}
    }
    if r.tail && !r.mine() && !r.message.error.is_empty() {
        t.body.push(r.message.error.clone())
    }
    t
}
/// All the places in one line. `far`: so many are in the output that is not here.
fn hits(row: usize, t: &Texts, words: &str, far: usize, out: &mut Vec<Hit>) {
    if t.head.iter().any(|h| !places(h, words).is_empty()) {
        out.push(Hit {
            row,
            n: None,
            at: (0, 0),
        })
    }
    let before = out.len();
    for (i, text) in t.body.iter().enumerate() {
        for r in places(text, words) {
            out.push(Hit {
                row,
                n: Some(out.len() - before),
                at: (i + 1, r.start),
            })
        }
    }
    for i in 0..far {
        out.push(Hit {
            row,
            n: Some(out.len() - before),
            at: (t.body.len() + 1, i),
        })
    }
}
/// It remembers where the words are in the texts that are drawn again and again.
fn remembers(words: String) -> Places {
    let done: RefCell<HashMap<u64, Rc<Vec<Range<usize>>>>> = RefCell::default();
    Rc::new(move |text| {
        let mut done = done.borrow_mut();
        if done.len() > 600 {
            done.clear()
        }
        done.entry(key(text))
            .or_insert_with(|| Rc::new(places(text, &words)))
            .clone()
    })
}

impl Column {
    /// The field comes, with the words that are selected if there are any.
    pub fn seek(&mut self, words: &str, window: &mut Window, cx: &mut Context<Self>) {
        let picked = words::selected(cx).filter(|t| !t.contains('\n') && t.len() < 120);
        let words = match words {
            "" => picked.unwrap_or_default(),
            w => w.to_owned(),
        };
        if self.seek.is_none() {
            let hint = "find in this chat";
            let area = cx.new(|cx| Area::new(window, cx).line().hinted(hint));
            let hears = cx.subscribe(&area, |c, _, e, cx| match e {
                AreaEvent::Changed => c.seek_typed(cx),
                _ => cx.notify(),
            });
            self.seek = Some(Seek {
                area,
                _hears: hears,
                open: true,
                shown: 0.,
                words: String::new(),
                texts: HashMap::new(),
                hits: vec![],
                at: 0,
                since: motion::now(),
                places: remembers(String::new()),
                brings: None,
                opened: None,
                asked: Default::default(),
                ask: None,
                said: None,
            })
        }
        let Some(s) = &mut self.seek else { return };
        s.open = true;
        let area = s.area.clone();
        let focus = area.focus_handle(cx);
        window.focus(&focus, cx);
        area.update(cx, |a, cx| {
            if !words.is_empty() {
                a.set(&words, cx)
            }
            a.pick_all(cx)
        });
        self.seek_typed(cx)
    }
    pub fn seeks(&self) -> bool {
        self.seek.as_ref().is_some_and(|s| s.open)
    }
    pub fn unseek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(s) = &mut self.seek {
            s.open = false;
            s.brings = None
        }
        self.focus_in(window, cx);
        cx.notify()
    }
    fn seek_typed(&mut self, cx: &mut Context<Self>) {
        let (row, low) = (self.list.logical_scroll_top().item_ix, self.at_end());
        let Some(s) = &mut self.seek else { return };
        let new = s.area.read(cx).text().trim().to_owned();
        if new == s.words {
            return cx.notify();
        }
        // from the place that is looked at, or from what is seen; at the end of the talk the last one is the closest
        let from = match s.hits.get(s.at) {
            Some(h) => Some((h.row, h.at)),
            None if low => None,
            None => Some((row, (0, 0))),
        };
        s.places = remembers(new.clone());
        s.words = new;
        self.count(cx);
        let Some(s) = &mut self.seek else { return };
        let next = from.and_then(|f| s.hits.iter().position(|h| (h.row, h.at) >= f));
        if let Some(i) = next.or(s.hits.len().checked_sub(1)) {
            self.show_hit(i, cx)
        }
        cx.notify()
    }
    fn at_end(&self) -> bool {
        self.list.is_following_tail() || self.list.is_scrolled_to_end().unwrap_or(true)
    }
    /// The talk has changed, or the engine has said what is in the steps.
    pub fn follow_seek(&mut self, changed: bool, cx: &mut Context<Self>) {
        let said = self.talk(cx).and_then(|t| t.sought.clone());
        let Some(s) = &mut self.seek else { return };
        let same = match (&s.said, &said) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same && !changed || s.words.is_empty() {
            return;
        }
        s.said = said;
        let first = s.hits.is_empty();
        self.count(cx);
        // the only places are in what was printed, and that is known now
        if first && let Some(n) = self.seek.as_ref().map(|s| s.hits.len()).filter(|n| *n > 0) {
            self.show_hit(n - 1, cx)
        }
    }
    /// All the places anew, and the one that is looked at stays it.
    fn count(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.host.read(cx).desk.talk(self.id) else {
            return;
        };
        let Some(s) = &mut self.seek else { return };
        let was = s.hits.get(s.at).map(|h| (h.row, h.at));
        s.hits.clear();
        if s.words.is_empty() {
            s.at = 0;
            return;
        }
        let said = t.sought.as_ref().filter(|x| *x.q == *s.words);
        let far: HashMap<&str, usize> = said
            .iter()
            .flat_map(|x| x.steps.iter().map(|p| (&*p.step, p.n)))
            .collect();
        let mut unseen = 0;
        for (i, r) in self.rows.iter().enumerate() {
            let whole = r.part.as_ref().and_then(|p| t.details.get(&p.id));
            let version = (
                r.part.as_ref().map_or(0, |p| Arc::as_ptr(p) as usize),
                whole.map_or(Arc::as_ptr(&r.message) as usize, |w| {
                    Arc::as_ptr(w) as usize
                }),
            );
            let kept = s.texts.entry(r.key()).or_default();
            if kept.0 != version {
                *kept = (version, texts(r, whole))
            }
            let more = kept.1.far.as_ref().map_or(0, |step| {
                unseen += 1;
                far.get(&**step).copied().unwrap_or_default()
            });
            hits(i, &kept.1, &s.words, more, &mut s.hits)
        }
        let here = was.and_then(|w| s.hits.iter().position(|h| (h.row, h.at) >= w));
        s.at = here.unwrap_or(s.hits.len().saturating_sub(1));
        // the steps have more to say than what is here
        let asked = (s.words.clone(), unseen);
        if unseen > 0 && s.asked != asked && s.words.chars().count() > 1 {
            s.asked = asked;
            s.ask = Some(cx.spawn(async move |this, cx| {
                let wait = Duration::from_millis(140);
                cx.background_executor().timer(wait).await;
                this.update(cx, |c, cx| c.ask_steps(cx)).ok();
            }))
        }
    }
    fn ask_steps(&mut self, cx: &mut Context<Self>) {
        let Some(q) = self.seek.as_ref().map(|s| s.words.clone()) else {
            return;
        };
        self.act(cx, |t, d, _| {
            if d.thinks && !t.current.is_empty() {
                let chat = t.current.clone();
                d.tell(Command::Seek { chat, q })
            }
        });
    }
    pub fn next_hit(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(s) = &self.seek else { return };
        let n = s.hits.len() as isize;
        if n > 0 {
            let i = (s.at as isize + by).rem_euclid(n) as usize;
            self.show_hit(i, cx)
        }
    }
    /// One of the places: what hides it opens, and the talk goes there.
    fn show_hit(&mut self, i: usize, cx: &mut Context<Self>) {
        let was = self.place();
        let Some(s) = &mut self.seek else { return };
        let Some(h) = s.hits.get(i).copied() else {
            return;
        };
        let Some(r) = self.rows.get(h.row).cloned() else {
            return;
        };
        s.at = i;
        s.since = motion::now();
        s.brings = h.n.map(|_| None);
        let k = r.key();
        let hides = match r.is {
            Is::Step if h.n.is_some() => Some("step"),
            Is::Thought => Some("thought"),
            _ => None,
        };
        // what was opened for the last one is not wanted any more
        let mine = hides.map(|what| (k.clone(), what));
        let last = s.opened.take();
        if last == mine {
            s.opened = last
        } else {
            if let Some(x) = last {
                self.turn(x)
            }
            if let Some(x) = mine
                && !self.is_open(&r, x.1)
            {
                self.turn(x.clone());
                if let Some(s) = &mut self.seek {
                    s.opened = Some(x)
                }
            }
        }
        if hides == Some("step") {
            self.want(&k, cx)
        }
        if self.origin.is_none() {
            self.origin = Some(was)
        }
        self.hold();
        self.glide = None;
        let seen = self.list.viewport_bounds();
        let there = self
            .list
            .bounds_for_item(h.row)
            .filter(|b| b.bottom() > seen.top() + px(MOST) && b.top() < seen.bottom());
        if there.is_none_or(|b| h.n.is_none() && b.top() < seen.top() + px(MOST)) {
            self.list.scroll_to(ListOffset {
                item_ix: h.row,
                offset_in_item: px(0.),
            });
            self.list
                .scroll_by(-(seen.size.height - px(MOST)) * 0.3 - px(MOST))
        }
        if h.n.is_none() {
            self.flash(&k)
        }
        cx.notify()
    }
    /// The place was drawn, here: it has to be seen as well.
    fn settle(&mut self, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Some(seen)) = self.seek.as_mut().map(|s| s.brings.as_mut()) else {
            return;
        };
        let since = *seen.get_or_insert_with(motion::now);
        if self.glide.is_some() {
            return;
        }
        let mut b = spot.at;
        if let Some(scroll) = spot.inside {
            let (room, most, was) = (scroll.bounds(), scroll.max_offset(), scroll.offset());
            let now = point(
                into(
                    b.left()..b.right(),
                    room.left()..room.right(),
                    was.x,
                    most.x,
                ),
                into(
                    b.top()..b.bottom(),
                    room.top()..room.bottom(),
                    was.y,
                    most.y,
                ),
            );
            if now != was {
                scroll.set_offset(now);
                b.origin += now - was;
                cx.notify()
            }
        }
        let one = at(1., window);
        let room = self.list.viewport_bounds();
        // under the field, and a little above the end
        let (top, low) = (room.top() + one * (MOST + 74.), room.bottom() - one * 30.);
        let out = b.top() < top || b.bottom() > low;
        let old = motion::now().duration_since(since).as_millis();
        if out && old < 1500 {
            let by = b.center().y - (top + (low - top) * 0.4);
            self.glide = Some(Glide::by(by));
            cx.notify()
        } else if old > 450 {
            // what was opened for it is as tall as it gets
            if let Some(s) = &mut self.seek {
                s.brings = None
            }
        }
    }
    /// The next bit of the way.
    pub fn glides(&mut self) {
        let Some(g) = &mut self.glide else { return };
        let part = motion::after(g.at, 0., 240., Ease::Out);
        let by = g.by * part - g.gone;
        g.gone += by;
        self.list.scroll_by(px(by));
        if part >= 1. {
            self.glide = None
        }
    }
    /// What is lit in a line.
    pub fn lights(&self, row: usize, cx: &Context<Self>) -> Option<words::Sought> {
        let s = self.seek.as_ref().filter(|s| !s.words.is_empty())?;
        let here = s.hits.get(s.at).filter(|h| h.row == row);
        // what never comes is not waited for
        let waits = motion::now().duration_since(s.since).as_secs() < 4;
        let brings = s.brings.is_some() && waits;
        if brings {
            motion::alive()
        }
        let me = cx.weak_entity();
        Some(words::Sought {
            places: s.places.clone(),
            at: here.and_then(|h| h.n),
            pop: motion::after(s.since, 0., 300., Ease::Out),
            shown: s.shown,
            seen: Rc::new(move |spot, window, cx| {
                if brings {
                    let me = me.clone();
                    window.defer(cx, move |window, cx| {
                        me.update(cx, |c, cx| c.settle(spot, window, cx)).ok();
                    })
                }
            }),
        })
    }
    fn seek_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let composes = self
            .seek
            .as_ref()
            .is_some_and(|s| s.area.read(cx).composes());
        let up = e.keystroke.modifiers.shift;
        match &*e.keystroke.key {
            _ if composes => return,
            "enter" => self.next_hit(if up { -1 } else { 1 }, cx),
            "up" => self.next_hit(-1, cx),
            "down" => self.next_hit(1, cx),
            "escape" => self.unseek(window, cx),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation()
    }
    /// The field hangs over the talk, on its right.
    pub fn seek_bar(
        &mut self,
        wide: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let s = self.seek.as_mut()?;
        let k = own(&"seek".into(), window);
        let rise = motion::rise(
            key((k, s.area.entity_id())),
            s.open,
            (320., Ease::Back(1.3)),
            (150., Ease::In),
        );
        if !s.open && rise <= 0. {
            self.seek = None;
            return None;
        }
        s.shown = rise.clamp(0., 1.);
        let l = look(cx);
        let n = s.hits.len();
        let count = match () {
            _ if s.words.is_empty() => String::new(),
            _ if n == 0 => "nothing".into(),
            _ => format!("{} of {n}", s.at + 1),
        };
        let ink = if n == 0 { l.danger } else { l.muted };
        let count = swap("count", count, ink).size(12.);
        let w = count.width(window) + 2.;
        let w = motion::go(key((k, "count")), w, 180., Ease::Out);
        let step = |id: &'static str, turn: f32, about: &'static str, by: isize| {
            btn(id)
                .icon("chevron-down", 16.)
                .turned(turn)
                .square(34.)
                .bare()
                .enabled(n > 0)
                .about(about)
                .on_click(cx.listener(move |c, _, _, cx| c.next_hit(by, cx)))
        };
        Some(
            div()
                .absolute()
                .top(u(12. - 14. * (1. - rise)))
                .right(u(10.))
                .w(u(380f32.min(wide - 20.)))
                .opacity(s.shown)
                .child(
                    frost(&l)
                        .id("seek")
                        .occlude()
                        .rounded(u(l.round(18.)))
                        .h(u(48.))
                        .pl(u(15.))
                        .pr(u(6.))
                        .flex()
                        .items_center()
                        .gap(u(4.))
                        .capture_key_down(cx.listener(Self::seek_key))
                        .child(icon("search", 17., l.accent))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .pl(u(8.))
                                .pr(u(6.))
                                .child(s.area.clone()),
                        )
                        .child(div().flex_none().w(u(w)).mr(u(4.)).child(count))
                        .child(step("up", 180., "the one before", -1))
                        .child(step("next", 0., "the next one", 1))
                        .child(
                            btn("shut")
                                .icon("x", 15.)
                                .square(34.)
                                .bare()
                                .about("close the search")
                                .on_click(cx.listener(|c, _, w, cx| c.unseek(w, cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
/// A scrolled piece so that a part of it is seen: as it is when it is, or the part in the middle.
fn into(part: Range<Pixels>, room: Range<Pixels>, was: Pixels, most: Pixels) -> Pixels {
    if part.start >= room.start && part.end <= room.end {
        return was;
    }
    let middle = |r: Range<Pixels>| (r.start + r.end) / 2.;
    (was + middle(room) - middle(part)).clamp(-most.max(px(0.)), px(0.))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::talk::rows::rows;
    use argonaut_client::{Desk, protocol::Line};
    use core::prelude::v1::test;

    #[test]
    fn every_line_says_what_can_be_found_in_it() {
        let mut d = Desk::new("t");
        d.up = true;
        d.take(Line::read(
            r#"{"dialog":{"id":"c","messages":[
            {"id":"a","role":"user","at":1,"text":"Run the tests"},
            {"id":"b","role":"assistant","at":2,"error":"no tests","parts":[
                {"type":"thinking","text":" tests, **tests** "},
                {"type":"tool","id":"1","name":"run_command","state":"done","command":"make test","why":"run the tests","lazy":true},
                {"type":"tool","id":"2","name":"todo","state":"done","args":{"items":[{"id":"1","text":"write tests"}]}},
                {"type":"text","text":"All **te**sts pass\n\n- tests"}]}]}}"#
                .replace('\n', " ")
                .as_str(),
        ));
        let rows = rows(d.front());
        let count = |whole: Option<&Arc<Part>>, far: usize| {
            let mut out = vec![];
            for (i, r) in rows.iter().enumerate() {
                let t = texts(r, whole.filter(|_| r.is == Is::Step));
                let far = if t.far.is_some() { far } else { 0 };
                hits(i, &t, "TEST", far, &mut out)
            }
            let rows: Vec<_> = out.iter().map(|h| (h.row, h.n)).collect();
            rows
        };
        let all = |step: &[(usize, Option<usize>)]| {
            let mut all = vec![(0, Some(0)), (1, Some(0)), (1, Some(1))];
            all.extend_from_slice(step);
            // the list has no texts that are lit, the answer and its error have
            all.extend([(3, None), (4, Some(0)), (4, Some(1))]);
            all
        };
        // its line, its command, and two in what it has printed
        let step = [(2, None), (2, Some(0)), (2, Some(1)), (2, Some(2))];
        let found = count(None, 2);
        assert_eq!(found[..10], all(&step)[..]);
        assert_eq!(found.len(), 11);
        let mut whole = rows[2].part.as_deref().unwrap().clone();
        whole.output = "test\nok test".into();
        assert_eq!(count(Some(&Arc::new(whole)), 0), found);
    }
    #[test]
    fn a_place_is_brought_into_the_middle_of_its_box() {
        let (a, z) = (px(100.), px(200.));
        assert_eq!(into(px(110.)..px(120.), a..z, px(-5.), px(900.)), px(-5.));
        assert_eq!(into(px(395.)..px(405.), a..z, px(0.), px(900.)), px(-250.));
        // it can not go further than it can
        assert_eq!(into(px(395.)..px(405.), a..z, px(0.), px(90.)), px(-90.));
        assert_eq!(into(px(20.)..px(30.), a..z, px(-50.), px(90.)), px(0.));
    }
}
