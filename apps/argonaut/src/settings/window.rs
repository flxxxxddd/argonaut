//! What this window does by itself, what version it is, and where its engine runs.
use argonaut_ui::{
    sets::{entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::parts::two;
use argonaut_update::Why;

use crate::{
    hands::Hands,
    host::{Home, Move},
    prefs::Prefs,
    renew::{Stage, VERSION, page},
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
        let renew = to.host.read(cx).renew.clone();
        let mut subs = vec![
            cx.observe(&to.host, |_, _, cx| cx.notify()),
            cx.observe(&renew, |_, _, cx| cx.notify()),
        ];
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
    fn version(&self, l: &Look, cx: &App) -> impl IntoElement + use<> {
        let host = self.to.host.read(cx);
        let renew = host.renew.clone();
        let (stage, why) = {
            let r = renew.read(cx);
            (r.stage.clone(), r.why())
        };
        let text = match (&stage, why) {
            (_, Some(Why::Others)) => format!("{VERSION}, it is renewed the way it was installed"),
            (_, Some(Why::Unmoved)) => {
                format!("{VERSION}, move it to the applications and it renews itself")
            }
            (_, Some(Why::Closed)) => format!("{VERSION}, only who has installed it can renew it"),
            (Stage::Quiet, _) => VERSION.into(),
            (Stage::Looks, _) => format!("{VERSION}, looking for a newer one"),
            (Stage::Newest, _) => format!("{VERSION}, there is no newer one"),
            (Stage::Comes(v, p), _) => format!("{v} comes, {:.0}%", p * 100.),
            (Stage::Ready(v), _) => format!("{v} is here, and starts the next time"),
            (Stage::Failed(why), _) => why.clone(),
        };
        let end = match &stage {
            _ if why.is_some() => btn("news")
                .bare()
                .text("what is new")
                .on_click(|_, _, cx| cx.open_url(&page(VERSION)))
                .into_any_element(),
            Stage::Looks => div()
                .px(u(8.))
                .child(mark("looks", Kind::Run).size(16.).ink(l.accent))
                .into_any_element(),
            Stage::Comes(_, p) => div()
                .px(u(8.))
                .child(ring("comes", *p, 18.).ink(l.accent))
                .into_any_element(),
            Stage::Ready(_) => {
                let renew = renew.clone();
                btn("restart")
                    .icon("rotate", 15.)
                    .text("restart")
                    .on_click(move |_, _, cx| renew.update(cx, |r, cx| r.restart(cx)))
                    .into_any_element()
            }
            _ => {
                let renew = renew.clone();
                btn("look")
                    .icon("refresh", 15.)
                    .text("look")
                    .on_click(move |_, _, cx| renew.update(cx, |r, cx| r.look(cx)))
                    .into_any_element()
            }
        };
        let home = host.home();
        let engine = entry("goes on without the window")
            .icon("server")
            .danger(!host.stuck.is_empty())
            .detail(match home {
                _ if !host.stuck.is_empty() => host.stuck.clone(),
                Home::Window => "the engine ends with it, and long answers too".into(),
                Home::Service => "the engine runs as a service of your login".into(),
                Home::Others => "your desktop shell keeps the same engine running".into(),
                Home::Moves => "the engine moves, one moment".into(),
            });
        let engine = match home {
            Home::Others => engine.end(
                div()
                    .px(u(8.))
                    .child(icon("check", 18., l.accent))
                    .into_any_element(),
            ),
            _ => {
                let to = self.to.host.clone();
                engine
                    .enabled(home != Home::Moves && argonaut_platform::service::can())
                    .switch(home == Home::Service, move |on, _, cx| {
                        let way = if on { Move::IntoService } else { Move::Back };
                        to.update(cx, |h, cx| h.move_engine(way, cx))
                    })
            }
        };
        set("argonaut")
            .row(
                entry("version")
                    .icon("info-circle")
                    .detail(text)
                    .detail_verbatim()
                    .danger(matches!(stage, Stage::Failed(_)))
                    .end(end),
            )
            .rows(why.is_none().then(|| {
                entry("renews itself")
                    .icon("rocket")
                    .detail("a new version comes in the background, you say when")
                    .switch(host.prefs().updates, self.sets(|p, on| p.updates = on))
            }))
            .row(engine)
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
        let right = self.version(&l, cx);
        two(window, left, right)
    }
}
