//! A question that was kept comes into the field, and its blanks are gone through with tab.
use argonaut_client::{
    protocol::{Recipe, blank},
    recipe,
};
use gpui::*;

use crate::column::Column;

impl Column {
    /// Where there is something to fill in, as long as the question is one of those that were kept.
    fn blanks(&self, cx: &App) -> Vec<std::ops::Range<usize>> {
        let text = self.foot.area.read(cx).text();
        let names = self.foot.blanks.borrow();
        let all = blank::blanks(text).into_iter();
        all.filter(|r| names.iter().any(|n| text[r.start + 1..r.end - 1] == **n))
            .collect()
    }
    /// The next blank is picked, and behind the last one the first. False when all are filled.
    pub fn next_blank(&mut self, by: i32, cx: &mut Context<Self>) -> bool {
        let all = self.blanks(cx);
        if all.is_empty() {
            return false;
        }
        let here = self.foot.area.read(cx).span();
        let to = match by > 0 {
            true => all.iter().find(|r| r.start >= here.end).unwrap_or(&all[0]),
            false => {
                let before = all.iter().rev().find(|r| r.end <= here.start);
                before.unwrap_or(&all[all.len() - 1])
            }
        };
        let to = to.clone();
        let area = self.foot.area.clone();
        let name = area.read(cx).text()[to.start + 1..to.end - 1].to_owned();
        if by > 0 && blank::is_file(&name) {
            // the list of files opens over it
            area.update(cx, |a, cx| a.swap(to, "@", cx));
            let text = area.read(cx).text().to_owned();
            self.act(cx, |t, _, now| t.write(text, now));
        } else {
            area.update(cx, |a, cx| a.pick(to, cx))
        }
        cx.notify();
        true
    }
    /// The key that went from blank to blank goes to the end when all of them are filled, and means something else after
    /// that.
    pub fn past_blanks(&mut self, cx: &mut Context<Self>) -> bool {
        let some = !self.foot.blanks.borrow().is_empty();
        if some {
            self.foot.blanks.borrow_mut().clear();
            self.foot.area.update(cx, |a, cx| a.end(cx))
        }
        some
    }
    /// One is asked by its name. What is written already goes into its blanks.
    pub fn call_recipe(
        &mut self,
        name: &str,
        given: &str,
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.small {
            let (name, given) = (name.to_owned(), given.to_owned());
            return self.page(window, cx, move |p, w, cx| {
                p.recipe(&name, &given, send, w, cx)
            });
        }
        let Some(t) = self.talk(cx) else { return };
        let (project, draft) = (t.project.clone(), t.draft.clone());
        let used = !t.current.is_empty() || t.sent();
        let all = self.host.read(cx).desk.recipes(&project);
        let Some(r) = recipe::named(all, name).cloned() else {
            return;
        };
        let (given, send) = recipe::given(&draft, given, send);
        if r.fresh && used {
            self.act(cx, |t, d, now| t.fresh(d, now));
        }
        self.take_recipe(&r, &given, send, window, cx)
    }
    /// It is sent when nothing is missing and the user wants that, or stands in the field and can be changed. What is
    /// `given` goes into its blanks.
    pub fn take_recipe(
        &mut self,
        r: &Recipe,
        given: &str,
        send: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut text = r.text.to_string();
        if blank::asked(&text).contains(&"clipboard") {
            let words = cx.read_from_clipboard().and_then(|c| c.text());
            let words = words.filter(|t| !t.trim().is_empty());
            text = blank::put(&text, "clipboard", words.unwrap_or_default().trim_end())
        }
        let before = text;
        let text = blank::filled(&before, given);
        // what was given is no blank, also when it looks like one
        let left: Vec<String> = blank::asked(&before)
            .into_iter()
            .filter(|n| text.contains(&format!("{{{n}}}")))
            .map(str::to_owned)
            .collect();
        let all = left.is_empty();
        *self.foot.blanks.borrow_mut() = left;
        if all && send && &*r.from != "project" {
            self.ask(&text, cx);
            return;
        }
        let area = self.foot.area.clone();
        area.update(cx, |a, cx| {
            let whole = 0..a.text().len();
            a.swap(whole, &text, cx)
        });
        self.act(cx, |t, _, now| {
            t.write(text, now);
            if send && &*r.from == "project" && recipe::args(r).is_empty() {
                t.hint(
                    "it is from this project, look at it before you send it",
                    now,
                )
            }
        });
        self.focus_in(window, cx);
        if !all {
            let first = self.blanks(cx).first().map_or(0, |r| r.start);
            area.update(cx, |a, cx| a.pick(first..first, cx));
            self.next_blank(1, cx);
        }
    }
}
