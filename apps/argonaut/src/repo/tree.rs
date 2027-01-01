//! The left side: the branch and its server, the files with a tick for the next commit, and the message for it.
use argonaut_client::{
    protocol::{Changed, Git, GitAct, GitSaid, Text},
    review::Review,
    words::one_line,
};
use argonaut_ui::{
    area::field,
    marks::Kind,
    motion::{Ease, key},
    *,
};
use gpui::{prelude::*, *};

use super::Repo;
use crate::{side::changes::tick, time};

/// A file in the list is so high.
const HIGH: f32 = 40.;
/// So many branches are shown, the rest is found by its name.
const MANY: usize = 7;

/// `3 files`
pub fn files(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}
fn commits(n: u64) -> String {
    match n {
        1 => "1 commit".into(),
        n => format!("{n} commits"),
    }
}
pub fn sign(f: &Changed, l: &Look) -> (&'static str, Hsla) {
    match &*f.state {
        "new" => ("plus", l.accent),
        "gone" => ("minus", l.danger),
        "moved" => ("route", l.muted),
        "clash" => ("alert-triangle", l.danger),
        _ => ("pencil", l.amber),
    }
}
/// How the branch and the one on the server are to each other.
fn stands(g: &Git) -> String {
    let doing = match &*g.doing {
        "" => String::new(),
        d => format!("a {d} is not done yet"),
    };
    match () {
        _ if !doing.is_empty() => doing,
        _ if g.branch.is_empty() => "a commit, and no branch".into(),
        _ if !g.born => "nothing was committed yet".into(),
        _ if !g.remote => "only on this computer".into(),
        _ if g.upstream.is_empty() => "not on the server yet".into(),
        _ if g.ahead > 0 && g.behind > 0 => {
            format!("{} here, {} there", commits(g.ahead), g.behind)
        }
        _ if g.ahead > 0 => format!("{} not pushed", commits(g.ahead)),
        _ if g.behind > 0 => format!("{} to pull", commits(g.behind)),
        _ => format!("the same as {}", g.upstream),
    }
}
fn card(l: &Look) -> Div {
    div()
        .w_full()
        .flex_none()
        .rounded(u(l.round(18.)))
        .bg(l.card)
}

impl Repo {
    /// This file comes into sight.
    pub(super) fn reveal(&self, i: usize, window: &Window) {
        let one = f32::from(at(1., window));
        let seen = f32::from(self.files.handle.bounds().size.height);
        let (y, now) = (
            i as f32 * HIGH * one,
            -f32::from(self.files.handle.offset().y),
        );
        if y < now {
            self.files.to(y - 10. * one)
        } else if y + HIGH * one > now + seen {
            self.files.to(y + (HIGH + 10.) * one - seen)
        }
    }
    pub(super) fn tree(
        &self,
        wide: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(r) = self.review(cx).cloned() else {
            return div();
        };
        let (git, against) = (r.git.clone(), r.against.clone());
        let none = git.as_ref().is_none_or(|g| g.none);
        let branch = git
            .as_ref()
            .filter(|g| !g.none && g.problem.is_empty())
            .map(|g| self.branch(g, &r, l, window, cx));
        let trouble = r
            .said
            .clone()
            .filter(|s| !s.ok)
            .map(|s| self.trouble(&s, l, cx));
        let words = match &*against {
            "work" if !none && !r.files().is_empty() => Some(self.words(&r, wide, l, window, cx)),
            "branch" if !none && !r.files().is_empty() => Some(self.words(&r, wide, l, window, cx)),
            _ => None,
        };
        col()
            .size_full()
            .gap(u(12.))
            .children(branch)
            .child(self.list(&r, l, window, cx))
            .children(trouble)
            .children(words)
    }

    // ── the branch ──
    fn branch(
        &self,
        g: &Git,
        r: &Review,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let runs = r.runs.clone();
        let free = runs.is_empty();
        let name = match g.branch.is_empty() {
            true => g.log.first().map(|c| c.id.to_string()).unwrap_or_default(),
            false => g.branch.to_string(),
        };
        let does = match &*runs {
            "push" => "it goes to the server…",
            "pull" => "it comes from the server…",
            "fetch" => "asking the server…",
            "switch" => "changing the branch…",
            _ => "",
        };
        let detail = if does.is_empty() {
            swap("stands", stands(g), l.muted)
        } else {
            swap("stands", does, l.muted).shines(true)
        };
        let push =
            g.born && g.remote && !g.branch.is_empty() && (g.ahead > 0 || g.upstream.is_empty());
        let k = key((cx.entity_id(), "branch"));
        let open = motion::turn(key((k, "open")), self.branches, 320., Ease::Quint);
        let act = |id: &'static str, sign: &'static str, text: String, about: String| {
            btn(id)
                .high(34.)
                .pad(20.)
                .icon(sign, 15.)
                .text(text)
                .about(about)
                .enabled(free)
        };
        let to = match g.upstream.is_empty() {
            true => format!("push {} to the server", g.branch),
            false => format!("push {} to {}", commits(g.ahead), g.upstream),
        };
        let head = row()
            .id("branch")
            .w_full()
            .h(u(62.))
            .pl(u(16.))
            .pr(u(10.))
            .gap(u(12.))
            .cursor_pointer()
            .on_click(cx.listener(|r, _, window, cx| {
                r.branches = !r.branches;
                let to = if r.branches {
                    r.name.focus_handle(cx)
                } else {
                    r.focus.clone()
                };
                window.focus(&to, cx);
                cx.notify()
            }))
            .child(icon("git-branch", 20., l.accent))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(swap("name", name, l.fg).size(14.5).weight(FontWeight::BOLD))
                    .child(detail.size(11.5).weight(FontWeight::MEDIUM)),
            )
            .when(g.behind > 0, |d| {
                let about = format!("take {} from {}", commits(g.behind), g.upstream);
                d.child(
                    act("pull", "arrow-down", g.behind.to_string(), about)
                        .on_click(cx.listener(|r, _, _, cx| r.step(GitAct::Pull, cx))),
                )
            })
            .when(push, |d| {
                d.child(
                    act("push", "arrow-up", "push".into(), to)
                        .selected(g.behind == 0)
                        .on_click(cx.listener(|r, _, _, cx| r.step(GitAct::Push, cx))),
                )
            })
            .when(!push && g.behind == 0 && g.remote, |d| {
                d.child(
                    btn("fetch")
                        .square(34.)
                        .bare()
                        .icon("refresh", 16.)
                        .turns(90.)
                        .enabled(free)
                        .about("ask the server what is new")
                        .on_click(cx.listener(|r, _, _, cx| r.step(GitAct::Fetch, cx))),
                )
            })
            .child(icon_as("chevron-down", 15., l.muted, 1., 180. * open));
        let inside = (open > 0.).then(|| self.branches(g, free, l, window, cx));
        card(l)
            .child(head)
            .when_some(inside, |d, it| d.child(unfold("branches", open, it)))
    }
    fn branches(
        &self,
        g: &Git,
        free: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let typed = self.name.read(cx).text().trim().to_lowercase();
        let known = g.branches.iter().any(|b| *b.name == *typed);
        let fits = g
            .branches
            .iter()
            .filter(|b| b.name.to_lowercase().contains(&typed));
        let rows = fits.take(MANY).enumerate().map(|(i, b)| {
            let here = b.name == g.branch;
            let name = b.name.clone();
            row()
                .id(("to", i))
                .w_full()
                .h(u(36.))
                .px(u(12.))
                .gap(u(10.))
                .rounded(u(11.))
                .when(!here && free, |d| {
                    d.cursor_pointer().hover(|d| d.bg(l.accent.alpha(0.1)))
                })
                .child(icon(
                    if here { "check" } else { "git-branch" },
                    15.,
                    if here { l.accent } else { l.muted },
                ))
                .child(
                    said(b.name.to_string())
                        .flex_1()
                        .min_w_0()
                        .text_size(u(13.)),
                )
                .child(
                    label(time::ago(b.at))
                        .flex_none()
                        .text_size(u(11.))
                        .text_color(l.muted),
                )
                .when(!here && free, |d| {
                    d.on_click(cx.listener(move |r, _, _, cx| r.switch(Some(name.clone()), cx)))
                })
        });
        let rows: Vec<_> = rows.collect();
        let new = !typed.is_empty() && !known;
        col()
            .w_full()
            .px(u(10.))
            .pb(u(10.))
            .gap(u(2.))
            .child(
                div()
                    .w_full()
                    .pb(u(6.))
                    .child(field(&self.name, "search", window, cx).h(u(40.))),
            )
            .children(rows)
            .when(new, |d| {
                let name = self.name.read(cx).text().trim().to_owned();
                d.child(
                    row()
                        .id("new")
                        .w_full()
                        .h(u(36.))
                        .px(u(12.))
                        .gap(u(10.))
                        .rounded(u(11.))
                        .cursor_pointer()
                        .hover(|d| d.bg(l.accent.alpha(0.1)))
                        .child(icon("plus", 15., l.accent))
                        .child(said(format!("begin {name} here")).text_size(u(13.)))
                        .on_click(cx.listener(|r, _, _, cx| r.switch(None, cx))),
                )
            })
    }

    // ── the files ──
    fn list(&self, r: &Review, l: &Look, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let files = r.files();
        let picks = &*r.against == "work";
        let body = match (files.is_empty(), r.now().is_some()) {
            (true, true) => Some(nothing(r, l)),
            _ => None,
        };
        let ticked = files.iter().filter(|f| r.ticked(f)).count();
        let (added, removed) = files
            .iter()
            .fold((0, 0), |s, f| (s.0 + f.added, s.1 + f.removed));
        let all = ticked == files.len();
        let k = key((cx.entity_id(), "all"));
        let head =
            (!files.is_empty()).then(|| {
                row()
                    .id("all")
                    .w_full()
                    .h(u(44.))
                    .flex_none()
                    .pl(u(16.))
                    .pr(u(16.))
                    .gap(u(12.))
                    .when(picks, |d| {
                        // some of them, and not all
                        let some = ticked > 0 && !all;
                        d.cursor_pointer()
                            .child(div().relative().child(tick(k, all, true, l)).children(
                                some.then(|| {
                                    div()
                                        .absolute()
                                        .inset(u(3.5))
                                        .child(icon("minus", 13., l.accent))
                                }),
                            ))
                            .on_click(cx.listener(move |r, _, _, cx| {
                                r.with(cx, |d, _, project| d.reviewing(project).tick(!all))
                            }))
                    })
                    .child(
                        label(super::tree::files(files.len()))
                            .flex_1()
                            .text_size(u(13.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(sums(added, removed, l).text_size(u(12.)))
            });
        let rows: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, f)| self.file(i, f, r, picks, l, window, cx))
            .collect();
        div()
            .w_full()
            .flex_1()
            .min_h_0()
            .rounded(u(l.round(18.)))
            .bg(l.card)
            .overflow_hidden()
            .flex()
            .flex_col()
            .children(head)
            .children(body)
            .when(!files.is_empty(), |d| {
                d.child(div().flex_1().min_h_0().w_full().child(scroller(
                    "files",
                    &self.files,
                    l.under(l.card),
                    col().w_full().px(u(6.)).pb(u(8.)).children(rows),
                    window,
                )))
            })
    }
    #[allow(clippy::too_many_arguments)]
    fn file(
        &self,
        i: usize,
        f: &Changed,
        r: &Review,
        picks: bool,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let here = f.path == self.at;
        let id = ElementId::from(SharedString::from(format!("file-{}", f.path)));
        let k = own(&id, window);
        let on = r.ticked(f);
        let back = match () {
            _ if here => l.accent.alpha(0.17),
            _ if motion::is_hot(k) => l.accent.alpha(0.08),
            _ => l.accent.alpha(0.),
        };
        let (folder, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
        let notes = r.notes_on(&f.path).count();
        let (icon_name, ink) = sign(f, l);
        let (path, flip) = (f.path.clone(), f.path.clone());
        let row_ = lively(div().id(id), k)
            .role(Role::Button)
            .aria_label(format!("{}, {}", f.path, f.state))
            .w_full()
            .h(u(HIGH))
            .flex_none()
            .pl(u(10.))
            .pr(u(10.))
            .flex()
            .items_center()
            .gap(u(10.))
            .rounded(u(l.round(13.)))
            .bg(motion::dye(key((k, "back")), back, 130.))
            .cursor_pointer()
            .when(picks, |d| {
                d.child(
                    div()
                        .id("tick")
                        .p(u(2.))
                        .child(tick(k, on, true, l))
                        .on_click(cx.listener(move |r, _, _, cx| {
                            cx.stop_propagation();
                            r.with(cx, |d, _, project| d.reviewing(project).flip(&flip))
                        })),
                )
            })
            .child(icon(icon_name, 14., ink))
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(u(7.))
                    .child(
                        said(name.to_owned())
                            .flex_none()
                            .max_w(relative(0.75))
                            .text_size(u(13.))
                            .when(&*f.state == "gone", |d| d.line_through())
                            .when(picks && !on, |d| d.opacity(0.6)),
                    )
                    .child(
                        said(folder.to_owned())
                            .flex_1()
                            .min_w_0()
                            .text_size(u(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(l.muted),
                    ),
            )
            .when(f.secret, |d| d.child(icon("key", 14., l.amber)))
            .when(notes > 0, |d| {
                d.child(pill(notes.to_string(), l.accent).flex_none())
            })
            .child(if f.binary {
                label("no text").text_size(u(11.)).text_color(l.muted)
            } else {
                sums(f.added, f.removed, l)
            })
            .on_click(cx.listener(move |r, _, window, cx| {
                window.focus(&r.focus.clone(), cx);
                r.deep = true;
                r.look_at(path.clone(), cx)
            }));
        arrive(self.came)
            .index(i + 2)
            .step(22.)
            .from(10.)
            .wrap(row_)
    }

    // ── what becomes of them ──
    fn words(
        &self,
        r: &Review,
        wide: f32,
        l: &Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let g = r.git.clone().unwrap_or_default();
        let request = &*r.against == "branch";
        let chosen = r.chosen().len();
        let empty = self.words.read(cx).text().trim().is_empty();
        let free = r.runs.is_empty();
        let finds = &*r.runs == "word";
        let what = match g.host.contains("github") || g.host.contains("gitea") {
            true => "pull request",
            false => "merge request",
        };
        let base = g.base.rsplit_once('/').map_or(&*g.base, |b| b.1);
        // why it can not be done now
        let why = match () {
            _ if !request && chosen == 0 => "choose a file first".to_owned(),
            _ if !request => String::new(),
            _ if g.base.is_empty() => "there is no branch to merge it into".into(),
            _ if base == &*g.branch => format!("this is {base} itself. Begin a branch first"),
            _ if g.host.is_empty() => "its server has no pages".into(),
            _ if g.upstream.is_empty() || g.ahead > 0 => "push the branch first".into(),
            _ => String::new(),
        };
        let word = match (&*r.runs, request) {
            ("commit", _) => "it is being committed…".to_owned(),
            (_, true) => format!("open the {what}"),
            _ if chosen == 0 => "commit".into(),
            _ => format!("commit {}", files(chosen)),
        };
        let hint = match request {
            true => "the title, and below it what it is about",
            false => "what the commit does",
        };
        self.words.update(cx, |w, _| {
            w.hint(if finds { "finding the words…" } else { hint })
        });
        let focus = self.words.focus_handle(cx);
        let on = self.words.read(cx).focused(window);
        let k = key((cx.entity_id(), "words"));
        let edge = if on { l.accent } else { l.accent.alpha(0.) };
        let find = btn("find")
            .high(38.)
            .pad(22.)
            .icon("wand", 16.)
            .text(if finds { "writing…" } else { "write it" })
            .enabled(free && (request || chosen > 0))
            .about("the quick model reads the change and finds the words");
        let rest = wide - 24. - 8. - find.width(window);
        card(l)
            .p(u(12.))
            .child(
                div()
                    .w_full()
                    .min_h(u(66.))
                    .px(u(13.))
                    .py(u(11.))
                    .rounded(u(l.round(13.)))
                    .bg(l.field)
                    .border_1()
                    .border_color(motion::dye(key((k, "edge")), edge, 160.))
                    .cursor(CursorStyle::IBeam)
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                    .child(self.words.clone()),
            )
            .when(!why.is_empty(), |d| {
                d.child(
                    label(why.clone())
                        .px(u(4.))
                        .pt(u(8.))
                        .text_size(u(12.))
                        .text_color(l.muted),
                )
            })
            .child(
                row()
                    .mt(u(10.))
                    .gap(u(8.))
                    .child(find.on_click(cx.listener(|r, _, _, cx| r.find_words(cx))))
                    .child(
                        btn("done")
                            .high(38.)
                            .wide(rest)
                            .icon(if request { "git-pull-request" } else { "git-commit" }, 16.)
                            .text(word)
                            .selected(true)
                            .enabled(free && !empty && why.is_empty())
                            .about(match request {
                                true => "its page opens in the browser with these words, and is sent from there",
                                false => "only these files go into it",
                            })
                            .on_click(cx.listener(|r, _, _, cx| r.done(cx))),
                    ),
            )
    }
    /// Git, or a hook of the repository, has said no.
    fn trouble(&self, s: &GitSaid, l: &Look, cx: &mut Context<Self>) -> AnyElement {
        let what = match &*s.act {
            "commit" => "it was not committed",
            "push" => "it was not pushed",
            "pull" => "nothing was taken from the server",
            "fetch" => "the server was not reached",
            "switch" => "the branch is the same as before",
            "word" => "no words were found",
            _ => "that did not work",
        };
        let text = s.text.to_string();
        let asks = matches!(&*s.act, "commit" | "push" | "pull" | "switch");
        let question = format!(
            "`git {}` has failed here:\n\n```\n{}\n```\n\nFind out why, and fix it. I will do that step myself then.",
            s.act, s.text
        );
        let shown = motion::go_from(
            key((cx.entity_id(), "trouble", &*s.text)),
            0.,
            1.,
            360.,
            Ease::Back(1.4),
        );
        div()
            .w_full()
            .flex_none()
            .relative()
            .top(u(14. * (1. - shown)))
            .opacity(shown.clamp(0., 1.))
            .rounded(u(l.round(18.)))
            .bg(look::tint(l.card, l.danger.alpha(0.12)))
            .p(u(14.))
            .child(
                row()
                    .gap(u(9.))
                    .child(mark("no", Kind::Fail).size(17.).ink(l.danger))
                    .child(
                        label(what)
                            .flex_1()
                            .min_w_0()
                            .text_size(u(13.))
                            .font_weight(FontWeight::BOLD),
                    )
                    .child(
                        btn("away")
                            .square(28.)
                            .bare()
                            .icon("x", 14.)
                            .about("away with it")
                            .on_click(cx.listener(|r, _, _, cx| {
                                r.with(cx, |d, _, project| d.reviewing(project).said = None)
                            })),
                    ),
            )
            .child(
                div()
                    .id("why")
                    .mt(u(8.))
                    .w_full()
                    .max_h(u(132.))
                    .overflow_y_scroll()
                    .font_family(l.mono.clone())
                    .text_size(u(11.5))
                    .line_height(relative(1.5))
                    .child(text),
            )
            .when(asks, |d| {
                d.child(
                    row().mt(u(10.)).child(
                        btn("fix")
                            .icon("wand", 15.)
                            .text("let the agent fix it")
                            .on_click(cx.listener(move |r, _, w, cx| {
                                let question = question.clone();
                                r.with(cx, |d, _, project| d.reviewing(project).said = None);
                                r.page(w, cx, move |p, w, cx| p.ask_beside(&question, w, cx))
                            })),
                    ),
                )
            })
            .into_any_element()
    }
    /// What was committed here before, when there is nothing else to look at.
    pub(super) fn history(&self, g: &Git, l: &Look) -> Div {
        col()
            .w_full()
            .px(u(22.))
            .pt(u(20.))
            .pb(u(24.))
            .child(
                label("the last commits")
                    .pb(u(10.))
                    .text_size(u(15.))
                    .font_weight(FontWeight::BOLD),
            )
            .children(g.log.iter().enumerate().map(|(i, c)| {
                let ink = if c.pushed { l.muted } else { l.accent };
                let last = i + 1 == g.log.len();
                let it = row()
                    .w_full()
                    .h(u(50.))
                    .gap(u(14.))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .w(u(12.))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .absolute()
                                    .left(u(5.25))
                                    .w(u(1.5))
                                    .top(if i == 0 { u(25.) } else { u(0.) })
                                    .bottom(if last { u(25.) } else { u(0.) })
                                    .bg(l.line),
                            )
                            .child(
                                div()
                                    .size(u(11.))
                                    .rounded_full()
                                    .border(u(2.))
                                    .border_color(ink)
                                    .bg(if c.pushed { ink } else { l.card.alpha(1.) }),
                            ),
                    )
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(said(one_line(&c.title)).text_size(u(13.5)))
                            .child(
                                said(format!("{} · {}", c.who, time::ago(c.at)))
                                    .text_size(u(11.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(l.muted),
                            ),
                    )
                    .when(!c.pushed && g.remote, |d| {
                        d.child(
                            label("only here")
                                .flex_none()
                                .text_size(u(11.5))
                                .text_color(l.accent),
                        )
                    })
                    .child(
                        said(c.id.to_string())
                            .flex_none()
                            .font_family(l.mono.clone())
                            .text_size(u(11.5))
                            .text_color(l.muted),
                    );
                arrive(self.came).index(i + 2).from(12.).wrap(it)
            }))
    }
}
pub(crate) fn sums(added: u64, removed: u64, l: &Look) -> Div {
    let one = |sign: &str, n: u64, ink: Hsla| {
        (n > 0).then(|| div().text_color(ink).child(format!("{sign}{n}")))
    };
    row()
        .flex_none()
        .gap(u(6.))
        .text_size(u(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .children(one("+", added, l.accent))
        .children(one("−", removed, l.danger))
}
/// Why there is no file in the list.
fn nothing(r: &Review, l: &Look) -> Div {
    let g = r.git.clone().unwrap_or_default();
    let (sign, text): (&str, Text) = match &*r.against {
        "chat" => (
            "pencil",
            "the agent has changed no file in this chat".into(),
        ),
        _ if g.none => (
            "git-branch",
            "there is no Git repository in this folder".into(),
        ),
        _ if !g.problem.is_empty() => ("alert-triangle", g.problem.clone()),
        "branch" if g.base.is_empty() => (
            "git-branch",
            "there is no other branch to compare it with".into(),
        ),
        "branch" => (
            "git-branch",
            format!("nothing that {} does not have", g.base).into(),
        ),
        _ => ("check", "everything is committed".into()),
    };
    col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(u(12.))
        .px(u(30.))
        .child(icon(sign, 30., l.accent))
        .child(
            div()
                .text_center()
                .text_size(u(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(l.muted)
                .child(SharedString::from(text.to_string())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn a_branch_says_how_it_stands() {
        let g = Git {
            branch: "main".into(),
            born: true,
            remote: true,
            upstream: "origin/main".into(),
            ..Default::default()
        };
        let with = |f: fn(&mut Git)| {
            let mut g = g.clone();
            f(&mut g);
            stands(&g)
        };
        assert_eq!(with(|_| {}), "the same as origin/main");
        assert_eq!(with(|g| g.ahead = 1), "1 commit not pushed");
        assert_eq!(
            with(|g| (g.ahead, g.behind) = (2, 3)),
            "2 commits here, 3 there"
        );
        assert_eq!(with(|g| g.upstream = "".into()), "not on the server yet");
        assert_eq!(with(|g| g.remote = false), "only on this computer");
        assert_eq!(
            with(|g| g.doing = "merge".into()),
            "a merge is not done yet"
        );
        assert_eq!(files(1), "1 file");
    }
}
