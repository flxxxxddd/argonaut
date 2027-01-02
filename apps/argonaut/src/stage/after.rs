//! What has come of something that was done with a screen: a picture, a video with its steps, the same page at several
//! sizes, the programs of a phone. It lies over the picture until it is put away.
use std::{path::Path, sync::Arc};

use argonaut_client::{
    protocol::{SceneAct, SceneNote, Text},
    stage::Shown,
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use super::{Stage, glass::fit, split::split};

fn here<T>(it: &Arc<T>) -> usize {
    Arc::as_ptr(it) as *const u8 as usize
}
/// A good word goes by itself after so long, in seconds.
const GOOD: f32 = 7.;

/// Between pictures that stand side by side, and what the name under one of them takes.
const AIR: f32 = 14.;
const NAME: f32 = 26.;

/// How high pictures can be that stand in rows, so that all of them are seen at once.
fn high(all: &[(f32, f32)], room: (f32, f32)) -> f32 {
    let fits = |high: f32| {
        let (mut x, mut rows) = (0., 1.);
        for (w, h) in all {
            let w = (w * high / h.max(1.)).min(room.0);
            if x > 0. && x + AIR + w > room.0 {
                (x, rows) = (0., rows + 1.)
            }
            x += if x > 0. { AIR + w } else { w };
        }
        rows * (high + NAME + AIR) - AIR <= room.1
    };
    let found = (12..=60).rev().map(|n| n as f32 * 10.).find(|h| fits(*h));
    found.unwrap_or(120.)
}

impl Stage {
    fn past(&mut self, it: usize, cx: &mut Context<Self>) {
        self.past.insert(it);
        cx.notify()
    }
    /// It is put into the next question of the chat.
    fn along(&mut self, path: &Text, cx: &mut Context<Self>) {
        let path = path.to_string();
        self.host.update(cx, |h, cx| {
            let id = super::of_key(&h.desk, &h.desk.stage.whose).unwrap_or(h.desk.front);
            h.with_talk(id, cx, |t, _, now| t.add([path.into()], now));
        })
    }
    pub(super) fn over(
        &mut self,
        s: &Shown,
        room: (f32, f32),
        k: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = vec![];
        if let Some(d) = &self.design {
            let path = d.path.clone();
            out.push(self.design(s, path, room, k, l, window, cx))
        }
        if let Some(c) = s.cells.clone().filter(|c| !self.past.contains(&here(c))) {
            out.push(self.cells(&c, room, l, cx))
        }
        if let Some(a) = s.apps.clone().filter(|a| !self.past.contains(&here(a))) {
            out.push(self.apps(s, &a, room, l, window, cx))
        }
        // what lies over all of it has the place for itself
        let full = !out.is_empty();
        let mut low: Vec<AnyElement> = vec![];
        if let Some(f) = s
            .film
            .clone()
            .filter(|f| !full && !self.past.contains(&here(f)))
        {
            low.push(self.filmed(s, &f, l, cx))
        }
        if let Some(p) = s
            .shot
            .clone()
            .filter(|p| !full && !self.past.contains(&here(p)))
        {
            low.push(self.shot(&p, l, cx))
        }
        let note = self.host.read(cx).desk.stage.note.clone();
        let of = |n: &SceneNote| n.id == s.scene.id || n.id.is_empty();
        if let Some(n) = note.filter(|n| of(n) && !self.past.contains(&here(n))) {
            low.extend(self.note(&n, l, cx))
        }
        // what the agent does there
        let does = window.use_keyed_state("does", cx, |_, _| Text::default());
        if !s.scene.does.is_empty() {
            does.update(cx, |d, _| *d = s.scene.does.clone())
        }
        let part = motion::rise(
            key((k, "does")),
            !s.scene.does.is_empty(),
            (260., Ease::Back(1.4)),
            (240., Ease::In),
        );
        if part > 0. {
            let text = one_line(&does.read(cx).chars().take(80).collect::<String>());
            low.push(
                frost(l)
                    .flex()
                    .items_center()
                    .gap(u(9.))
                    .h(u(38.))
                    .px(u(14.))
                    .rounded(u(l.round(14.)))
                    .border_color(l.accent.alpha(0.7))
                    .opacity(part.clamp(0., 1.))
                    .child(icon("hand-click", 16., l.accent).flex_none())
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(u(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(shine(text, true, l.fg, cx)),
                    )
                    .into_any_element(),
            )
        }
        if !low.is_empty() {
            out.push(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(u(12.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(u(8.))
                    .px(u(12.))
                    .children(low)
                    .into_any_element(),
            )
        }
        out
    }
    fn shut(&self, id: &'static str, it: usize, cx: &mut Context<Self>) -> Btn {
        btn(id)
            .square(32.)
            .bare()
            .icon("x", 14.)
            .about("put it away")
            .on_click(cx.listener(move |s, _, _, cx| s.past(it, cx)))
    }
    fn card(&self, l: &Look) -> Div {
        frost(l)
            .max_w_full()
            .rounded(u(l.round(18.)))
            .p(u(8.))
            .flex()
            .items_center()
            .gap(u(10.))
    }
    fn note(&mut self, n: &Arc<SceneNote>, l: &Look, cx: &mut Context<Self>) -> Option<AnyElement> {
        let it = here(n);
        let since = match self.noted {
            Some((was, at)) if was == it => at,
            _ => {
                let now = motion::now();
                self.noted = Some((it, now));
                now
            }
        };
        if n.good {
            let gone = motion::now().saturating_duration_since(since).as_secs_f32();
            if gone > GOOD {
                return None;
            }
            motion::dozes()
        }
        let card = self
            .card(l)
            .pl(u(14.))
            .child(match n.good {
                true => icon("check", 16., l.accent).flex_none(),
                false => icon("alert-triangle", 16., l.danger).flex_none(),
            })
            .child(
                div()
                    .min_w_0()
                    .max_w(u(420.))
                    .text_size(u(13.))
                    .child(n.text.to_string()),
            )
            .child(self.shut("note-shut", it, cx));
        Some(arrive(since).from(14.).wrap(card))
    }
    fn shot(
        &mut self,
        p: &Arc<argonaut_client::protocol::SceneShot>,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let it = here(p);
        let (path, file) = (p.path.clone(), p.path.clone());
        let show = p.path.clone();
        let high = 54.;
        let wide = (high * (p.w / p.h.max(1.)) as f32).clamp(24., 110.);
        self.card(l)
            .child(
                div()
                    .id("shot")
                    .flex_none()
                    .w(u(wide))
                    .h(u(high))
                    .rounded(u(8.))
                    .overflow_hidden()
                    .cursor_pointer()
                    .child(
                        img(Path::new(&*p.path).to_path_buf())
                            .size_full()
                            .rounded(u(8.))
                            .object_fit(ObjectFit::Cover),
                    )
                    .on_click(move |_, _, cx| cx.open_with_system(Path::new(&*show))),
            )
            .child(
                btn("shot-along")
                    .high(34.)
                    .icon("message", 15.)
                    .text("to the question")
                    .selected(true)
                    .about("it goes along with the next question")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.along(&path, cx);
                        s.past(it, cx)
                    })),
            )
            .child(
                btn("shot-copy")
                    .square(34.)
                    .icon("copy", 15.)
                    .about("copy the picture")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        crate::clip::picture(Path::new(&*file), cx);
                        s.past(it, cx)
                    })),
            )
            .child(self.shut("shot-shut", it, cx))
            .into_any_element()
    }
    fn filmed(
        &mut self,
        s: &Shown,
        f: &Arc<argonaut_client::protocol::SceneFilm>,
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let it = here(f);
        let id = s.scene.id.clone();
        let words = f.words.clone();
        let name = super::title(&s.scene);
        let steps = match f.steps {
            1 => "1 step".to_owned(),
            n => format!("{n} steps"),
        };
        let about = format!("{steps}, {:.0} s", f.seconds);
        let video = f.video.clone();
        self.card(l)
            .flex_wrap()
            .pl(u(14.))
            .child(icon("video", 17., l.accent).flex_none())
            .child(label(about).flex_none().font_weight(FontWeight::BOLD))
            .when_some(video, |d, v| {
                d.child(
                    btn("film-watch")
                        .high(34.)
                        .icon("player-play", 15.)
                        .text("watch")
                        .on_click(move |_, _, cx| cx.open_with_system(Path::new(&*v))),
                )
            })
            .child(
                btn("film-again")
                    .high(34.)
                    .icon("refresh", 15.)
                    .text("do it again")
                    .about("the same steps, one after the other")
                    .on_click(self.acts(move || SceneAct::Replay { id: id.clone() }, cx)),
            )
            .child(
                btn("film-fix")
                    .high(34.)
                    .icon("bug", 15.)
                    .text("it goes wrong here")
                    .selected(true)
                    .about("the agent gets the steps, does them again and looks for the reason")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let text = format!(
                            "Something goes wrong on the screen {name} when this is done:\n\n{words}\n\nDo these steps again, see what is wrong, find out why, and fix it."
                        );
                        s.asks(text, vec![], cx);
                        s.past(it, cx)
                    })),
            )
            .child(self.shut("film-shut", it, cx))
            .into_any_element()
    }
    /// The same page at several sizes, side by side.
    fn cells(
        &mut self,
        c: &Arc<argonaut_client::protocol::SceneCells>,
        room: (f32, f32),
        l: &Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let it = here(c);
        let paths: Vec<Text> = c.cells.iter().map(|c| c.path.clone()).collect();
        let sizes: Vec<_> = c.cells.iter().map(|c| (c.w as f32, c.h as f32)).collect();
        let high = high(&sizes, (room.0 - 24., room.1 - 68.));
        let all = c.cells.iter().enumerate().map(|(i, cell)| {
            let part = (high / cell.h.max(1.) as f32).min((room.0 - 40.) / cell.w.max(1.) as f32);
            let (w, h) = (cell.w as f32 * part, cell.h as f32 * part);
            let path = cell.path.clone();
            col()
                .flex_none()
                .gap(u(6.))
                .items_center()
                .child(
                    div()
                        .id(("cell", i))
                        .w(u(w))
                        .h(u(h))
                        .rounded(u(10.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(l.line)
                        .cursor_pointer()
                        .child(
                            img(Path::new(&*cell.path).to_path_buf())
                                .size_full()
                                .rounded(u(10.))
                                .object_fit(ObjectFit::Fill),
                        )
                        .on_click(move |_, _, cx| cx.open_with_system(Path::new(&*path))),
                )
                .child(
                    label(cell.name.to_string())
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
        });
        div()
            .absolute()
            .inset_0()
            .rounded(u(l.round(16.)))
            .bg(look::tint(l.bg.alpha(1.), l.card))
            .occlude()
            .child(
                col()
                    .size_full()
                    .p(u(12.))
                    .gap(u(10.))
                    .child(
                        row()
                            .w_full()
                            .gap(u(8.))
                            .child(
                                label("all at once")
                                    .flex_1()
                                    .text_size(u(15.))
                                    .font_weight(FontWeight::BOLD),
                            )
                            .child(
                                btn("cells-along")
                                    .high(34.)
                                    .icon("wand", 15.)
                                    .text("what is wrong here?")
                                    .selected(true)
                                    .about("the agent looks at all of them, and puts it right")
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        let text = "This is the same screen at several sizes, and in the dark. Look for what does not fit, overflows or cannot be read, and put it right.";
                                        s.asks(text.into(), paths.clone(), cx);
                                        s.past(it, cx)
                                    })),
                            )
                            .child(self.shut("cells-shut", it, cx)),
                    )
                    .child(
                        div()
                            .id("cells")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .w_full()
                                    .flex()
                                    .flex_wrap()
                                    .justify_center()
                                    .gap(u(AIR))
                                    .children(all),
                            ),
                    ),
            )
            .into_any_element()
    }
    fn apps(
        &mut self,
        s: &Shown,
        all: &Arc<Vec<argonaut_client::protocol::Called>>,
        room: (f32, f32),
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let it = here(all);
        let id = s.scene.id.clone();
        let rows: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let (id, app) = (id.clone(), a.id.to_string());
                let (name, about) = (a.name.to_string(), a.id.to_string());
                tile(
                    ("app", i),
                    Tile::new(transparent_black(), l.round(12.)),
                    window,
                    cx,
                    |d, _| {
                        d.flex()
                            .items_center()
                            .px(u(11.))
                            .gap(u(11.))
                            .child(icon("app-window", 16., l.accent).flex_none())
                            .child(said(name).flex_1().min_w_0())
                            .child(quiet(about, l).flex_initial().min_w_0().truncate())
                    },
                )
                .w_full()
                .h(u(36.))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let (id, address) = (id.clone(), app.clone());
                    s.act(SceneAct::Go { id, address }, cx);
                    s.past(it, cx)
                }))
            })
            .collect();
        let none = rows.is_empty();
        frost(l)
            .absolute()
            .top(u(8.))
            .left(u(8.))
            .w(u((room.0 - 16.).min(420.)))
            .max_h(u(room.1 - 16.))
            .rounded(u(l.round(18.)))
            .p(u(8.))
            .flex()
            .flex_col()
            .child(
                row()
                    .w_full()
                    .pl(u(11.))
                    .child(
                        label("programs of this phone")
                            .flex_1()
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(self.shut("apps-shut", it, cx)),
            )
            .child(
                div()
                    .id("apps")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows)
                    .when(none, |d| d.child(sets::empty("apps", "there are none", l))),
            )
            .into_any_element()
    }
    /// The picture of the design on the left of the line, the screen on its right.
    #[allow(clippy::too_many_arguments)]
    fn design(
        &mut self,
        s: &Shown,
        path: std::path::PathBuf,
        room: (f32, f32),
        _: u64,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = &s.scene;
        let size = (c.size.w as f32, c.size.h as f32);
        let to = fit(size, c.size.hand || &*c.kind == "phone", room);
        let (id, file) = (c.id.clone(), path.to_string_lossy().into_owned());
        let halves = split(
            "design",
            (to.wide, to.high),
            path,
            None,
            to.round,
            window,
            cx,
        );
        let card = self
            .card(l)
            .pl(u(14.))
            .child(icon("layers-difference", 16., l.accent).flex_none())
            .child(label("the design on the left, the screen on the right").min_w_0().truncate())
            .child(
                btn("design-match")
                    .high(34.)
                    .icon("wand", 15.)
                    .text("make it the same")
                    .selected(true)
                    .about("the agent compares the two and goes on until they are alike")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let text = format!(
                            "Make screen {id} look exactly like the design in the picture. Compare the two with the screen tool after each change, and go on until nothing that one can see is different."
                        );
                        s.asks(text, vec![file.clone().into()], cx);
                        s.design = None;
                        cx.notify()
                    })),
            )
            .child(
                btn("design-shut")
                    .square(32.)
                    .bare()
                    .icon("x", 14.)
                    .about("put it away")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.design = None;
                        cx.notify()
                    })),
            );
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(halves),
            )
            .child(
                div()
                    .absolute()
                    .bottom(u(12.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .px(u(12.))
                    .child(card),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    #[test]
    fn pictures_are_as_large_as_they_all_fit() {
        let phone = (390., 844.);
        assert_eq!(high(&[phone; 3], (700., 500.)), 470.);
        // one row of five is too wide, so there are two of them
        let pages = [phone, phone, (820., 1180.), (1280., 800.), (1280., 800.)];
        let h = high(&pages, (680., 500.));
        assert!((180. ..240.).contains(&h), "{h}");
        assert_eq!(high(&[phone; 40], (300., 200.)), 120.);
    }
}
