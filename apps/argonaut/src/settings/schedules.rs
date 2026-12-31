//! Questions that are asked by themselves, each in a new chat that only reads.
use argonaut_client::{
    names,
    protocol::{Command, Job, JobAct, Profile, Schedules as Got, Text, When},
};
use argonaut_ui::{
    area::{Area, AreaEvent},
    motion::{self, Ease, key},
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};
use serde_json::{Value, json};

use super::parts::line;
use crate::{hands::Hands, time};

/// What it may do, and how that is said.
const TOOLS: [(&str, &str); 6] = [
    ("read_file", "read files"),
    ("list_directory", "list folders"),
    ("grep", "search text"),
    ("search_files", "find files"),
    ("git_status", "git status"),
    ("git_diff", "git changes"),
];

pub struct Schedules {
    to: Hands,
    opened: Option<Text>,
    /// the form, also while it goes
    form: Option<Form>,
    fills: bool,
    _sub: Subscription,
}
struct Form {
    /// the plan that is changed
    was: Option<Job>,
    kind: &'static str,
    tools: Vec<Text>,
    profile: Text,
    minutes: Option<u64>,
    tokens: Option<u64>,
    /// the rest of it is shown
    deep: bool,
    problem: &'static str,
    /// what was sent to be kept
    wrote: String,
    prompt: Entity<Area>,
    at: Entity<Area>,
    folder: Entity<Area>,
    zone: Entity<Area>,
    end: Entity<Area>,
    _hears: Vec<Subscription>,
}
const DAYS: [&str; 7] = ["mo", "tu", "we", "th", "fr", "sa", "su"];

fn when(w: &When) -> String {
    match &*w.kind {
        "once" => format!("once, {}", w.at.as_deref().unwrap_or("").replace('T', " ")),
        "every" => format!("every {} minutes", w.minutes.unwrap_or(0)),
        _ => {
            let days: Vec<&str> = w
                .days
                .iter()
                .flatten()
                .filter_map(|d| DAYS.get(usize::from(*d).wrapping_sub(1)).copied())
                .collect();
            let gap = if days.is_empty() { "" } else { ", " };
            format!(
                "daily at {}{gap}{}",
                w.time.as_deref().unwrap_or(""),
                days.join(" ")
            )
        }
    }
}
/// The end as it is written, in milliseconds: a moment that is still to come.
fn end(text: &str) -> Option<u64> {
    let t: jiff::Timestamp = text.ends_with('Z').then(|| text.parse().ok())??;
    u64::try_from(t.as_millisecond())
        .ok()
        .filter(|t| *t > time::now())
}
/// Everything there is to know about a plan before one says yes.
fn whole(j: &Job, cfg: &argonaut_client::protocol::Config) -> String {
    let model = if j.resolved.is_empty() {
        names::label(cfg, &j.model)
    } else {
        j.resolved.to_string()
    };
    let zone = j.when.zone.as_deref().filter(|z| !z.is_empty());
    let tools = if j.tools.is_empty() {
        "no tools".into()
    } else {
        j.tools.join(", ")
    };
    let l = j.limits.clone().unwrap_or_default();
    let limits: Vec<String> = [
        (l.minutes, "minutes"),
        (l.steps, "steps"),
        (l.tokens, "tokens"),
    ]
    .into_iter()
    .filter_map(|(n, what)| Some(format!("{} {what}", n?)))
    .collect();
    let rest = [
        model,
        j.profile.to_string(),
        j.project.to_string(),
        zone.unwrap_or("local time").into(),
        j.expires
            .map_or(String::new(), |t| format!("ends {}", time::when(t))),
        format!("allowed: {tools}"),
        if limits.is_empty() {
            "no limits".into()
        } else {
            limits.join(", ")
        },
        j.preview.map_or("its time is over".into(), |t| {
            format!("the next time would be {}", time::when(t))
        }),
    ];
    let rest: Vec<String> = rest.into_iter().filter(|t| !t.is_empty()).collect();
    format!("{}\n\n{}", j.prompt, rest.join("\n"))
}

impl Form {
    fn new(was: Option<&Job>, window: &mut Window, cx: &mut Context<Schedules>) -> Self {
        let mut hears = vec![];
        let mut area = |hint: &'static str, text: String| {
            let a = cx.new(|cx| Area::new(window, cx).line().hinted(hint).with(&text));
            hears.push(
                cx.subscribe_in(&a, window, |s: &mut Schedules, _, e, window, cx| {
                    match e {
                        AreaEvent::Submit => s.save(window, cx),
                        AreaEvent::Escape => {
                            s.fills = false;
                            window.blur(cx)
                        }
                        AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                        AreaEvent::Turn(_) => window.focus_prev(cx),
                        _ => {}
                    }
                    cx.notify()
                }),
            );
            a
        };
        let j = was.cloned().unwrap_or_default();
        let w = &j.when;
        let at = match &*w.kind {
            "every" => w.minutes.map_or(String::new(), |m| m.to_string()),
            "once" => w.at.as_deref().unwrap_or("").replace('T', " "),
            _ => w.time.as_deref().unwrap_or("").into(),
        };
        let text = |t: Option<&Text>| t.map_or(String::new(), |t| t.to_string());
        let expires = j
            .expires
            .and_then(|e| jiff::Timestamp::from_millisecond(e as i64).ok());
        let limits = j.limits.clone().unwrap_or_default();
        Self {
            kind: match &*w.kind {
                "every" => "every",
                "once" => "once",
                _ => "daily",
            },
            prompt: area("what to ask", j.prompt.to_string()),
            at: area("", at),
            folder: area("project folder, if it needs one", j.project.to_string()),
            zone: area("time zone, empty for the one here", text(w.zone.as_ref())),
            end: area(
                "the end, like 2027-12-31T12:00Z",
                expires.map_or(String::new(), |t| t.to_string()),
            ),
            tools: j.tools.clone(),
            profile: j.profile.clone(),
            minutes: limits.minutes.or(Some(15)),
            tokens: limits.tokens,
            deep: was.is_some(),
            problem: "",
            wrote: String::new(),
            was: was.cloned(),
            _hears: hears,
        }
    }
    /// The plan as the engine takes it, or why it is none. `model` is for one that is new.
    fn read(&self, model: &Text, cx: &App) -> Result<Option<Value>, &'static str> {
        let text = |a: &Entity<Area>| a.read(cx).text().trim().to_owned();
        let (prompt, at, ends) = (text(&self.prompt), text(&self.at), text(&self.end));
        if prompt.is_empty() || at.is_empty() {
            return Ok(None);
        }
        let minutes = self.minutes.unwrap_or(120);
        if minutes > 120 {
            return Err("one run takes 120 minutes at most");
        }
        let mut when = match self.kind {
            "daily" => json!({"kind": "daily", "time": at}),
            "every" => json!({"kind": "every", "minutes": at.parse::<u64>().unwrap_or(0)}),
            _ => json!({"kind": "once", "at": at.replace(' ', "T")}),
        };
        when["zone"] = text(&self.zone).into();
        let title: String = prompt.chars().take(60).collect();
        let mut job = json!({
            "title": title, "prompt": prompt, "model": model, "profile": self.profile,
            "tools": self.tools, "project": text(&self.folder), "limits": {"minutes": minutes},
        });
        if !ends.is_empty() {
            let ends = end(&ends).ok_or("the end is a future time in UTC, with a Z")?;
            job["expires"] = ends.into()
        }
        if let Some(n) = self.tokens {
            job["limits"]["tokens"] = n.into()
        }
        if let Some(was) = &self.was {
            job["id"] = json!(was.id);
            job["model"] = json!(was.model);
            if &*was.when.kind == self.kind
                && let Some(days) = &was.when.days
            {
                when["days"] = json!(days)
            }
            if let Some(n) = was.limits.as_ref().and_then(|l| l.steps) {
                job["limits"]["steps"] = n.into()
            }
        }
        job["when"] = when;
        Ok(Some(job))
    }
    fn draw(
        &self,
        ways: &[Profile],
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Schedules>,
    ) -> impl IntoElement + use<> {
        let me = cx.weak_entity();
        let set = move |f: Box<dyn Fn(&mut Form)>| {
            let me = me.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                me.update(cx, |s, cx| {
                    if let Some(form) = &mut s.form {
                        f(form)
                    }
                    cx.notify()
                })
                .ok();
            }
        };
        let small = |id: ElementId, text: String, on: bool| {
            btn(id).high(30.).font(12.).text(text).selected(on)
        };
        let me = cx.weak_entity();
        let kinds = seg(
            "kinds",
            [("daily", "daily"), ("every", "every"), ("once", "once")],
            self.kind,
        )
        .on_pick(move |v, _, cx| {
            me.update(cx, |s, cx| {
                if let Some(f) = &mut s.form {
                    f.kind = v;
                    f.at.update(cx, |a, cx| a.set("", cx))
                }
                cx.notify()
            })
            .ok();
        });
        let tools = TOOLS.iter().enumerate().map(|(i, (name, text))| {
            let on = self.tools.iter().any(|t| &**t == *name);
            small(("may", i).into(), (*text).into(), on).on_click(set(Box::new(move |f| {
                if on {
                    f.tools.retain(|t| &**t != *name)
                } else {
                    f.tools.push((*name).into())
                }
            })))
        });
        let me = cx.weak_entity();
        let count = |f: fn(&mut Form, Option<u64>)| {
            let me = me.clone();
            move |v: Option<u64>, _: &mut Window, cx: &mut App| {
                me.update(cx, |s, cx| {
                    if let Some(form) = &mut s.form {
                        f(form, v)
                    }
                    cx.notify()
                })
                .ok();
            }
        };
        let k = own(&"deep".into(), window);
        let deep = motion::turn(key((k, "deep")), self.deep, 280., Ease::Quint);
        let ways = (!ways.is_empty()).then(|| {
            let none = small(
                "no-way".into(),
                "no way to work".into(),
                self.profile.is_empty(),
            )
            .on_click(set(Box::new(|f| f.profile = "".into())));
            let each = ways.iter().enumerate().map(|(i, p)| {
                let id = p.id.clone();
                small(("way", i).into(), p.name.to_string(), self.profile == p.id)
                    .on_click(set(Box::new(move |f| f.profile = id.clone())))
            });
            div()
                .flex()
                .flex_wrap()
                .gap(u(6.))
                .child(none)
                .children(each)
        });
        let rest = (deep > 0.).then(|| {
            unfold(
                "rest",
                deep,
                col()
                    .w_full()
                    .pt(u(8.))
                    .gap(u(8.))
                    .child(
                        col()
                            .w_full()
                            .rounded(u(l.round(15.)))
                            .bg(l.fg.alpha(0.04))
                            .child(entry("minutes").id("job-minutes").count(
                                self.minutes,
                                &[5, 10, 15, 30, 60, 120],
                                count(|f, v| f.minutes = Some(v.unwrap_or(120))),
                            ))
                            .child(entry("tokens").id("job-tokens").count(
                                self.tokens,
                                &[20_000, 50_000, 100_000, 200_000, 500_000],
                                count(|f, v| f.tokens = v),
                            )),
                    )
                    .child(line(&self.folder, "folder", window, cx))
                    .child(line(&self.zone, "world", window, cx))
                    .child(line(&self.end, "clock", window, cx))
                    .children(ways),
            )
        });
        let hint = match self.kind {
            "every" => "minutes, from 15",
            "once" => "2027-01-31 09:30",
            _ => "09:30",
        };
        self.at.update(cx, |a, _| a.hint(hint));
        let some = |a: &Entity<Area>| !a.read(cx).text().trim().is_empty();
        let ready = some(&self.at) && some(&self.prompt);
        col()
            .w_full()
            .gap(u(8.))
            .child(line(&self.prompt, "message", window, cx))
            .child(
                row()
                    .w_full()
                    .gap(u(8.))
                    .child(kinds)
                    .child(line(&self.at, "", window, cx).flex_1()),
            )
            .child(
                label("it may")
                    .pt(u(4.))
                    .text_size(u(11.))
                    .text_color(l.accent),
            )
            .child(div().flex().flex_wrap().gap(u(6.)).children(tools))
            .child(
                col()
                    .w_full()
                    .child(
                        row().child(
                            btn("deep")
                                .high(30.)
                                .font(12.)
                                .bare()
                                .icon("chevron-right", 13.)
                                .turned(90. * deep)
                                .text("limits, project and the rest")
                                .on_click(set(Box::new(|f| f.deep = !f.deep))),
                        ),
                    )
                    .children(rest),
            )
            .when(!self.problem.is_empty(), |d| {
                d.child(quiet(self.problem, l).text_color(l.danger))
            })
            .child(
                row()
                    .gap(u(6.))
                    .child(
                        btn("save")
                            .selected(true)
                            .text("save it, still off")
                            .enabled(ready)
                            .on_click(cx.listener(|s, _, w, cx| s.save(w, cx))),
                    )
                    .child(btn("cancel").bare().text("cancel").on_click(cx.listener(
                        |s, _, _, cx| {
                            s.fills = false;
                            cx.notify()
                        },
                    ))),
            )
    }
}

impl Schedules {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let s = Self {
            _sub: cx.observe(&to.host, |s, _, cx| s.follow(cx)),
            to,
            opened: None,
            form: None,
            fills: false,
        };
        s.tell(JobAct::Look {}, cx);
        s
    }
    fn tell(&self, act: JobAct, cx: &mut App) {
        self.to.say(cx, |chat| Command::Schedules { chat, act })
    }
    fn got(&self, cx: &App) -> Option<std::sync::Arc<Got>> {
        self.to.talk(cx).and_then(|t| t.known.schedules.clone())
    }
    /// The form has done its work when the plan is there.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let (Some(got), Some(f)) = (self.got(cx), &self.form) else {
            return;
        };
        let was = f.was.as_ref().map(|j| &j.seal);
        let there = |j: &Job| *j.prompt == *f.wrote && Some(&j.seal) != was;
        if !f.wrote.is_empty() && got.rows.iter().any(there) {
            self.fills = false;
            if let Some(f) = &mut self.form {
                f.wrote.clear()
            }
        }
    }
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(model) = self.to.talk(cx).map(|t| t.model.clone()) else {
            return;
        };
        let Some(f) = &mut self.form else { return };
        f.problem = "";
        match f.read(&model, cx) {
            Ok(Some(job)) => {
                f.wrote = job["prompt"].as_str().unwrap_or_default().into();
                self.tell(JobAct::Save { job }, cx)
            }
            // the first one that is still empty
            Ok(None) => {
                let empty = if f.prompt.read(cx).text().trim().is_empty() {
                    &f.prompt
                } else {
                    &f.at
                };
                window.focus(&empty.focus_handle(cx), cx)
            }
            Err(why) => f.problem = why,
        }
        cx.notify()
    }
    fn fill(&mut self, was: Option<&Job>, window: &mut Window, cx: &mut Context<Self>) {
        let form = Form::new(was, window, cx);
        window.focus(&form.prompt.focus_handle(cx), cx);
        self.form = Some(form);
        self.fills = true;
        cx.notify()
    }
    fn flip(&mut self, id: &Text, cx: &mut Context<Self>) {
        self.opened = (self.opened.as_ref() != Some(id)).then(|| id.clone());
        cx.notify()
    }
    fn one(&self, j: &Job, cx: &mut Context<Self>) -> Fold {
        let open = self.opened.as_ref() == Some(&j.id);
        let next = if j.on {
            let at = j.next.or(j.preview).map_or(String::new(), time::when);
            format!("next {at}")
        } else {
            "off".into()
        };
        let last = j
            .last
            .as_ref()
            .filter(|l| !l.state.is_empty())
            .map_or(String::new(), |l| format!("last: {}", l.state));
        let skip = if j.skip {
            "the next one is left out"
        } else {
            ""
        };
        let detail = [&when(&j.when), &next, skip, &last];
        let detail: Vec<&str> = detail.into_iter().filter(|t| !t.is_empty()).collect();
        let (id, seal) = (j.id.clone(), j.seal.clone());
        let act = |f: Box<dyn Fn(Text, Text) -> JobAct>| {
            let (id, seal) = (id.clone(), seal.clone());
            self.to.says(move |chat| Command::Schedules {
                chat,
                act: f(id.clone(), seal.clone()),
            })
        };
        let mut acts = vec![];
        if !j.on {
            acts.push(
                btn("on")
                    .selected(true)
                    .text("switch it on")
                    .about("allow this question at these times, it asks the model")
                    .on_click(act(Box::new(|id, seal| JobAct::On { id, seal }))),
            )
        } else {
            let on = !j.skip;
            acts.push(
                btn("skip")
                    .text(if j.skip {
                        "do not skip"
                    } else {
                        "skip the next"
                    })
                    .on_click(act(Box::new(move |id, seal| JobAct::Skip { id, seal, on }))),
            );
            acts.push(
                btn("run")
                    .icon("player-play", 13.)
                    .text("run now")
                    .on_click(act(Box::new(|id, seal| JobAct::Run { id, seal }))),
            )
        }
        if let Some(chat) = j
            .last
            .as_ref()
            .map(|l| l.chat.clone())
            .filter(|c| !c.is_empty())
        {
            acts.push(btn("last").text("open the last").on_click(cx.listener(
                move |s, _, window, cx| {
                    let chat = chat.clone();
                    s.to.host
                        .update(cx, |h, cx| h.with_desk(cx, |d| d.open(&chat)));
                    s.to.later(window, cx, |p, w, cx| p.shut_settings(w, cx))
                },
            )))
        }
        let row = j.clone();
        acts.push(
            btn("change")
                .icon("pencil", 14.)
                .text("change")
                .about("it waits for a new yes then")
                .on_click(cx.listener(move |s, _, w, cx| s.fill(Some(&row), w, cx))),
        );
        acts.push(
            btn("drop")
                .icon("trash", 14.)
                .text("delete")
                .on_click(act(Box::new(|id, seal| JobAct::Drop { id, seal }))),
        );
        let turn = {
            let (id, seal, me) = (id.clone(), seal.clone(), cx.weak_entity());
            move |on: bool, _: &mut Window, cx: &mut App| {
                let (id, seal) = (id.clone(), seal.clone());
                me.update(cx, |s, cx| {
                    // what is switched on was looked at before
                    if on && !open {
                        s.flip(&id, cx)
                    } else if on {
                        s.tell(JobAct::On { id, seal }, cx)
                    } else {
                        s.tell(JobAct::Off { id, seal }, cx)
                    }
                })
                .ok();
            }
        };
        let cfg = self.to.host.read(cx).desk.config.clone();
        fold(
            SharedString::from(format!("job-{id}")),
            j.title.to_string(),
            open,
        )
        .icon("clock")
        .detail(detail.join(" · "))
        .words(whole(j, &cfg))
        .switch(j.on, turn)
        .acts(acts)
        .on_flip(cx.listener(move |s, _, _, cx| s.flip(&id, cx)))
    }
}
impl Render for Schedules {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let got = self.got(cx);
        let still = got.as_ref().is_some_and(|g| !g.works);
        let off = still.then(|| {
            let to = self.to.clone();
            entry("the clock is off")
                .icon("clock")
                .detail("questions start only while the engine runs on its own")
                .end(btn("how").text("how").on_click(move |_, w, cx| {
                    to.later(w, cx, |p, w, cx| p.settings("window", w, cx))
                }))
        });
        let got = got.unwrap_or_default();
        let rows: Vec<_> = got.rows.iter().map(|j| self.one(j, cx)).collect();
        let changes = self.form.as_ref().is_some_and(|f| f.was.is_some()) && self.fills;
        let form = self.form.take();
        let drawn = form.as_ref().map(|f| f.draw(&got.profiles, &l, window, cx));
        self.form = form;
        let more = entry(if changes {
            "change it"
        } else {
            "ask something later"
        })
        .id("new-job")
        .icon("plus")
        .detail("it reads and answers in a new chat, changes nothing")
        .opens(
            self.fills,
            cx.listener(|s, _, window, cx| {
                if s.fills {
                    s.fills = false;
                    cx.notify()
                } else {
                    s.fill(None, window, cx)
                }
            }),
            div().w_full().children(drawn),
        );
        set("asked by itself").rows(off).rows(rows).row(more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_plan_says_when_it_is() {
        let w = |v: Value| when(&serde_json::from_value(v).unwrap());
        assert_eq!(
            w(json!({"kind": "daily", "time": "09:30"})),
            "daily at 09:30"
        );
        assert_eq!(
            w(json!({"kind": "daily", "time": "09:30", "days": [1, 5, 9]})),
            "daily at 09:30, mo fr"
        );
        assert_eq!(
            w(json!({"kind": "every", "minutes": 30})),
            "every 30 minutes"
        );
        assert_eq!(
            w(json!({"kind": "once", "at": "2027-01-31T09:30"})),
            "once, 2027-01-31 09:30"
        );
    }
    #[test]
    fn the_end_is_a_moment_to_come() {
        assert!(end("2999-12-31T12:00Z").is_some());
        for bad in ["2001-01-01T12:00Z", "2999-12-31T12:00", "soon", ""] {
            assert_eq!(end(bad), None, "{bad}");
        }
    }
}
