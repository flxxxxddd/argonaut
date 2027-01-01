//! The menu over the composer. It opens upwards while a slash is typed, or an `@` for a file.
use argonaut_client::{
    protocol::{Path, Recipe, mention, seek},
    recipe,
    slash::{Slash, rows, typing},
};
use argonaut_ui::{motion::Ease, motion::key, *};
use gpui::{prelude::*, *};

use crate::{column::Column, hands::Hands};

pub(crate) const LINE: f32 = 46.;

/// One line of the menu.
#[derive(Clone)]
pub enum Offer {
    Slash(&'static Slash),
    /// one that the user has kept
    Recipe(Recipe),
    File(Path),
}

impl Column {
    /// What is offered right now.
    pub(crate) fn offers(&self, window: &Window, cx: &App) -> Vec<Offer> {
        let area = self.foot.area.read(cx);
        if self.foot.dismissed || !area.focused(window) {
            return vec![];
        }
        if self.foot.naming.is_some() {
            let found = self.talk(cx).and_then(|t| t.paths.as_ref());
            return found.map_or(vec![], |p| {
                p.found.iter().cloned().map(Offer::File).collect()
            });
        }
        if typing(area.text()).is_none() {
            return vec![];
        }
        let project = self.talk(cx).map_or("", |t| &*t.project);
        let kept = self.host.read(cx).desk.recipes(project);
        let own = recipe::rows(kept, area.text()).into_iter().cloned();
        let mut out: Vec<_> = own.map(Offer::Recipe).collect();
        // what the page does is not done in the small window
        if !self.small {
            out.extend(rows(area.text()).into_iter().map(Offer::Slash))
        }
        // of those that are only said to be like it, none comes before one with this name
        let word = typing(area.text()).unwrap_or_default();
        out.sort_by_key(|o| match o {
            _ if word.is_empty() => false,
            Offer::Recipe(r) => !r.name.starts_with(&word),
            Offer::Slash(c) => {
                !c.name.starts_with(&word) && !c.also.iter().any(|a| a.starts_with(&word))
            }
            Offer::File(_) => false,
        });
        out
    }
    /// The name of a file is being written, or not any more.
    pub fn follow_name(&mut self, cx: &mut Context<Self>) {
        let area = self.foot.area.read(cx);
        let now = match self.by_hand(area.text(), cx) {
            Some(_) => None,
            None => mention::typing(area.text(), area.cursor()).map(|(at, q)| (at, q.to_owned())),
        };
        if now == self.foot.naming {
            return;
        }
        let same = matches!((&now, &self.foot.naming), (Some(a), Some(b)) if a.0 == b.0);
        if !same {
            self.foot.dismissed = false
        }
        self.foot.naming = now.clone();
        self.foot.at = 0;
        if let Some((_, q)) = now {
            self.act(cx, |t, d, _| {
                if !same {
                    t.paths = None
                }
                t.look_for(&q, d)
            });
        }
        cx.notify()
    }
    /// The file is named in the text. A folder can be gone into instead.
    fn take_file(&mut self, p: &Path, into: bool, cx: &mut Context<Self>) {
        let Some((at, _)) = self.foot.naming.clone() else {
            return;
        };
        let (from, rest) = {
            let area = self.foot.area.read(cx);
            (area.cursor(), area.text()[area.cursor()..].to_owned())
        };
        // the cursor may stand in the middle of a name
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let into = into && p.path.ends_with('/');
        let mut name = mention::written(&p.path);
        if into {
            name.truncate(name.trim_end_matches('"').len())
        } else if end == rest.len() {
            name.push(' ')
        }
        let area = self.foot.area.clone();
        area.update(cx, |a, cx| a.swap(at..from + end, &name, cx));
        // the draft is the same at once, or the field would follow the one of before
        let text = area.read(cx).text().to_owned();
        self.act(cx, |t, _, now| {
            t.write(text, now);
            if !into {
                t.name(p)
            }
        });
        if !into {
            self.next_blank(1, cx);
        }
    }
    fn take(&mut self, o: &Offer, window: &mut Window, cx: &mut Context<Self>) {
        match o {
            Offer::Slash(c) => self.run_slash(c.name, "", window, cx),
            Offer::Recipe(r) => {
                let name = r.name.clone();
                self.call_recipe(&name, "", true, window, cx)
            }
            Offer::File(p) => self.take_file(p, false, cx),
        }
    }
    /// True when the menu has taken the key.
    pub fn slash_key(&mut self, k: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let all = self.offers(window, cx);
        if all.is_empty() {
            return false;
        }
        let (at, n) = (self.foot.at.min(all.len() - 1), all.len());
        match k {
            "up" => self.foot.at = (at + n - 1) % n,
            "down" => self.foot.at = (at + 1) % n,
            "escape" => self.foot.dismissed = true,
            "tab" => match &all[at] {
                Offer::Slash(c) => {
                    let text = format!("/{}{}", c.name, if c.args.is_empty() { "" } else { " " });
                    self.act(cx, |t, _, now| t.write(text, now));
                    self.follow_draft(cx)
                }
                Offer::Recipe(r) => {
                    let name = r.name.clone();
                    self.call_recipe(&name, "", false, window, cx)
                }
                Offer::File(p) => self.take_file(p, true, cx),
            },
            "enter" => self.take(&all[at].clone(), window, cx),
            _ => return false,
        }
        true
    }
    fn run_slash(&mut self, name: &str, rest: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (name, rest) = (name.to_owned(), rest.to_owned());
        self.page(window, cx, move |p, w, cx| {
            if p.off(&name, cx).is_empty() {
                p.command(&name, &rest, w, cx)
            }
        })
    }
    pub fn slash_menu(
        &mut self,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let l = look(cx);
        let all = self.offers(window, cx);
        let shown = !all.is_empty();
        if shown {
            // what was in it stays until it is closed
            self.offered = all
        }
        let k = own(&"slash".into(), window);
        let rise = motion::rise(
            key((k, "rise")),
            shown,
            (320., Ease::Back(1.)),
            (150., Ease::In),
        );
        if rise <= 0. {
            return None;
        }
        let n = self.offered.len();
        let high = motion::go(
            key((k, "high")),
            (n as f32 * LINE + 14.).min(330.),
            220.,
            Ease::Out,
        );
        let list = self.offer_list(k, high - 14., to, window, cx);
        let card = frost(&l)
            .rounded(u(l.round(22.)))
            .w_full()
            .h(u(high))
            .p(u(7.))
            .child(list);
        let small = 0.94 + 0.06 * rise;
        Some(
            div()
                .absolute()
                .left_0()
                .bottom(relative(1.))
                .w(relative(small))
                .pb(u(8.))
                .opacity((rise * 1.6).clamp(0., 1.))
                .child(
                    div()
                        .relative()
                        .top(u(14. * (1. - rise)))
                        .child(scaled(small, card)),
                )
                .into_any_element(),
        )
    }
    /// The lines of it, with a light behind the one that is picked. `room` is how high they are seen.
    pub(crate) fn offer_list(
        &mut self,
        k: u64,
        room: f32,
        to: &Hands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let l = look(cx);
        let all = self.offered.clone();
        let at = self.foot.at.min(all.len().saturating_sub(1));
        let glide = motion::go(key((k, "glide")), at as f32 * LINE, 170., Ease::Out);
        let scroll = window
            .use_keyed_state("slash-scroll", cx, |_, _| ScrollHandle::new())
            .read(cx)
            .clone();
        // the line that is picked stays in sight
        if motion::since(key((k, "at")), at) == Some(0.) {
            let one = at_(1., window);
            let top = at as f32 * LINE;
            let now = -f32::from(scroll.offset().y) / one;
            let to = now.min(top).max(top + LINE - room);
            scroll.set_offset(point(px(0.), px(-to * one)))
        }
        let letters = self.foot.naming.as_ref().map(|n| n.1.clone());
        let lines: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let now = i == at;
                let line = match o {
                    Offer::Slash(c) => command(c, now, to, &l, cx),
                    Offer::Recipe(r) => kept(r, now, &l),
                    Offer::File(p) => file(p, letters.as_deref().unwrap_or_default(), now, &l),
                };
                let o = o.clone();
                line.id(("slash", i))
                    .h(u(LINE))
                    .w_full()
                    .px(u(14.))
                    .gap(u(12.))
                    .cursor_pointer()
                    .on_mouse_move(cx.listener(move |c, _, _, cx| {
                        if c.foot.at != i {
                            c.foot.at = i;
                            cx.notify()
                        }
                    }))
                    .on_click(cx.listener(move |c, _, w, cx| {
                        cx.stop_propagation();
                        c.take(&o, w, cx)
                    }))
            })
            .collect();
        div()
            .id("slash-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .relative()
            .child(lit(glide, LINE, &l))
            .child(col().w_full().children(lines))
    }
}
/// What lies behind the line that is picked.
pub(crate) fn lit(top: f32, high: f32, l: &Look) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(u(top))
        .h(u(high))
        .rounded(u(l.round(15.)))
        .bg(l.accent.alpha(0.16))
}
fn command(c: &'static Slash, now: bool, to: &Hands, l: &Look, cx: &App) -> Div {
    let page = to.page.upgrade();
    let why = page.map_or(String::new(), |p| p.read(cx).off(c.name, cx).to_string());
    let off = !why.is_empty();
    let about = if off {
        why
    } else if c.paid {
        format!("{} · asks the model", c.about)
    } else {
        c.about.into()
    };
    row()
        .opacity(if off { 0.45 } else { 1. })
        .child(icon(c.icon, 18., if now { l.accent } else { l.muted }))
        .child(
            said(format!("/{}", c.name))
                .flex_none()
                .text_size(u(14.))
                .text_color(if now { l.accent } else { l.fg }),
        )
        .when(!c.args.is_empty(), |d| {
            d.child(
                said(c.args)
                    .flex_none()
                    .text_size(u(12.))
                    .text_color(l.muted.alpha(0.7)),
            )
        })
        .child(
            label(about)
                .flex_1()
                .text_right()
                .text_size(u(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(l.muted),
        )
}
/// One of the user, with its blanks and where it is from.
fn kept(r: &Recipe, now: bool, l: &Look) -> Div {
    let small = |text: String, ink: Hsla| {
        said(text)
            .text_size(u(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink)
    };
    let from = match &*r.from {
        "project" => "this project",
        "claude" => "claude code",
        _ => "",
    };
    let args = recipe::args(r);
    row()
        .child(icon("bookmark", 18., if now { l.accent } else { l.muted }))
        .child(
            said(format!("/{}", r.name))
                .flex_none()
                .max_w(relative(0.4))
                .text_size(u(14.))
                .text_color(if now { l.accent } else { l.fg }),
        )
        .when(!args.is_empty(), |d| {
            d.child(
                small(args, l.accent.alpha(0.75))
                    .flex_none()
                    .max_w(relative(0.35)),
            )
        })
        .child(small(recipe::about(r), l.muted).flex_1().text_right())
        .when(!from.is_empty(), |d| {
            d.child(small(from.into(), l.accent).flex_none())
        })
}
/// What kind of thing a path is, as a sign.
pub fn sign(path: &str) -> &'static str {
    const CODE: [&str; 34] = [
        "rs", "py", "js", "ts", "tsx", "jsx", "go", "c", "h", "cpp", "hpp", "cs", "java", "kt",
        "swift", "rb", "php", "lua", "sh", "fish", "zsh", "qml", "html", "css", "scss", "sql",
        "json", "toml", "yaml", "yml", "xml", "zig", "vue", "kdl",
    ];
    let end = path.rsplit('.').next().unwrap_or_default().to_lowercase();
    match &*end {
        _ if path.ends_with('/') => "folder",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "avif" | "heic" | "bmp" => "photo",
        e if CODE.contains(&e) => "file-code",
        _ => "file",
    }
}
/// A file by its name, and where it is.
fn file(p: &Path, letters: &str, now: bool, l: &Look) -> Div {
    let whole = p.path.trim_end_matches('/');
    let (at, name) = whole.rsplit_once('/').unwrap_or(("", whole));
    let folder = p.path.ends_with('/');
    let want = letters.trim_end_matches('/').rsplit('/').next();
    let lit = HighlightStyle {
        color: Some(l.accent),
        ..Default::default()
    };
    let places = seek::places(name, want.unwrap_or_default());
    let name = StyledText::new(name.to_owned())
        .with_highlights(places.into_iter().take(1).map(|r| (r, lit)));
    row()
        .child(icon(
            sign(&p.path),
            18.,
            if now { l.accent } else { l.muted },
        ))
        .child(
            line()
                .flex_none()
                .max_w(relative(0.6))
                .text_size(u(14.))
                .child(name),
        )
        .child(
            said(at.to_owned())
                .flex_1()
                .text_size(u(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(l.muted),
        )
        .when(p.near, |d| {
            d.child(
                label("in this chat")
                    .flex_none()
                    .text_size(u(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(l.accent),
            )
        })
        .when(folder && now, |d| {
            d.child(
                label("tab goes into it")
                    .flex_none()
                    .text_size(u(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(l.muted),
            )
        })
}
fn at_(n: f32, window: &Window) -> f32 {
    f32::from(argonaut_ui::at(n, window))
}
