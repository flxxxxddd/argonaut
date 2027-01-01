//! Questions that are asked often: each has a name that is typed behind a slash, and blanks that are filled then.
use std::sync::Arc;

use argonaut_client::{
    protocol::{Recipe, RecipeAct, Recipes, Text, blank},
    recipe,
};
use argonaut_ui::{
    area::{Area, AreaEvent, field},
    sets::{Entry, Opens, entry, set},
    *,
};
use gpui::{prelude::*, *};

use super::parts::{Sure, line, two};
use crate::{hands::Hands, parts::caps};

pub struct Kept {
    to: Hands,
    /// the one that is written, also while it goes
    form: Option<Form>,
    open: bool,
    sure: Sure,
    /// the last word of the engine that was heard
    heard: Option<Arc<Recipes>>,
    _sub: Subscription,
}
struct Form {
    /// its name from before, empty for a new one
    was: Text,
    about: Text,
    fresh: bool,
    problem: String,
    name: Entity<Area>,
    text: Entity<Area>,
    _hears: [Subscription; 2],
}
/// What is typed for a name becomes one: small letters, and `-` between the words.
fn slug(text: &str) -> String {
    let words = text.trim().trim_start_matches('/').to_lowercase();
    words.split_whitespace().collect::<Vec<_>>().join("-")
}
impl Form {
    fn new(r: &Recipe, was: &Text, window: &mut Window, cx: &mut Context<Kept>) -> Self {
        let name = cx.new(|cx| {
            Area::new(window, cx)
                .line()
                .hinted("its name, like review")
                .with(&r.name)
        });
        let text = cx.new(|cx| {
            Area::new(window, cx)
                .long()
                .size(13.5)
                .hinted("what to ask. {file} or {what} is a blank that you fill each time")
                .blanks(blank::blanks)
                .with(&r.text)
        });
        text.update(cx, |t, _| t.most(260.));
        let hears = [&name, &text].map(|a| {
            cx.subscribe_in(a, window, |k: &mut Kept, _, e, window, cx| {
                match e {
                    AreaEvent::Submit => k.save(cx),
                    AreaEvent::Changed => {
                        if let Some(f) = &mut k.form {
                            f.problem.clear()
                        }
                    }
                    AreaEvent::Escape => {
                        k.open = false;
                        window.blur(cx)
                    }
                    AreaEvent::Turn(by) if *by > 0 => window.focus_next(cx),
                    AreaEvent::Turn(_) => window.focus_prev(cx),
                    AreaEvent::Paste | AreaEvent::Focus | AreaEvent::Blur => {}
                }
                cx.notify()
            })
        });
        // one that has a name is written on
        let first = if r.name.is_empty() { &name } else { &text };
        window.focus(&first.focus_handle(cx), cx);
        Self {
            was: was.clone(),
            about: r.about.clone(),
            fresh: r.fresh,
            problem: String::new(),
            name,
            text,
            _hears: hears,
        }
    }
}

impl Kept {
    pub fn new(to: Hands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut k = Self {
            _sub: cx.observe(&to.host, |k: &mut Self, _, cx| k.hear(cx)),
            heard: to.host.read(cx).desk.recipe_said.clone(),
            to,
            form: None,
            open: false,
            sure: Sure::default(),
        };
        k.tell(RecipeAct::Look {}, cx);
        if let Some(text) = k.to.host.update(cx, |h, _| h.keeps.take()) {
            let one = Recipe {
                text,
                ..Default::default()
            };
            k.write(&one, &"".into(), window, cx)
        }
        k
    }
    fn tell(&self, act: RecipeAct, cx: &mut App) {
        self.to
            .act(cx, |t, d, _| d.recipe(&t.current, &t.project, act));
    }
    fn all<'a>(&self, cx: &'a App) -> &'a [Recipe] {
        let project = self.to.talk(cx).map_or("", |t| &*t.project);
        self.to.host.read(cx).desk.recipes(project)
    }
    /// The engine has kept it, or says why not.
    fn hear(&mut self, cx: &mut Context<Self>) {
        let now = self.to.host.read(cx).desk.recipe_said.clone();
        let same = match (&now, &self.heard) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() == b.is_none(),
        };
        if let (Some(said), false) = (&now, same)
            && let Some(f) = self.form.as_mut().filter(|_| self.open)
        {
            if said.saved.is_empty() {
                f.problem = said.problem.to_string()
            } else if *said.saved == *slug(f.name.read(cx).text()) {
                self.open = false;
                let was = f.was.clone();
                self.keys(&was, Some(&said.saved), cx)
            }
        }
        self.heard = now;
        cx.notify()
    }
    /// Its shortcut goes along to another name, or away.
    fn keys(&self, was: &str, now: Option<&str>, cx: &mut Context<Self>) {
        if was.is_empty() || now == Some(was) {
            return;
        }
        let now = now.map(recipe::key);
        let was = recipe::key(was);
        self.to.host.update(cx, |h, cx| {
            h.set(cx, |p| {
                if let (Some(keys), Some(now)) = (p.keys.remove(&was), now) {
                    p.keys.insert(now, keys);
                }
            })
        })
    }
    fn write(&mut self, r: &Recipe, was: &Text, window: &mut Window, cx: &mut Context<Self>) {
        self.form = Some(Form::new(r, was, window, cx));
        self.open = true;
        cx.notify()
    }
    fn is_open(&self, name: &str) -> bool {
        self.open && self.form.as_ref().is_some_and(|f| *f.was == *name)
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.form else {
            return;
        };
        let name = slug(f.name.read(cx).text());
        let text = f.text.read(cx).text().trim().to_owned();
        if name.is_empty() || text.is_empty() {
            return;
        }
        if recipe::hidden(&name) {
            f.problem = format!("/{name} is a command of this window already");
            return cx.notify();
        }
        let act = RecipeAct::Save {
            was: f.was.clone(),
            name: name.into(),
            about: f.about.clone(),
            text: text.into(),
            fresh: f.fresh,
        };
        self.tell(act, cx)
    }
    fn form(&self, l: &Look, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.form.as_ref()?;
        let (name, text) = (f.name.read(cx).text(), f.text.read(cx).text());
        let ready = !name.trim().is_empty() && !text.trim().is_empty();
        let asked = blank::asked(text).len();
        let says = match asked {
            _ if !f.problem.is_empty() => f.problem.clone(),
            0 if text.trim().is_empty() => String::new(),
            0 => "it is sent at once".into(),
            1 => "one blank to fill".into(),
            n => format!("{n} blanks, tab goes through them"),
        };
        let was = f.was.clone();
        let drop = (!was.is_empty()).then(|| {
            let sure = self.sure.is(&was);
            btn("drop")
                .icon("trash", 14.)
                .text(if sure { "really delete it" } else { "delete" })
                .on_click(cx.listener(move |k, _, _, cx| {
                    if k.sure.ask(&was, sure_of, cx) {
                        k.open = false;
                        k.keys(&was, None, cx);
                        k.tell(RecipeAct::Drop { name: was.clone() }, cx)
                    }
                }))
        });
        let me = cx.weak_entity();
        let fresh = col()
            .w_full()
            .rounded(u(l.round(15.)))
            .bg(l.fg.alpha(0.04))
            .child(
                entry("in a new chat")
                    .id("fresh")
                    .detail("the one in front stays as it is")
                    .switch(f.fresh, move |on, _, cx| {
                        me.update(cx, |k, cx| {
                            if let Some(f) = &mut k.form {
                                f.fresh = on
                            }
                            cx.notify()
                        })
                        .ok();
                    }),
            );
        Some(
            col()
                .w_full()
                .gap(u(8.))
                .child(line(&f.name, "bookmark", window, cx))
                .child(
                    field(&f.text, "", window, cx)
                        .h_auto()
                        .min_h(u(96.))
                        .items_start()
                        .py(u(11.)),
                )
                .child(fresh)
                .child(
                    row()
                        .w_full()
                        .gap(u(8.))
                        .child(
                            btn("keep")
                                .selected(true)
                                .text("keep it")
                                .enabled(ready)
                                .on_click(cx.listener(|k, _, _, cx| k.save(cx))),
                        )
                        .children(drop)
                        .child(
                            label(says)
                                .flex_1()
                                .min_w_0()
                                .pl(u(4.))
                                .text_size(u(12.))
                                .text_color(if f.problem.is_empty() {
                                    l.muted
                                } else {
                                    l.danger
                                }),
                        ),
                ),
        )
    }
    /// One of the user: a click opens it to be changed.
    fn own(&self, r: &Recipe, l: &Look, window: &Window, cx: &mut Context<Self>) -> Opens {
        let keys = &self.to.host.read(cx).keys;
        let chord = keys
            .of(&recipe::key(&r.name))
            .first()
            .map(|k| k.to_string());
        let mac = keys.mac();
        let open = self.is_open(&r.name);
        let to = self.to.clone();
        let press = btn(SharedString::from(format!("keys-{}", r.name)))
            .bare()
            .square(30.)
            .icon("keyboard", 16.)
            .about("a shortcut for it")
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                to.later(w, cx, |p, w, cx| {
                    p.setting("shortcuts", "your commands", w, cx)
                })
            });
        let detail = match recipe::hidden(&r.name) {
            true => "a command of this window has the same name".into(),
            false => recipe::about(r),
        };
        let one = r.clone();
        let form = open.then(|| self.form(l, window, cx)).flatten();
        entry(format!("/{}", r.name))
            .id(SharedString::from(format!("recipe-{}", r.name)))
            .icon("bookmark")
            .verbatim()
            .detail(detail)
            .detail_verbatim()
            .danger(recipe::hidden(&r.name))
            .end(match chord {
                Some(k) => caps(&k, mac, l).into_any_element(),
                None => press.into_any_element(),
            })
            .opens(
                open,
                cx.listener(move |k, _, w, cx| {
                    if k.is_open(&one.name) {
                        k.open = false;
                        cx.notify()
                    } else {
                        k.write(&one, &one.name, w, cx)
                    }
                }),
                div().w_full().children(form),
            )
    }
    /// One that is not the user's yet.
    fn other(&self, i: usize, r: Recipe, word: &'static str, cx: &mut Context<Self>) -> Entry {
        entry(format!("/{}", r.name))
            .id(SharedString::from(format!("other-{}-{}", r.from, r.name)))
            .icon("bookmark")
            .verbatim()
            .detail(recipe::about(&r))
            .detail_verbatim()
            .end(
                btn(("take", i))
                    .high(32.)
                    .text(word)
                    .on_click(cx.listener(move |k, _, w, cx| k.write(&r, &"".into(), w, cx))),
            )
    }
}
fn sure_of(k: &mut Kept) -> &mut Sure {
    &mut k.sure
}
impl Render for Kept {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(cx);
        let all = self.all(cx).to_vec();
        let of = |from: &str| -> Vec<Recipe> {
            all.iter().filter(|r| &*r.from == from).cloned().collect()
        };
        let (mine, claude, project) = (of("yours"), of("claude"), of("project"));
        let rows: Vec<_> = mine.iter().map(|r| self.own(r, &l, window, cx)).collect();
        let new = self.is_open("");
        let form = new.then(|| self.form(&l, window, cx)).flatten();
        let more = entry("write one")
            .id("new-recipe")
            .icon("plus")
            .detail("its name behind a slash asks it")
            .opens(
                new,
                cx.listener(|k, _, w, cx| {
                    if k.is_open("") {
                        k.open = false;
                        cx.notify()
                    } else {
                        k.write(&Recipe::default(), &"".into(), w, cx)
                    }
                }),
                div().w_full().children(form),
            );
        let mut others = vec![];
        let begin: Vec<Recipe> = recipe::STARTS
            .iter()
            .filter(|(name, _)| !all.iter().any(|r| *r.name == **name))
            .map(|(name, text)| Recipe {
                name: (*name).into(),
                text: (*text).into(),
                from: "start".into(),
                ..Default::default()
            })
            .collect();
        for (title, rows, word) in [
            ("of this project", project, "make it yours"),
            ("of claude code", claude, "make it yours"),
            ("to begin with", begin, "take it"),
        ] {
            if rows.is_empty() {
                continue;
            }
            let i = others.len();
            let rows = rows.into_iter().enumerate();
            let rows: Vec<_> = rows
                .map(|(n, r)| self.other(100 * i + n, r, word, cx))
                .collect();
            others.push(set(title).index(i + 1).rows(rows))
        }
        two(
            window,
            col()
                .child(set("your commands").rows(rows).row(more))
                .child(
                    quiet("each one is a file in the folder of the settings", &l)
                        .px(u(6.))
                        .pb(u(14.)),
                ),
            col().children(others),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn words_become_a_name() {
        assert_eq!(slug(" /Look at It "), "look-at-it");
        assert_eq!(slug("Ревью"), "ревью");
        assert_eq!(slug("/"), "");
    }
}
