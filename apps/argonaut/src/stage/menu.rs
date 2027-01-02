//! Everything that can be done with a screen and has no button of its own over it.
use argonaut_client::{
    protocol::{SceneAct, Text},
    stage::Shown,
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use super::{Design, Stage, sized};
use crate::parts::tall;

const WIDE: f32 = 320.;
const HIGH: f32 = 36.;

#[derive(Clone, Copy, PartialEq)]
enum Do {
    Shot,
    Whole,
    Matrix,
    Record,
    Stop,
    Replay,
    Design,
    Size(&'static str),
    Letters(&'static str),
    Apps,
    Outside,
    Forget,
}
struct Line {
    does: Do,
    sign: &'static str,
    text: String,
    on: bool,
}
fn line(does: Do, sign: &'static str, text: impl Into<String>) -> Line {
    Line {
        does,
        sign,
        text: text.into(),
        on: false,
    }
}
/// What there is for this one, in groups.
fn lines(s: &Shown, again: u64, mac: bool) -> Vec<Vec<Line>> {
    let c = &s.scene;
    let (page, phone) = (&*c.kind == "page", &*c.kind == "phone");
    let mut look = vec![line(Do::Shot, "camera", "a picture of it")];
    if page {
        look.push(line(Do::Whole, "photo", "a picture of the whole page"))
    }
    if page || phone {
        let text = match page {
            true => "phone, tablet and computer at once",
            false => "light, dark and huge letters at once",
        };
        look.push(line(Do::Matrix, "layout-grid", text))
    }
    look.push(line(
        Do::Design,
        "layers-difference",
        "compare it with a picture of the design",
    ));
    let mut film = vec![match c.film {
        true => line(Do::Stop, "player-stop", "end the recording"),
        false => line(Do::Record, "player-record", "record what is done"),
    }];
    if again > 0 && !c.film {
        let text = match again {
            1 => "do the recorded step again".into(),
            n => format!("do the {n} recorded steps again"),
        };
        film.push(line(Do::Replay, "player-play", text))
    }
    let mut out = vec![look, film];
    if page {
        let now = sized(c);
        let of = |name, sign, text: &str| Line {
            on: now == name,
            ..line(Do::Size(name), sign, text)
        };
        out.push(vec![
            of("phone", "device-mobile", "as large as a phone"),
            of("tablet", "device-tablet", "as large as a tablet"),
            of("computer", "device-laptop", "as large as on a computer"),
            of("here", "aspect-ratio", "as large as this place"),
        ]);
        out.push(vec![
            line(Do::Outside, "external-link", "open it in your own browser"),
            line(Do::Forget, "trash", "forget logins and all it has stored"),
        ])
    }
    if phone {
        let mut more = vec![line(Do::Apps, "apps", "its programs")];
        for (size, text) in [
            ("small", "small letters"),
            ("normal", "letters as they are"),
            ("huge", "huge letters"),
        ] {
            more.push(line(Do::Letters(size), "text-recognition", text))
        }
        out.push(more)
    }
    let _ = mac;
    out
}

impl Stage {
    fn does(&mut self, what: Do, id: Text, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
        let act = match what {
            Do::Shot => SceneAct::Shot { id, whole: false },
            Do::Whole => SceneAct::Shot { id, whole: true },
            Do::Matrix => SceneAct::Matrix { id },
            Do::Record => SceneAct::Record { id },
            Do::Stop => SceneAct::Stop { id },
            Do::Replay => SceneAct::Replay { id },
            Do::Letters(size) => SceneAct::Letters {
                id,
                letters: size.into(),
            },
            Do::Apps => SceneAct::Apps { id },
            Do::Forget => SceneAct::Forget { id },
            Do::Size(name) => return self.size(&id, name, cx),
            Do::Design => return self.choose_design(window, cx),
            Do::Outside => {
                let place = self.front(cx).map(|s| s.scene.place.clone());
                return cx.open_url(&place.unwrap_or_default());
            }
        };
        self.act(act, cx)
    }
    fn choose_design(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                this.update(cx, |s, cx| s.compares(path, cx)).ok();
            }
        })
        .detach()
    }
    /// This picture is how it should look.
    pub fn compares(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        self.design = Some(Design { path });
        cx.notify()
    }
    pub(super) fn menu(
        &mut self,
        s: &Shown,
        room: f32,
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.menu.is_some();
        let rise = motion::rise(
            key((k, "menu")),
            open,
            (320., Ease::Back(1.1)),
            (140., Ease::In),
        );
        if !open && rise <= 0. {
            return None;
        }
        let can = self.host.read(cx).desk.stage.can.clone();
        let again = match &s.film {
            Some(f) => f.steps,
            None => can.as_ref().and_then(|c| c.film).unwrap_or(0),
        };
        let id = s.scene.id.clone();
        let born = self.menu.unwrap_or(self.born);
        let mut i = 0;
        let groups: Vec<_> = lines(s, again, can.is_some_and(|c| c.mac))
            .into_iter()
            .enumerate()
            .map(|(g, all)| {
                let rows: Vec<_> = all
                    .into_iter()
                    .map(|it| {
                        i += 1;
                        let (id, does) = (id.clone(), it.does);
                        let back = match it.on {
                            true => l.accent.alpha(0.16),
                            false => transparent_black(),
                        };
                        let text = it.text.clone();
                        let row = tile(
                            ("does", i),
                            Tile::new(back, l.round(12.)),
                            window,
                            cx,
                            |d, _| {
                                d.flex()
                                    .items_center()
                                    .px(u(11.))
                                    .gap(u(11.))
                                    .child(icon(it.sign, 16., l.accent).flex_none())
                                    .child(said(it.text).flex_1().min_w_0())
                            },
                        )
                        .aria_label(SharedString::from(text))
                        .w_full()
                        .h(u(HIGH))
                        .on_click(cx.listener(move |s, _, w, cx| s.does(does, id.clone(), w, cx)));
                        arrive(born).index(i).from(6.).step(10.).wrap(row)
                    })
                    .collect();
                col()
                    .w_full()
                    .when(g > 0, |d| {
                        d.child(div().px(u(11.)).py(u(5.)).child(rule(l)))
                    })
                    .children(rows)
            })
            .collect();
        let (inside, body) = tall("menu", col().w_full().children(groups), window, cx);
        // its edge has a pixel on both sides
        let high = (inside + 17.).min(room - 12.).max(0.);
        let size = 0.9 + 0.1 * rise;
        let card = frost(l)
            .w_full()
            .h(u(high))
            .relative()
            .overflow_hidden()
            .child(div().absolute().inset(u(7.)).child(scroller(
                "menu-roll",
                &self.menu_roll,
                l.under(l.float),
                body,
                window,
            )));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("beside-menu")
                        .absolute()
                        .inset_0()
                        .when(open, |d| {
                            d.occlude().on_click(cx.listener(|s, _, _, cx| {
                                s.menu = None;
                                cx.notify()
                            }))
                        }),
                )
                .child(
                    div()
                        .absolute()
                        .right(u(6.))
                        .top(u(6. - 10. * (1. - rise)))
                        .w(u(WIDE * size))
                        .max_w_full()
                        .opacity((rise * 1.7).clamp(0., 1.))
                        .child(scaled(size, card)),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use argonaut_client::protocol::Scene;
    use core::prelude::v1::test;
    use std::sync::Arc;
    #[test]
    fn a_page_and_a_phone_have_their_own_lines() {
        let of = |kind: &str| Shown {
            scene: Arc::new(Scene {
                kind: kind.into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let has = |s: &Shown, d: Do| lines(s, 0, false).iter().flatten().any(|l| l.does == d);
        assert!(has(&of("page"), Do::Whole) && !has(&of("page"), Do::Apps));
        assert!(has(&of("phone"), Do::Apps) && !has(&of("phone"), Do::Outside));
        assert!(has(&of("app"), Do::Shot) && !has(&of("app"), Do::Matrix));
        assert!(!has(&of("app"), Do::Replay));
    }
}
