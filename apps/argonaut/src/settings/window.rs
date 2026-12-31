//! What this window does by itself, and what version it is.
use argonaut_ui::{
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::parts::two;
use crate::{
    hands::Hands,
    prefs::Prefs,
    voice::{Ear, Model},
};

/// What whisper is told, and how it is said. It hears by itself which one it is, most of the time.
const LANGUAGES: [(&str, &str); 7] = [
    ("", "any, it listens"),
    ("ru", "russian"),
    ("en", "english"),
    ("uk", "ukrainian"),
    ("de", "german"),
    ("es", "spanish"),
    ("fr", "french"),
];

pub struct Own {
    to: Hands,
    ear: Option<Entity<Ear>>,
    _subs: Vec<Subscription>,
}
impl Own {
    pub fn new(to: Hands, cx: &mut Context<Self>) -> Self {
        let ear = to.column.upgrade().map(|c| c.read(cx).ear.clone());
        let mut subs = vec![cx.observe(&to.host, |_, _, cx| cx.notify())];
        subs.extend(ear.as_ref().map(|e| cx.observe(e, |_, _, cx| cx.notify())));
        Self {
            _subs: subs,
            ear,
            to,
        }
    }
    fn speaking(&self, ear: &Entity<Ear>, l: &Look, cx: &App) -> impl IntoElement + use<> {
        let model = ear.read(cx).model.clone();
        let host = self.to.host.clone();
        let mb = argonaut_voice::model::MB;
        let end = match &model {
            Model::Here => div()
                .px(u(8.))
                .child(icon("check", 18., l.accent))
                .into_any_element(),
            Model::Comes(p) => div()
                .px(u(8.))
                .child(ring("comes", *p, 18.).ink(l.accent))
                .into_any_element(),
            _ => {
                let ear = ear.clone();
                btn("get")
                    .icon("download", 15.)
                    .text("get it")
                    .on_click(move |_, _, cx| ear.update(cx, |e, cx| e.get(cx)))
                    .into_any_element()
            }
        };
        set("speaking")
            .index(1)
            .row(entry("language you speak").icon("microphone").choice(
                LANGUAGES,
                self.to.host.read(cx).prefs().speech.clone(),
                move |v: &str, _, cx| {
                    let v = v.to_owned();
                    host.update(cx, |h, cx| h.set(cx, |p| p.speech = v))
                },
            ))
            .row(
                entry("speech model")
                    .icon("database")
                    .detail(match &model {
                        Model::Here => "is here, nothing you say leaves this computer".into(),
                        Model::Comes(p) => format!("{} of {mb} mb", (p * mb as f32) as u64),
                        Model::None => format!("{mb} mb, works without the internet then"),
                        Model::Failed(why) => why.clone(),
                    })
                    .danger(matches!(model, Model::Failed(_)))
                    .end(end),
            )
    }
    fn sets(&self, f: fn(&mut Prefs, bool)) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let host = self.to.host.clone();
        move |on, _, cx| host.update(cx, |h, cx| h.set(cx, |p| f(p, on)))
    }
}
impl Render for Own {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let speaking = self.ear.as_ref().map(|e| self.speaking(e, &l, cx));
        let host = self.to.host.read(cx);
        let p = host.prefs();
        let left = col()
            .child(
                set("the window")
                    .row(
                        entry("the list stands beside")
                            .icon("layout-sidebar")
                            .detail("your chats, when there is room for them")
                            .switch(p.list, self.sets(|p, on| p.list = on)),
                    )
                    .row(
                        entry("no notices")
                            .icon("bell")
                            .detail("answers come without a word from the desktop")
                            .switch(p.quiet, self.sets(|p, on| p.quiet = on)),
                    ),
            )
            .children(speaking);
        let engine = match (host.desk.up, host.desk.detached) {
            (false, _) => "not running",
            (_, true) => "runs as a service, and goes on without the window",
            _ => "runs with the window",
        };
        let right = set("argonaut")
            .row(
                entry("version")
                    .icon("info-circle")
                    .detail(env!("CARGO_PKG_VERSION")),
            )
            .row(entry("the engine").icon("server").detail(engine));
        two(window, left, right)
    }
}
