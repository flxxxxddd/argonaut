//! How hard the model thinks: the levels the server names, or those of the model's documentation. A press takes it at once.
use std::time::Instant;

use argonaut_client::{
    Scope, Talk,
    protocol::{Command, Text, Thinking},
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    motion::{self, Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::done;
use crate::hands::Hands;

pub struct Efforts {
    to: Hands,
    focus: FocusHandle,
    tokens: Entity<Area>,
    /// for how long it counts
    scope: Scope,
    /// the bar under the pointer
    over: Option<usize>,
    born: Instant,
    _subs: [Subscription; 2],
}
impl Focusable for Efforts {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
fn about(value: &str, budget: bool) -> &'static str {
    match value {
        "default" => "the server decides",
        "auto" => "picked by the kind of work, here",
        "none" => "answers at once",
        "minimal" => "hardly thinks",
        "low" => "short, routine work",
        "medium" => "balanced",
        "high" => "hard work, slower",
        "xhigh" => "very hard work, slow",
        "max" => "all it has",
        _ if budget => "of reasoning at most",
        _ => "named by the server",
    }
}
fn thousands(n: &str) -> String {
    let mut out = String::new();
    for (i, c) in n.chars().enumerate() {
        if i > 0 && (n.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}
/// What counts now: what was chosen here, or what the engine says.
fn value(t: &Talk, scope: Scope) -> Text {
    let e = t.effort.as_deref();
    let own = match scope {
        Scope::Message => t.once.clone(),
        Scope::Chat => e.map_or("".into(), |e| e.saved.chat.clone()),
        _ => e.map_or("".into(), |e| e.saved.model.clone()),
    };
    match e.map(|e| &e.next.policy) {
        _ if !own.is_empty() => own,
        Some(p) if !p.is_empty() => p.clone(),
        _ => "default".into(),
    }
}
/// Why there is nothing to choose from.
fn why(e: &Thinking) -> &'static str {
    match () {
        _ if &*e.record.status == "unsupported" => "this model has no such setting",
        _ if &*e.record.control == "adaptive_only" => "this model decides by itself",
        _ => "the server does not say what this model can do, so nothing is sent",
    }
}

/// What to know about the levels that are there.
fn note(e: &Thinking) -> Option<&'static str> {
    match () {
        _ if e.record.values.is_empty() => None,
        _ if &*e.record.status == "unknown" => {
            Some("the usual levels, the server has not named its own")
        }
        _ if e.record.stale => Some("the list of models is old"),
        _ => None,
    }
}
/// What the server does when nothing is chosen, if that is known.
fn rests(e: Option<&Thinking>) -> String {
    match e.map(|e| &*e.record.default) {
        Some(d) if !d.is_empty() => format!("the server decides, {d} as a rule"),
        _ => about("default", false).into(),
    }
}

impl Efforts {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tokens = cx.new(|cx| Area::new(window, cx).line());
        if let Some(t) = to.talk(cx) {
            let ask = Command::Capabilities {
                chat: t.current.clone(),
                model: t.model.clone(),
            };
            to.tell(ask, cx)
        }
        Self {
            _subs: [
                cx.observe(&to.host, |_, _, cx| cx.notify()),
                cx.subscribe_in(&tokens, window, |e, _, what, window, cx| match what {
                    AreaEvent::Submit => e.typed(cx),
                    AreaEvent::Escape => done(&e.to, window, cx),
                    _ => cx.notify(),
                }),
            ],
            to,
            focus: cx.focus_handle(),
            tokens,
            scope: Scope::Message,
            over: None,
            born: motion::now(),
        }
    }
    fn choose(&self, value: &str, cx: &mut Context<Self>) {
        let (scope, value) = (self.scope, Text::from(value));
        self.to
            .act(cx, |t, d, now| t.set_effort(scope, value, d, now));
    }
    fn typed(&self, cx: &mut Context<Self>) {
        let text = self.tokens.read(cx).text().trim().to_owned();
        let known = self.to.talk(cx).and_then(|t| t.effort.clone());
        let fits = text.parse::<u64>().ok().zip(known).is_some_and(|(n, e)| {
            (e.record.min.unwrap_or(0)..=e.record.max.unwrap_or(999_999)).contains(&n)
        });
        if fits {
            self.choose(&text, cx)
        }
    }
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        let by: isize = match e.keystroke.key.as_str() {
            "left" | "down" => -1,
            "right" | "up" => 1,
            "enter" => return done(&self.to, window, cx),
            _ => return,
        };
        cx.stop_propagation();
        let Some(t) = self.to.talk(cx) else { return };
        let mut all: Vec<Text> = vec!["default".into()];
        if let Some(e) = &t.effort {
            if &*e.record.status == "supported" && !e.record.values.is_empty() {
                all.push("auto".into())
            }
            all.extend(e.record.values.iter().cloned())
        }
        let now = value(t, self.scope);
        let i = all.iter().position(|v| *v == now).unwrap_or(0) as isize + by;
        let to = all[i.clamp(0, all.len() as isize - 1) as usize].clone();
        self.choose(&to, cx)
    }
    /// The levels as bars, each higher than the one before.
    fn bars(&self, levels: &[Text], now: &str, l: &Look, cx: &mut Context<Self>) -> Div {
        let at = levels.iter().position(|v| &**v == now);
        let n = levels.len() as f32;
        let bar = |(i, name): (usize, &Text)| {
            let k = key(("bar", i, cx.entity_id()));
            let lit = at.is_some_and(|at| i <= at);
            let near = self.over.is_some_and(|o| i <= o);
            // they light up one after another
            let part = match motion::since(k, lit) {
                Some(t) => motion::part(t, 24. * i as f32, 180., Ease::Linear),
                None => 1.,
            };
            let rest = motion::dye(
                key((k, "rest")),
                if near {
                    l.accent.alpha(0.35)
                } else {
                    l.control
                },
                180.,
            );
            let color = look::mix(rest, l.accent, if lit { part } else { 1. - part });
            let here = at == Some(i);
            let size = motion::go(
                key((k, "size")),
                if here { 1. } else { 0.94 },
                420.,
                Ease::Back(5.),
            );
            let value = name.clone();
            let bar = col()
                .id(("bar", i))
                .debug_selector(move || format!("effort-{value}"))
                .role(Role::RadioButton)
                .aria_label(name.to_string())
                .w_full()
                .h(u(92.))
                .px(u(3.))
                .justify_end()
                .items_center()
                .cursor_pointer()
                .child(
                    div()
                        .w(relative(size))
                        .h(u((16. + 54. * (i as f32 + 1.) / n) * size))
                        .rounded(u(l.round(9.)))
                        .bg(color),
                )
                .child(
                    label(name.to_string())
                        .h(u(20.))
                        .pt(u(4.))
                        .w_full()
                        .text_center()
                        .text_size(u(11.))
                        .text_color(if here { l.accent } else { l.muted }),
                )
                .on_hover(cx.listener(move |e, on: &bool, _, cx| {
                    e.over = if *on {
                        Some(i)
                    } else {
                        e.over.filter(|o| *o != i)
                    };
                    cx.notify()
                }))
                .on_mouse_down(MouseButton::Left, {
                    let v = name.clone();
                    cx.listener(move |e, _, window, cx| {
                        window.focus(&e.focus, cx);
                        window.prevent_default();
                        e.choose(&v, cx)
                    })
                })
                // it can be drawn along
                .on_mouse_move({
                    let v = name.clone();
                    cx.listener(move |e, m: &MouseMoveEvent, _, cx| {
                        if m.pressed_button == Some(MouseButton::Left) && at != Some(i) {
                            e.choose(&v, cx)
                        }
                    })
                });
            div()
                .flex_1()
                .min_w_0()
                .child(arrive(self.born).index(i).from(30.).step(35.).wrap(bar))
        };
        let bars: Vec<_> = levels.iter().enumerate().map(bar).collect();
        row().w_full().mx(u(-3.)).children(bars)
    }
}
impl Render for Efforts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let Some(t) = self.to.talk(cx) else {
            return div().into_any_element();
        };
        let known = t.effort.clone();
        let now = value(t, self.scope);
        let begun = !t.current.is_empty();
        let (chat, model) = (t.current.clone(), t.model.clone());
        let server = self
            .to
            .host
            .read(cx)
            .desk
            .config
            .route(&model)
            .map(|r| Text::from(r.0));
        let record = known.as_ref().map(|e| e.record.clone()).unwrap_or_default();
        let budget = &*record.control == "token_budget";
        let levels = record.values.clone();
        let name = match &*now {
            "default" => "server default".into(),
            n if n.bytes().all(|b| b.is_ascii_digit()) => format!("{} tokens", thousands(n)),
            n => n.to_lowercase(),
        };
        if budget {
            let hint = format!(
                "tokens, {} to {}",
                record.min.map(|n| n.to_string()).unwrap_or_default(),
                record.max.map(|n| n.to_string()).unwrap_or_default()
            );
            self.tokens.update(cx, |a, _| a.hint(hint))
        }
        let cache = known.as_ref().map(|e| e.cache.clone()).unwrap_or_default();
        let bars = (!levels.is_empty() && !budget).then(|| self.bars(&levels, &now, &l, cx));
        let pick = |v: &'static str| cx.listener(move |e, _: &ClickEvent, _, cx| e.choose(v, cx));
        let scope = self.scope.word();
        let options = [
            Some(("message", "next answer")),
            begun.then_some(("chat", "this chat")),
            Some(("model", "this model")),
        ];
        col()
            .w_full()
            .gap(u(12.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                col()
                    .px(u(4.))
                    .child(swap("value", name, l.fg).size(22.).weight(FontWeight::BOLD))
                    .child(
                        swap(
                            "about",
                            match &*now {
                                "default" => rests(known.as_deref()),
                                now => about(now, budget).into(),
                            },
                            l.muted,
                        )
                        .size(12.)
                        .weight(FontWeight::MEDIUM),
                    ),
            )
            .children(bars)
            .when(budget, |d| {
                d.child(field(&self.tokens, "bulb", window, cx).h(u(40.)))
            })
            .child(
                row()
                    .gap(u(6.))
                    .child(
                        btn("default")
                            .text("server default")
                            .selected(&*now == "default")
                            .on_click(pick("default")),
                    )
                    .when(&*record.status == "supported" && !levels.is_empty(), |d| {
                        d.child(
                            btn("auto")
                                .text("auto")
                                .selected(&*now == "auto")
                                .on_click(pick("auto")),
                        )
                    }),
            )
            .when_some(known.as_deref().and_then(note), |d, note| {
                d.child(quiet(note, &l).pl(u(4.)))
            })
            .when_some(known.filter(|_| levels.is_empty() && !budget), |d, e| {
                let to = self.to.clone();
                d.child(
                    row()
                        .w_full()
                        .pl(u(4.))
                        .gap(u(12.))
                        .child(quiet(why(&e), &l).flex_1())
                        .child(
                            btn("ask")
                                .icon("refresh", 15.)
                                .turns(180.)
                                .text("ask it")
                                .about("read the list of models again, free")
                                .on_click(move |_, _, cx| {
                                    if let Some(id) = server.clone() {
                                        to.tell(Command::Fetch { id }, cx)
                                    }
                                }),
                        ),
                )
            })
            .child(div().px(u(4.)).child(rule(&l)))
            .child(
                row()
                    .w_full()
                    .pl(u(4.))
                    .justify_between()
                    .child(label("for").text_size(u(12.)).text_color(l.muted))
                    .child(seg("scope", options.into_iter().flatten(), scope).on_pick({
                        let me = cx.weak_entity();
                        move |v, _, cx| {
                            me.update(cx, |e, cx| {
                                e.scope = match v {
                                    "chat" => Scope::Chat,
                                    "model" => Scope::Model,
                                    _ => Scope::Message,
                                };
                                cx.notify()
                            })
                            .ok();
                        }
                    })),
            )
            .when(cache.possible && !cache.refused, |d| {
                let to = self.to.clone();
                d.child(
                    row()
                        .w_full()
                        .px(u(4.))
                        .justify_between()
                        .child(
                            col().child(label("prompt cache")).child(
                                label("writing it may cost extra, reading it is cheaper")
                                    .text_size(u(11.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(l.muted),
                            ),
                        )
                        .child(toggle("cache", cache.on).on_flip(move |on, _, cx| {
                            let (chat, model) = (chat.clone(), model.clone());
                            to.tell(Command::Cache { chat, model, on }, cx)
                        })),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn numbers_are_cut_in_threes() {
        assert_eq!(thousands("950"), "950");
        assert_eq!(thousands("32000"), "32,000");
        assert_eq!(thousands("1234567"), "1,234,567");
    }
}
